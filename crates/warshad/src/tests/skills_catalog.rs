use super::*;

#[tokio::test]
async fn skills_list_reports_the_slash_command_catalog() {
    let temp = crate::test_util::fresh_tempdir();
    let (state, _store) = test_state(temp.path()).await;

    let skills = WarshaRpc::new(state.clone())
        .list_skills(&owner_ext())
        .await
        .expect("the catalog is served");

    let ids: Vec<&str> = skills.iter().map(|skill| skill.id.as_str()).collect();
    assert!(skills.len() >= 12);
    assert!(ids.contains(&"brainstorming"));
    assert!(ids.contains(&"writing-plans"));
    assert!(ids.contains(&"test-driven-development"));
    assert!(skills
        .iter()
        .all(|skill| !skill.description.trim().is_empty()));
    // The in-process slash command catalog resolves as a registry:
    let catalog = WarshaRpc::new(state)
        .active_skill_catalog()
        .await
        .expect("the catalog is served");
    let registry = SlashCommandRegistry::from_skills(&catalog);
    assert_eq!(
        registry.lookup("/FIX").map(|command| command.name.as_str()),
        Some("/fix")
    );
}

/// Whether one catalog serves a command by name.
fn serves(catalog: &[SlashCommand], name: &str) -> bool {
    catalog.iter().any(|command| command.name == name)
}

/// ENGINE P-E6: the catalog is the installed registry, not a constant list.
///
/// The shipped packs come from the settings rows through
/// `warsha_pipeline::SkillRegistry`, so a row the owner switches off leaves the
/// catalog: a hardcoded list would keep serving it either way.
#[tokio::test]
async fn the_skills_catalog_is_served_from_the_installed_registry() {
    let temp = crate::test_util::fresh_tempdir();
    let (state, _store) = test_state(temp.path()).await;
    let rpc = WarshaRpc::new(state.clone());

    let catalog = rpc
        .active_skill_catalog()
        .await
        .expect("the catalog is served");
    // The composer's own commands survive beside the registry's entries.
    assert!(
        serves(&catalog, "/review"),
        "the built-ins stay: {catalog:?}"
    );
    // The rest is the install: packs no constant in this file names.
    assert!(
        serves(&catalog, "/brainstorming"),
        "a shipped pack is served from the registry: {catalog:?}"
    );
    assert!(serves(&catalog, "/test-driven-development"), "{catalog:?}");

    // The rows are the source: a skill the owner switches off leaves the catalog,
    // while the lock still pins it (the flag is not part of the pin).
    state
        .settings
        .toggle_skill("brainstorming")
        .await
        .expect("the flag flips");
    let catalog = rpc
        .active_skill_catalog()
        .await
        .expect("the catalog is served");
    assert!(
        !serves(&catalog, "/brainstorming"),
        "a disabled row is not served: {catalog:?}"
    );
    assert!(serves(&catalog, "/review"), "{catalog:?}");
}

/// ENGINE P-E6: a lockfile that disagrees with the install refuses the catalog.
///
/// This mirrors `SkillsLockfile::verify` at the daemon edge: every direction the
/// library fails closed on — a moved version or commit, a locked pack that is not
/// loaded, a lock that cannot be read — is a refusal, never a smaller catalog.
#[tokio::test]
async fn a_drifted_skills_lock_refuses_the_catalog() {
    let temp = crate::test_util::fresh_tempdir();
    let data_dir = temp.path().join("data");
    let (state, _store) = test_state(&data_dir).await;
    let rpc = WarshaRpc::new(state.clone());

    // The first read pins the install it found.
    rpc.active_skill_catalog()
        .await
        .expect("the catalog is served and pinned");
    let lock_path = data_dir.join(SKILLS_LOCK_FILE);
    let pinned = std::fs::read_to_string(&lock_path).expect("the lock is written");

    // A pinned version that moved.
    let mut lock: serde_json::Value = serde_json::from_str(&pinned).expect("the lock is JSON");
    lock["entries"]["brainstorming"]["version"] = serde_json::json!("0.0.1");
    std::fs::write(&lock_path, lock.to_string()).expect("the drifted lock is written");
    let error = rpc
        .active_skill_catalog()
        .await
        .expect_err("a moved version must refuse the catalog");
    assert_eq!(rpc_error_code(&error), auth::rpc_codes::POLICY_REFUSED);
    assert!(
        error.message().contains("brainstorming") && error.message().contains("0.0.1"),
        "the refusal names the drift: {}",
        error.message()
    );

    // A locked pack that is not installed.
    let mut lock: serde_json::Value = serde_json::from_str(&pinned).expect("the lock is JSON");
    let mut ghost = lock["entries"]["brainstorming"].clone();
    ghost["skill_id"] = serde_json::json!("ghost");
    lock["entries"]["ghost"] = ghost;
    std::fs::write(&lock_path, lock.to_string()).expect("the drifted lock is written");
    let error = rpc
        .active_skill_catalog()
        .await
        .expect_err("a locked but uninstalled pack must refuse the catalog");
    assert_eq!(rpc_error_code(&error), auth::rpc_codes::POLICY_REFUSED);
    assert!(
        error.message().contains("ghost"),
        "the refusal names the locked pack: {}",
        error.message()
    );

    // A lock the daemon cannot read is not a catalog it serves un-pinned.
    std::fs::write(&lock_path, "{ not a lock").expect("the corrupt lock is written");
    let error = rpc
        .active_skill_catalog()
        .await
        .expect_err("an unreadable lock must refuse the catalog");
    assert_eq!(rpc_error_code(&error), auth::rpc_codes::POLICY_REFUSED);
    assert!(
        error.message().contains("could not be read"),
        "the refusal says the lock is unreadable: {}",
        error.message()
    );
}

/// ENGINE P-E6: a pack the registry refuses to bundle refuses the catalog.
///
/// The rule is the registry's own — `SkillRegistry::register` refuses a copyleft
/// pack — and this proves the daemon edge reaches it: the catalog refuses instead
/// of listing a pack the license rules keep out.
#[tokio::test]
async fn a_copyleft_skills_pack_refuses_the_catalog() {
    let temp = crate::test_util::fresh_tempdir();
    let data_dir = temp.path().join("data");
    let (state, _store) = test_state(&data_dir).await;
    let rpc = WarshaRpc::new(state.clone());
    rpc.active_skill_catalog()
        .await
        .expect("the catalog is served and pinned");

    let mut gpl = state
        .settings
        .get_skill("brainstorming")
        .await
        .expect("the row reads")
        .expect("the row exists");
    gpl.id = "gpl-pack".to_string();
    gpl.name = "GPL Pack".to_string();
    gpl.license = "GPL-3.0".to_string();
    gpl.content = "# GPL Pack".to_string();
    state
        .settings
        .save_skill(&gpl)
        .await
        .expect("the row saves");

    let error = rpc
        .active_skill_catalog()
        .await
        .expect_err("a copyleft pack must refuse the catalog");
    assert_eq!(rpc_error_code(&error), auth::rpc_codes::POLICY_REFUSED);
    assert!(
        error.message().contains("gpl-pack"),
        "the refusal names the pack: {}",
        error.message()
    );
}

/// ENGINE P-E6: an install that changes after the lock was written is a drift too.
///
/// The pin covers the pack's own bytes, so editing a row and installing a new one
/// are both refused until the lock is re-pinned.
#[tokio::test]
async fn an_install_that_changed_after_the_skills_lock_refuses_the_catalog() {
    let temp = crate::test_util::fresh_tempdir();
    let data_dir = temp.path().join("data");
    let (state, _store) = test_state(&data_dir).await;
    let rpc = WarshaRpc::new(state.clone());

    rpc.active_skill_catalog()
        .await
        .expect("the catalog is served and pinned");
    let lock_path = data_dir.join(SKILLS_LOCK_FILE);
    let pinned = std::fs::read_to_string(&lock_path).expect("the lock is written");

    // The pack's body changed under the lock.
    let original = state
        .settings
        .get_skill("test-driven-development")
        .await
        .expect("the row reads")
        .expect("the row exists");
    let mut edited = original.clone();
    edited.content.push_str("\n\nAn edit no lock approved.\n");
    state
        .settings
        .save_skill(&edited)
        .await
        .expect("the row saves");
    let error = rpc
        .active_skill_catalog()
        .await
        .expect_err("an edited pack must refuse the catalog");
    assert_eq!(rpc_error_code(&error), auth::rpc_codes::POLICY_REFUSED);
    assert!(
        error.message().contains("test-driven-development"),
        "the refusal names the edited pack: {}",
        error.message()
    );
    assert!(
        error.message().contains(SKILLS_LOCK_FILE),
        "the refusal names the lock: {}",
        error.message()
    );

    // An install the lock never named: the edited pack is back to its pinned bytes
    // and a new row arrives, which is a set the lock does not cover.
    state
        .settings
        .save_skill(&original)
        .await
        .expect("the row restores");
    let mut extra = original.clone();
    extra.id = "imported-after-the-lock".to_string();
    extra.name = "Imported After The Lock".to_string();
    state
        .settings
        .save_skill(&extra)
        .await
        .expect("the row saves");
    let error = rpc
        .active_skill_catalog()
        .await
        .expect_err("an unlocked install must refuse the catalog");
    assert_eq!(rpc_error_code(&error), auth::rpc_codes::POLICY_REFUSED);
    assert!(
        error.message().contains("imported-after-the-lock"),
        "the refusal names the unlocked pack: {}",
        error.message()
    );
    // The lock itself is untouched by a read: the gate re-reads, it never re-pins.
    assert_eq!(
        std::fs::read_to_string(&lock_path).expect("the lock is still there"),
        pinned
    );
}

/// ENGINE P-E6: a role's catalog is its pack, and a pack that lost a skill fails
/// closed instead of shrinking.
#[tokio::test]
async fn a_roles_catalog_is_its_skills_pack_and_a_gap_fails_closed() {
    let temp = crate::test_util::fresh_tempdir();
    let data_dir = temp.path().join("data");
    let (state, _store) = test_state(&data_dir).await;
    let rows = state.settings.list_skills().await.expect("the rows read");
    let registry = installed_skill_registry(&rows, &data_dir).expect("the install registers");

    // Every role's pack resolves against a fresh install, and every shipped skill
    // belongs to one: a pack table naming a skill nothing ships would fail the role
    // it belongs to on the first start.
    let mut named: Vec<&str> = Vec::new();
    for role in Role::all() {
        let pack = registry
            .skills_for_role(*role)
            .unwrap_or_else(|error| panic!("the {role:?} pack resolves: {error}"));
        assert!(!pack.is_empty(), "the {role:?} pack is not empty");
        named.extend(pack.iter().map(|skill| skill.manifest.id.as_str()));
    }
    for row in &rows {
        assert!(
            named.contains(&row.id.as_str()),
            "`{}` is shipped but no role's pack names it",
            row.id
        );
    }

    // Coder is its own pack plus the built-ins — not every installed skill.
    let catalog =
        catalog_from_registry(&registry, &rows, Some(Role::Coder)).expect("the pack resolves");
    assert!(
        serves(&catalog, "/review"),
        "the built-ins stay: {catalog:?}"
    );
    assert!(serves(&catalog, "/test-driven-development"), "{catalog:?}");
    assert!(
        !serves(&catalog, "/frontend-design"),
        "a skill outside the pack is not the role's: {catalog:?}"
    );

    // A pack that names a skill the install no longer has is an error, not a
    // shorter pack.
    let without: Vec<StoredSkill> = rows
        .iter()
        .filter(|row| row.id != "systematic-debugging")
        .cloned()
        .collect();
    let registry =
        installed_skill_registry(&without, &data_dir).expect("the remaining install registers");
    let error = catalog_from_registry(&registry, &without, Some(Role::Coder))
        .expect_err("a pack that lost a skill must fail closed");
    assert!(
        error.contains("systematic-debugging"),
        "the refusal names the missing skill: {error}"
    );
}
