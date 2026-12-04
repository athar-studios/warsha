//! D-RN-E2E-BACKEND-1: the three fixes from the owner's v0.4.0 end-to-end test.
//! Temp data dir, the mock provider, no network.

use super::*;

fn error_kind(error: &jsonrpsee::types::ErrorObjectOwned) -> Option<String> {
    let raw = error.data()?.get();
    let value: serde_json::Value = serde_json::from_str(raw).ok()?;
    value.get("kind")?.as_str().map(str::to_string)
}

fn error_data(error: &jsonrpsee::types::ErrorObjectOwned, key: &str) -> Option<String> {
    let raw = error.data()?.get();
    let value: serde_json::Value = serde_json::from_str(raw).ok()?;
    value.get(key)?.as_str().map(str::to_string)
}

async fn make_project(rpc: &WarshaRpc, name: &str) -> Project {
    rpc.create_project(
        &owner_ext(),
        name.to_string(),
        "e2e backend batch".to_string(),
        "en".to_string(),
        None,
        None,
        None,
        None,
    )
    .await
    .expect("project created")
}

fn route(role: &str, provider: &str) -> RoleRoutingConfig {
    RoleRoutingConfig {
        role: role.to_string(),
        targets: vec![RoutingTargetConfig {
            provider_id: provider.to_string(),
            model_id: "some-model".to_string(),
            weight: 100,
        }],
        fallback_enabled: false,
        budget_cents_per_run: None,
        daily_spend_cap_cents: None,
    }
}

fn provider_row(name: &str, kind: &str, api_base: Option<&str>) -> StoredProvider {
    StoredProvider {
        name: name.to_string(),
        kind: kind.to_string(),
        api_base: api_base.map(str::to_string),
        enabled: true,
        created_at: 0,
        last_test_ok: None,
        last_test_at: None,
        last_test_error: None,
    }
}

// ---- (1) missing Git

#[tokio::test]
async fn projects_create_without_git_is_a_typed_actionable_error() {
    let temp = crate::test_util::fresh_tempdir();
    let missing = temp.path().join("no-such-dir").join("git");
    let status = crate::git_preflight::probe_git_program(&missing).await;
    assert!(!status.git_available);
    assert_eq!(status.git_version, None);
    let error = crate::git_preflight::git_missing_error();
    assert_eq!(error_kind(&error).as_deref(), Some("git_missing"));
    assert_eq!(error.message(), crate::GIT_MISSING_MESSAGE);
}

#[tokio::test]
async fn projects_create_rpc_refuses_when_git_is_missing() {
    // Exercises the real `projects.create` RPC through the `ensure_git_available` guard
    // by pointing the test-only seam `with_git_program_async` to a nonexistent binary.
    let temp = crate::test_util::fresh_tempdir();

    crate::git_preflight::with_git_program_async("/no/such/git", || async {
        let (mut state, _store) = test_state(temp.path()).await;
        Arc::get_mut(&mut state)
            .expect("unique state")
            .provider_factory = Arc::new(KeychainProviderFactory::new());
        let rpc = WarshaRpc::new(state);

        let err = rpc
            .create_project(
                &owner_ext(),
                "No Git Project".to_string(),
                "desc".to_string(),
                "en".to_string(),
                None,
                None,
                None,
                None,
            )
            .await
            .expect_err("projects.create must fail when git is missing");

        assert_eq!(error_kind(&err).as_deref(), Some("git_missing"));
        assert_eq!(err.message(), crate::GIT_MISSING_MESSAGE);
    })
    .await;
}

#[tokio::test]
async fn git_status_reports_a_working_git() {
    if !crate::git_preflight::probe_git().await.git_available {
        return; // The proving case is the missing-git test above.
    }
    let temp = crate::test_util::fresh_tempdir();
    let (mut state, _store) = test_state(temp.path()).await;
    Arc::get_mut(&mut state)
        .expect("unique state")
        .provider_factory = Arc::new(KeychainProviderFactory::new());
    let rpc = WarshaRpc::new(state);
    let status = rpc.project_git_status(&owner_ext()).await.expect("status");
    assert!(status.git_available);
    assert!(status
        .git_version
        .as_deref()
        .is_some_and(|v| v.starts_with("git version")));
}

// ---- (2) cumulative project spend

#[tokio::test]
async fn project_spend_is_the_sum_over_every_run_and_survives_start_over() {
    let temp = crate::test_util::fresh_tempdir();
    let (mut state, store) = test_state(temp.path()).await;
    Arc::get_mut(&mut state)
        .expect("unique state")
        .provider_factory = Arc::new(KeychainProviderFactory::new());
    let rpc = WarshaRpc::new(state);
    let owner = owner_ext();
    let project = make_project(&rpc, "Cumulative Spend").await;

    let first = rpc
        .start_run(
            &owner,
            project.id,
            "First idea".to_string(),
            None,
            None,
            None,
        )
        .await
        .expect("first run starts");
    await_intake_settled(&store, first.id).await;
    let (mut stored, version) = store.get_run_versioned(first.id).await.unwrap();
    stored.spent_cents = 5;
    stored.status = RunStatus::Cancelled;
    store.update_run_cas(&stored, version).await.unwrap();

    let after_first = rpc.show_budget(&owner, project.id).await.expect("budget");
    assert_eq!(after_first.spent_cents, 5);
    assert_eq!(after_first.project_spent_cents, 5);
    assert_eq!(after_first.run_spent_cents, 5);

    // "Start over": the second run begins at 0 of its own, the project figure does not drop.
    let second = rpc
        .start_run(
            &owner,
            project.id,
            "Second idea".to_string(),
            None,
            None,
            None,
        )
        .await
        .expect("second run starts");
    let during = rpc.show_budget(&owner, project.id).await.expect("budget");
    assert!(
        during.spent_cents >= 5,
        "the project's spend never drops below the first run's cost: {}",
        during.spent_cents
    );

    await_intake_settled(&store, second.id).await;
    let (mut stored, version) = store.get_run_versioned(second.id).await.unwrap();
    stored.spent_cents = 1;
    stored.budget_cents = Some(10);
    stored.status = RunStatus::Cancelled;
    store.update_run_cas(&stored, version).await.unwrap();

    let after_second = rpc.show_budget(&owner, project.id).await.expect("budget");
    assert_eq!(after_second.spent_cents, 6, "5 + 1 across both runs");
    assert_eq!(after_second.project_spent_cents, 6);
    assert_eq!(after_second.run_spent_cents, 1, "the newest run alone");
    // The per-run cap semantics are unchanged: headroom is the newest run's cap minus its own spend.
    assert_eq!(after_second.budget_cents, Some(10));
    assert_eq!(after_second.remaining_cents, Some(9));
}

// ---- (3) credential preflight

#[tokio::test]
async fn runs_start_with_a_keyless_routed_provider_fails_before_any_run_row() {
    let temp = crate::test_util::fresh_tempdir();
    let (mut state, store) = test_state(temp.path()).await;
    Arc::get_mut(&mut state)
        .expect("unique state")
        .provider_factory = Arc::new(KeychainProviderFactory::new());
    let rpc = WarshaRpc::new(state.clone());
    let owner = owner_ext();
    let project = make_project(&rpc, "No Credentials").await;
    // The shipped default: Idea routed to the `router` daemon, which holds no key.
    state
        .settings
        .save_provider(&provider_row(
            "router",
            "custom",
            Some("https://router.example.test/v1"),
        ))
        .await
        .expect("provider saved");
    rpc.set_role(&owner, route("intake", "router"))
        .await
        .expect("route set");

    let preflight = rpc
        .roles_preflight(&owner, None)
        .await
        .expect("preflight answers");
    assert!(!preflight.ok);
    let row = &preflight.providers[0];
    assert_eq!(row.provider_id, "router");
    assert_eq!(row.status, "no_credentials");
    assert!(row.key_required);
    assert_eq!(row.has_stored_key, Some(false));
    assert!(preflight.roles[0].blocking_provider.as_deref() == Some("router"));

    let error = rpc
        .start_run(&owner, project.id, "An idea".to_string(), None, None, None)
        .await
        .expect_err("runs.start refuses");
    assert_eq!(
        error_kind(&error).as_deref(),
        Some("provider_no_credentials")
    );
    assert_eq!(error_data(&error, "provider").as_deref(), Some("router"));
    assert!(error.message().contains("`router` has no credentials"));
    assert!(!error.message().contains("Model not found"));
    assert!(
        store.list_runs(project.id).await.expect("runs").is_empty(),
        "no run row was created"
    );
}

#[tokio::test]
async fn a_stored_key_or_a_passing_last_test_does_not_block() {
    let temp = crate::test_util::fresh_tempdir();
    let (mut state, store) = test_state(temp.path()).await;
    Arc::get_mut(&mut state)
        .expect("unique state")
        .provider_factory = Arc::new(KeychainProviderFactory::new());
    let rpc = WarshaRpc::new(state.clone());
    let owner = owner_ext();
    let project = make_project(&rpc, "Has Key").await;
    state
        .settings
        .save_provider(&provider_row(
            "router",
            "custom",
            Some("https://router.example.test/v1"),
        ))
        .await
        .expect("provider saved");
    rpc.set_role(&owner, route("intake", "router"))
        .await
        .expect("route");

    // A stored key: allowed.
    state
        .secrets
        .store("router", "sk-test-not-real")
        .await
        .expect("key stored");
    let report = rpc.roles_preflight(&owner, None).await.expect("preflight");
    assert!(report.ok);
    assert_eq!(report.providers[0].status, "ok");
    assert_eq!(report.providers[0].has_stored_key, Some(true));

    // No key but the last test passed (the daemon holds the credential itself): allowed.
    state.secrets.delete("router").await.expect("key removed");
    let mut row = provider_row("router", "custom", Some("https://router.example.test/v1"));
    row.last_test_ok = Some(true);
    state
        .settings
        .save_provider(&row)
        .await
        .expect("provider saved");
    let report = rpc.roles_preflight(&owner, None).await.expect("preflight");
    assert!(report.ok, "a passing last test is not blocked");
    assert_eq!(report.providers[0].last_test_ok, Some(true));
    let started = rpc
        .start_run(&owner, project.id, "idea".to_string(), None, None, None)
        .await;
    assert!(
        !matches!(&started, Err(e) if error_kind(e).as_deref() == Some("provider_no_credentials")),
        "the guard must not fire"
    );
    drop(store);
}

#[tokio::test]
async fn keyless_local_providers_are_not_blocked() {
    let temp = crate::test_util::fresh_tempdir();
    let (mut state, store) = test_state(temp.path()).await;
    Arc::get_mut(&mut state)
        .expect("unique state")
        .provider_factory = Arc::new(KeychainProviderFactory::new());
    let rpc = WarshaRpc::new(state.clone());
    let owner = owner_ext();
    let project = make_project(&rpc, "Local Only").await;

    for (name, kind, base) in [
        ("local-ollama", "ollama", None),
        ("local-custom", "custom", Some("http://127.0.0.1:20128/v1")),
        ("local-host", "custom", Some("http://localhost:8080")),
    ] {
        state
            .settings
            .save_provider(&provider_row(name, kind, base))
            .await
            .expect("provider saved");
        rpc.set_role(&owner, route("intake", name))
            .await
            .expect("route");
        let report = rpc.roles_preflight(&owner, None).await.expect("preflight");
        assert!(report.ok, "{name} needs no key");
        assert_eq!(report.providers[0].provider_id, name);
        assert_eq!(report.providers[0].status, "ok");
        assert!(!report.providers[0].key_required);
    }

    // The mock provider is keyless too, and runs.start goes through.
    rpc.set_role(&owner, route("intake", MOCK_PROVIDER_ID))
        .await
        .expect("route");
    let run = rpc
        .start_run(&owner, project.id, "idea".to_string(), None, None, None)
        .await
        .expect("runs.start allowed");
    await_intake_settled(&store, run.id).await;
}

#[tokio::test]
async fn a_fallback_target_with_a_key_keeps_the_role_unblocked() {
    let temp = crate::test_util::fresh_tempdir();
    let (mut state, _store) = test_state(temp.path()).await;
    Arc::get_mut(&mut state)
        .expect("unique state")
        .provider_factory = Arc::new(KeychainProviderFactory::new());
    let rpc = WarshaRpc::new(state.clone());
    let owner = owner_ext();
    state
        .settings
        .save_provider(&provider_row(
            "router",
            "custom",
            Some("https://router.example.test/v1"),
        ))
        .await
        .expect("provider saved");
    let mut config = route("intake", "router");
    config.targets.push(RoutingTargetConfig {
        provider_id: MOCK_PROVIDER_ID.to_string(),
        model_id: "mock-model".to_string(),
        weight: 50,
    });
    config.fallback_enabled = true;
    rpc.set_role(&owner, config).await.expect("route");
    let report = rpc
        .roles_preflight(&owner, Some(vec!["intake".to_string()]))
        .await
        .expect("preflight");
    assert!(report.ok);
    assert!(report
        .providers
        .iter()
        .any(|p| p.provider_id == "router" && p.status == "no_credentials"));
}

#[test]
fn no_active_credentials_text_maps_to_the_plain_message() {
    for raw in [
        "No active credentials for provider: router",
        "Provider error: Model not found: No active credentials for provider: router",
        "Model not found: No active credentials",
    ] {
        let provider = crate::provider_credentials::detect_no_credentials(raw).expect("recognised");
        let message = crate::provider_credentials::no_credentials_message(&provider);
        assert!(message.contains("no credentials"), "{raw} -> {message}");
        assert!(!message.contains("Model not found"));
        let mut payload = serde_json::json!({"message": raw});
        crate::provider_credentials::normalize_failure_payload(&mut payload);
        assert_eq!(payload["kind"], "provider_no_credentials");
        assert_eq!(payload["message"], message);
    }
}

#[tokio::test]
async fn saved_gateway_no_credentials_failure_is_known_even_with_a_local_key() {
    let temp = crate::test_util::fresh_tempdir();
    let (mut state, _) = test_state(temp.path()).await;
    Arc::get_mut(&mut state)
        .expect("unique state")
        .provider_factory = Arc::new(KeychainProviderFactory::new());
    let rpc = WarshaRpc::new(state.clone());
    let mut row = provider_row("gateway", "custom", Some("http://localhost:20128/v1"));
    row.last_test_ok = Some(false);
    row.last_test_error =
        Some("Model not found: No active credentials for provider: openrouter".into());
    state.settings.save_provider(&row).await.expect("saved");
    state
        .secrets
        .store("gateway", "local-key-not-upstream-key")
        .await
        .expect("key");
    rpc.set_role(&owner_ext(), route("intake", "gateway"))
        .await
        .expect("route");
    let report = rpc
        .roles_preflight(&owner_ext(), None)
        .await
        .expect("preflight");
    assert!(!report.ok);
    assert!(!report.upstream_credentials_verified);
    assert_eq!(report.providers[0].status, "no_credentials");
}
