use super::*;

/// P-E1a: the start-time refusal surfaces through `runs.start`, and the
/// owner's remedy — `budget.set` — makes the next `runs.start` succeed.
#[tokio::test]
async fn runs_start_refuses_over_budget_project_and_succeeds_after_budget_set() {
    let temp = crate::test_util::fresh_tempdir();
    let (state, store) = test_state(temp.path()).await;
    let rpc = WarshaRpc::new(state);
    let owner = owner_ext();

    let project = rpc
        .create_project(
            &owner,
            "Budget Start Project".to_string(),
            "Test start-time budget refusal".to_string(),
            "en".to_string(),
            None,
            None,
            None,
            None,
        )
        .await
        .expect("project created");
    let run = rpc
        .start_run(
            &owner,
            project.id,
            "Budgeted project".to_string(),
            None,
            None,
            None,
        )
        .await
        .expect("first run starts");

    // The project's newest run has spent its whole budget.
    let (mut stored, version) = store.get_run_versioned(run.id).await.unwrap();
    stored.budget_cents = Some(100);
    stored.spent_cents = 100;
    stored.status = RunStatus::Paused;
    store.update_run_cas(&stored, version).await.unwrap();

    // runs.start is refused with the pipeline's message naming both numbers.
    let err = rpc
        .start_run(
            &owner,
            project.id,
            "Second run".to_string(),
            None,
            None,
            None,
        )
        .await
        .expect_err("runs.start must refuse an over-budget project");
    assert!(
        err.message().contains("Project budget exhausted"),
        "unexpected error: {}",
        err.message()
    );
    assert!(
        err.message().contains("spent 100 of 100 cents"),
        "the refusal must name the spent and the budget: {}",
        err.message()
    );

    // budget.set raises the budget; the retried runs.start now succeeds and
    // the new run carries the raised budget.
    rpc.set_budget(&owner, project.id, 500)
        .await
        .expect("budget.set succeeds");
    let second = rpc
        .start_run(
            &owner,
            project.id,
            "Second run".to_string(),
            None,
            None,
            None,
        )
        .await
        .expect("runs.start succeeds after budget.set");
    assert_eq!(second.budget_cents, Some(500));
    // M-1: intake is dispatched on a background task, so the 1-cent charge it
    // records lands just after `runs.start` returns.
    await_intake_settled(&store, second.id).await;
    let settled = store.get_run(second.id).await.expect("the run is read");
    assert_eq!(settled.spent_cents, 1);
}

/// D-R11-BUDGET-1: the budget passed to `runs.start` is the budget the run
/// records. Before the fix the argument did not exist, so a start recorded
/// the inherited budget (here the prior run's 700) and ignored the owner's 5.
#[tokio::test]
async fn runs_start_records_the_budget_it_was_given() {
    let temp = crate::test_util::fresh_tempdir();
    let (state, store) = test_state(temp.path()).await;
    let rpc = WarshaRpc::new(state);
    let owner = owner_ext();

    let project = rpc
        .create_project(
            &owner,
            "Explicit Start Budget".to_string(),
            "The start call names the budget".to_string(),
            "en".to_string(),
            None,
            None,
            None,
            None,
        )
        .await
        .expect("project created");
    let first = rpc
        .start_run(
            &owner,
            project.id,
            "Inherited budget".to_string(),
            None,
            None,
            None,
        )
        .await
        .expect("first run starts");
    let (mut stored, version) = store.get_run_versioned(first.id).await.unwrap();
    stored.budget_cents = Some(700);
    stored.status = RunStatus::Paused;
    store.update_run_cas(&stored, version).await.unwrap();

    let started = rpc
        .start_run(
            &owner,
            project.id,
            "Owner set five cents".to_string(),
            None,
            None,
            Some(5),
        )
        .await
        .expect("runs.start with an explicit budget succeeds");
    assert_eq!(started.budget_cents, Some(5));
    let recorded = store.get_run(started.id).await.unwrap();
    assert_eq!(recorded.budget_cents, Some(5));
}

/// N2 fix: `budget.set` and `budget.show` on a brand-new project with no runs
/// must succeed without returning "No runs found for project".
#[tokio::test]
async fn budget_set_and_show_succeed_on_runless_project() {
    let temp = crate::test_util::fresh_tempdir();
    let (state, _store) = test_state(temp.path()).await;
    let rpc = WarshaRpc::new(state);
    let owner = owner_ext();

    let project = rpc
        .create_project(
            &owner,
            "Runless Budget Project".to_string(),
            "A project that has no runs yet".to_string(),
            "ar".to_string(),
            None,
            None,
            None,
            None,
        )
        .await
        .expect("project created");

    // 1. Calling show_budget before any run exists returns spent: 0, budget: None
    let initial_status = rpc
        .show_budget(&owner, project.id)
        .await
        .expect("show_budget on runless project must succeed");
    assert_eq!(initial_status.project_id, project.id);
    assert_eq!(initial_status.spent_cents, 0);
    assert_eq!(initial_status.budget_cents, None);
    assert_eq!(initial_status.remaining_cents, None);

    // 2. Calling set_budget on runless project succeeds (does NOT error with "No runs found for project")
    rpc.set_budget(&owner, project.id, 2500)
        .await
        .expect("set_budget on runless project must succeed");

    // 3. Calling show_budget again reflects the pending budget
    let updated_status = rpc
        .show_budget(&owner, project.id)
        .await
        .expect("show_budget after set_budget on runless project must succeed");
    assert_eq!(updated_status.project_id, project.id);
    assert_eq!(updated_status.spent_cents, 0);
    assert_eq!(updated_status.budget_cents, Some(2500));
    assert_eq!(updated_status.remaining_cents, Some(2500));

    // 4. Start a run for that project — start_run consumes the pending budget and applies it to the run
    let run = rpc
        .start_run(
            &owner,
            project.id,
            "Build an online bookstore".to_string(),
            None,
            None,
            None,
        )
        .await
        .expect("start_run must succeed");
    assert_eq!(run.budget_cents, Some(2500));
    // M-1: intake is dispatched on a background task, so the 1-cent charge it
    // records lands just after `runs.start` returns.
    await_intake_settled(&_store, run.id).await;

    // 5. show_budget after run creation must report the pending cents stored on the run (not None)
    let post_run_status = rpc
        .show_budget(&owner, project.id)
        .await
        .expect("show_budget after start_run must succeed");
    assert_eq!(post_run_status.project_id, project.id);
    assert_eq!(post_run_status.spent_cents, 1);
    assert_eq!(post_run_status.budget_cents, Some(2500));
    assert_eq!(post_run_status.remaining_cents, Some(2499));

    // 6. Calling show_budget / set_budget on a non-existent project fails with error
    let non_existent = ProjectId(uuid::Uuid::new_v4());
    assert!(
        rpc.show_budget(&owner, non_existent).await.is_err(),
        "show_budget on non-existent project must fail"
    );
    assert!(
        rpc.set_budget(&owner, non_existent, 1000).await.is_err(),
        "set_budget on non-existent project must fail"
    );
}

#[tokio::test]
async fn apply_start_budget_propagates_failure() {
    let temp = crate::test_util::fresh_tempdir();
    let (state, store) = test_state(temp.path()).await;
    let project = Project {
        id: ProjectId::new(),
        name: "Budget Error Project".to_string(),
        description: "Test".to_string(),
        language: "en".to_string(),
        created_at: Utc::now(),
        updated_at: Utc::now(),
        ..Default::default()
    };
    store
        .create_project(&project)
        .await
        .expect("project created");
    let phantom_run = Run {
        id: RunId::new(),
        project_id: project.id,
        current_stage: Stage::Idea,
        gate_states: HashMap::new(),
        artifacts: HashMap::new(),
        created_at: Utc::now(),
        updated_at: Utc::now(),
        status: RunStatus::Running,
        budget_cents: None,
        spent_cents: 0,
        worktree_path: None,
        worktree_branch: None,
        confinement: None,
        run_mode: warsha_core::RunMode::Agent,
    };

    let result = crate::apply_start_budget(&state, project.id, phantom_run, Some(500)).await;
    assert!(
        result.is_err(),
        "apply_start_budget must propagate set_run_budget failure rather than swallow it"
    );
}

#[tokio::test]
async fn runs_start_budget_failure_marks_run_failed_and_leaves_no_running_row() {
    let temp = crate::test_util::fresh_tempdir();
    let (state, store) = test_state(temp.path()).await;
    let rpc = WarshaRpc::new(state);
    let owner = owner_ext();

    let project = rpc
        .create_project(
            &owner,
            "Injected Budget Fail".to_string(),
            "Budget fail test".to_string(),
            "en".to_string(),
            None,
            None,
            None,
            None,
        )
        .await
        .expect("project created");

    sqlx::query(
        "CREATE TRIGGER fail_budget_update BEFORE UPDATE OF budget_cents ON runs \
         WHEN OLD.version >= 2 \
         BEGIN SELECT RAISE(ABORT, 'injected budget persistence failure'); END;",
    )
    .execute(store.pool())
    .await
    .expect("trigger created");

    let start_res = rpc
        .start_run(
            &owner,
            project.id,
            "Build something".to_string(),
            None,
            None,
            Some(500),
        )
        .await;
    assert!(
        start_res.is_err(),
        "runs.start must fail when budget update fails"
    );

    let runs = rpc
        .list_runs(&owner, project.id)
        .await
        .expect("runs listed");
    assert!(
        !runs
            .iter()
            .any(|r| r.status == warsha_core::RunStatus::Running),
        "no running row must remain after start budget failure: {:?}",
        runs
    );
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].status, warsha_core::RunStatus::Failed);
}

#[tokio::test]
async fn runs_start_budget_failure_cleans_up_worktree_dir() {
    let temp = crate::test_util::fresh_tempdir();
    let (state, store) = test_state(temp.path()).await;
    let rpc = WarshaRpc::new(state.clone());
    let owner = owner_ext();

    let repo_dir = crate::test_util::fresh_tempdir();
    std::fs::write(repo_dir.path().join("base.txt"), "base").expect("base file");
    for args in [
        vec!["init", "-q"],
        vec!["config", "user.email", "test@example.com"],
        vec!["config", "user.name", "Test"],
        vec!["add", "."],
        vec!["commit", "-qm", "base"],
    ] {
        let status = std::process::Command::new("git")
            .current_dir(repo_dir.path())
            .args(&args)
            .status()
            .expect("git runs");
        assert!(status.success(), "git {args:?} failed");
    }

    let project = rpc
        .create_project(
            &owner,
            "Budget Fail Worktree Cleanup".to_string(),
            "Budget fail worktree test".to_string(),
            "en".to_string(),
            None,
            None,
            Some(repo_dir.path().to_str().expect("utf8 path").to_string()),
            None,
        )
        .await
        .expect("project created");

    sqlx::query(
        "CREATE TRIGGER fail_budget_update_cleanup BEFORE UPDATE OF budget_cents ON runs \
         WHEN OLD.version >= 3 \
         BEGIN SELECT RAISE(ABORT, 'injected budget persistence failure'); END;",
    )
    .execute(store.pool())
    .await
    .expect("trigger created");

    let start_res = rpc
        .start_run(
            &owner,
            project.id,
            "Build something".to_string(),
            None,
            None,
            Some(500),
        )
        .await;
    assert!(
        start_res.is_err(),
        "runs.start must fail when budget update fails"
    );

    let runs = rpc
        .list_runs(&owner, project.id)
        .await
        .expect("runs listed");
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].status, warsha_core::RunStatus::Failed);

    let worktree_path_str = runs[0]
        .worktree_path
        .as_ref()
        .expect("worktree path recorded on run");
    let worktree_path = std::path::PathBuf::from(worktree_path_str);

    // N13-4 proving assertion: worktree directory must be removed from disk
    assert!(
        !worktree_path.exists(),
        "worktree directory `{}` must be cleaned up on budget failure",
        worktree_path.display()
    );

    // In-memory map must also be clean
    assert!(
        !state.run_worktrees.read().await.contains_key(&runs[0].id),
        "run_worktrees map must not contain failed run"
    );
}

#[tokio::test]
async fn fallback_cleanup_deregisters_worktree_and_deletes_branch_when_map_entry_missing() {
    let temp = crate::test_util::fresh_tempdir();
    let (state, store) = test_state(temp.path()).await;
    let rpc = WarshaRpc::new(state.clone());
    let owner = owner_ext();

    let repo_dir = crate::test_util::fresh_tempdir();
    std::fs::write(repo_dir.path().join("base.txt"), "base").expect("base file");
    for args in [
        vec!["init", "-q"],
        vec!["config", "user.email", "test@example.com"],
        vec!["config", "user.name", "Test"],
        vec!["add", "."],
        vec!["commit", "-qm", "base"],
    ] {
        let status = std::process::Command::new("git")
            .current_dir(repo_dir.path())
            .args(&args)
            .status()
            .expect("git runs");
        assert!(status.success(), "git {args:?} failed");
    }

    let project = rpc
        .create_project(
            &owner,
            "Fallback Cleanup Proving Project".to_string(),
            "Testing fallback cleanup arm".to_string(),
            "en".to_string(),
            None,
            None,
            Some(repo_dir.path().to_str().expect("utf8 path").to_string()),
            None,
        )
        .await
        .expect("project created");

    let run_id = RunId::new();
    let worktrees_root = crate::test_util::fresh_tempdir();
    let worktree = warsha_pipeline::create_run_worktree(
        repo_dir.path(),
        worktrees_root.path(),
        &run_id.0.to_string(),
        "HEAD",
    )
    .await
    .expect("worktree created");

    let branch_name = format!("warsha/run-{}", run_id.0);

    assert!(worktree.path.exists());
    let list_out = std::process::Command::new("git")
        .current_dir(repo_dir.path())
        .args(["worktree", "list", "--porcelain"])
        .output()
        .expect("worktree list");
    assert!(String::from_utf8_lossy(&list_out.stdout)
        .contains(&worktree.path.to_string_lossy().to_string()));

    let branch_out = std::process::Command::new("git")
        .current_dir(repo_dir.path())
        .args(["branch", "--list", &branch_name])
        .output()
        .expect("branch list");
    assert!(String::from_utf8_lossy(&branch_out.stdout).contains(&branch_name));

    let run = Run {
        id: run_id,
        project_id: project.id,
        current_stage: Stage::Idea,
        gate_states: HashMap::new(),
        artifacts: HashMap::new(),
        created_at: Utc::now(),
        updated_at: Utc::now(),
        status: RunStatus::Running,
        budget_cents: None,
        spent_cents: 0,
        worktree_path: Some(worktree.path.to_string_lossy().to_string()),
        worktree_branch: Some(branch_name.clone()),
        confinement: None,
        run_mode: warsha_core::RunMode::Agent,
    };
    store.create_run(&run).await.expect("run created");

    // Explicitly assert state.run_worktrees map entry is missing
    assert!(!state.run_worktrees.read().await.contains_key(&run_id));

    // Inject budget update failure
    sqlx::query(
        "CREATE TRIGGER fail_budget_update_fallback BEFORE UPDATE OF budget_cents ON runs \
         BEGIN SELECT RAISE(ABORT, 'injected budget persistence failure'); END;",
    )
    .execute(store.pool())
    .await
    .expect("trigger created");

    let res = crate::apply_start_budget(&state, project.id, run, Some(500)).await;
    assert!(res.is_err(), "apply_start_budget must fail");

    // 1. Directory removed
    assert!(
        !worktree.path.exists(),
        "worktree directory must be removed in fallback arm"
    );

    // 2. Worktree deregistered
    let list_after = std::process::Command::new("git")
        .current_dir(repo_dir.path())
        .args(["worktree", "list", "--porcelain"])
        .output()
        .expect("worktree list");
    let list_str = String::from_utf8_lossy(&list_after.stdout);
    assert!(
        !list_str.contains(&worktree.path.to_string_lossy().to_string()),
        "worktree must be deregistered from git"
    );

    // 3. Run branch deleted
    let branch_after = std::process::Command::new("git")
        .current_dir(repo_dir.path())
        .args(["branch", "--list", &branch_name])
        .output()
        .expect("branch list");
    let branch_str = String::from_utf8_lossy(&branch_after.stdout);
    assert!(
        branch_str.trim().is_empty(),
        "run branch must be deleted in fallback arm"
    );
}

#[tokio::test]
async fn fallback_cleanup_uses_worktree_branch_hint_when_porcelain_lookup_yields_none() {
    let temp = crate::test_util::fresh_tempdir();
    let (state, store) = test_state(temp.path()).await;
    let rpc = WarshaRpc::new(state.clone());
    let owner = owner_ext();

    let repo_dir = crate::test_util::fresh_tempdir();
    std::fs::write(repo_dir.path().join("base.txt"), "base").expect("base file");
    for args in [
        vec!["init", "-q"],
        vec!["config", "user.email", "test@example.com"],
        vec!["config", "user.name", "Test"],
        vec!["add", "."],
        vec!["commit", "-qm", "base"],
    ] {
        let status = std::process::Command::new("git")
            .current_dir(repo_dir.path())
            .args(&args)
            .status()
            .expect("git runs");
        assert!(status.success(), "git {args:?} failed");
    }

    let project = rpc
        .create_project(
            &owner,
            "Fallback Hint Proving Project".to_string(),
            "Testing fallback branch hint".to_string(),
            "en".to_string(),
            None,
            None,
            Some(repo_dir.path().to_str().expect("utf8 path").to_string()),
            None,
        )
        .await
        .expect("project created");

    let run_id = RunId::new();
    let branch_name = format!("warsha/run-{}", run_id.0);

    // Create the branch in the git repo directly without registering a worktree
    // so porcelain lookup yields None
    let status = std::process::Command::new("git")
        .current_dir(repo_dir.path())
        .args(["branch", &branch_name])
        .status()
        .expect("git branch created");
    assert!(status.success());

    // Create a non-existent dummy worktree path
    let non_existent_wt_path = repo_dir.path().join("does-not-exist-worktree");

    let run = Run {
        id: run_id,
        project_id: project.id,
        current_stage: Stage::Idea,
        gate_states: HashMap::new(),
        artifacts: HashMap::new(),
        created_at: Utc::now(),
        updated_at: Utc::now(),
        status: RunStatus::Running,
        budget_cents: None,
        spent_cents: 0,
        worktree_path: Some(non_existent_wt_path.to_string_lossy().to_string()),
        worktree_branch: Some(branch_name.clone()),
        confinement: None,
        run_mode: warsha_core::RunMode::Agent,
    };
    store.create_run(&run).await.expect("run created");

    // Inject budget update failure
    sqlx::query(
        "CREATE TRIGGER fail_budget_update_fallback_hint BEFORE UPDATE OF budget_cents ON runs \
         BEGIN SELECT RAISE(ABORT, 'injected budget persistence failure'); END;",
    )
    .execute(store.pool())
    .await
    .expect("trigger created");

    let res = crate::apply_start_budget(&state, project.id, run, Some(500)).await;
    assert!(res.is_err(), "apply_start_budget must fail");

    // Verify run branch was deleted using run.worktree_branch hint
    let branch_after = std::process::Command::new("git")
        .current_dir(repo_dir.path())
        .args(["branch", "--list", &branch_name])
        .output()
        .expect("branch list");
    let branch_str = String::from_utf8_lossy(&branch_after.stdout);
    assert!(
        branch_str.trim().is_empty(),
        "run branch must be deleted via fallback branch hint when porcelain lookup yields None"
    );
}

#[tokio::test]
async fn fallback_cleanup_branch_hint_preserves_non_warsha_branch_prefix_guard() {
    let temp = crate::test_util::fresh_tempdir();
    let (state, store) = test_state(temp.path()).await;
    let rpc = WarshaRpc::new(state.clone());
    let owner = owner_ext();

    let repo_dir = crate::test_util::fresh_tempdir();
    std::fs::write(repo_dir.path().join("base.txt"), "base").expect("base file");
    for args in [
        vec!["init", "-q"],
        vec!["config", "user.email", "test@example.com"],
        vec!["config", "user.name", "Test"],
        vec!["add", "."],
        vec!["commit", "-qm", "base"],
    ] {
        let status = std::process::Command::new("git")
            .current_dir(repo_dir.path())
            .args(&args)
            .status()
            .expect("git runs");
        assert!(status.success(), "git {args:?} failed");
    }

    let project = rpc
        .create_project(
            &owner,
            "Prefix Guard Proving Project".to_string(),
            "Testing prefix guard on branch hint".to_string(),
            "en".to_string(),
            None,
            None,
            Some(repo_dir.path().to_str().expect("utf8 path").to_string()),
            None,
        )
        .await
        .expect("project created");

    // Create a custom branch without warsha/run- prefix
    let safe_branch = "user-protected-branch";
    let status = std::process::Command::new("git")
        .current_dir(repo_dir.path())
        .args(["branch", safe_branch])
        .status()
        .expect("git branch created");
    assert!(status.success());

    let run_id = RunId::new();
    let non_existent_wt_path = repo_dir.path().join("does-not-exist-worktree");

    let run = Run {
        id: run_id,
        project_id: project.id,
        current_stage: Stage::Idea,
        gate_states: HashMap::new(),
        artifacts: HashMap::new(),
        created_at: Utc::now(),
        updated_at: Utc::now(),
        status: RunStatus::Running,
        budget_cents: None,
        spent_cents: 0,
        worktree_path: Some(non_existent_wt_path.to_string_lossy().to_string()),
        worktree_branch: Some(safe_branch.to_string()),
        confinement: None,
        run_mode: warsha_core::RunMode::Agent,
    };
    store.create_run(&run).await.expect("run created");

    // Inject budget update failure
    sqlx::query(
        "CREATE TRIGGER fail_budget_update_prefix_guard BEFORE UPDATE OF budget_cents ON runs \
         BEGIN SELECT RAISE(ABORT, 'injected budget persistence failure'); END;",
    )
    .execute(store.pool())
    .await
    .expect("trigger created");

    let res = crate::apply_start_budget(&state, project.id, run, Some(500)).await;
    assert!(res.is_err(), "apply_start_budget must fail");

    // Verify protected branch was NOT deleted because of prefix guard
    let branch_after = std::process::Command::new("git")
        .current_dir(repo_dir.path())
        .args(["branch", "--list", safe_branch])
        .output()
        .expect("branch list");
    let branch_str = String::from_utf8_lossy(&branch_after.stdout);
    assert!(
        branch_str.contains(safe_branch),
        "protected branch without warsha/run- prefix must not be deleted by fallback hint"
    );
}

#[tokio::test]
async fn explicit_budget_on_runs_start_lifts_project_exhaustion() {
    let temp = crate::test_util::fresh_tempdir();
    let (state, _store) = test_state(temp.path()).await;
    let rpc = WarshaRpc::new(state);
    let owner = owner_ext();

    let project = rpc
        .create_project(
            &owner,
            "Exhausted Budget Project".to_string(),
            "Testing budget exhaustion lift".to_string(),
            "en".to_string(),
            None,
            None,
            None,
            None,
        )
        .await
        .expect("project created");

    // Start first run with budget 0: project budget becomes 0, spent 0 (exhausted)
    let first = rpc
        .start_run(
            &owner,
            project.id,
            "Run 1 with zero budget".to_string(),
            None,
            None,
            Some(0),
        )
        .await
        .expect("start_run with budget 0 succeeds");
    assert_eq!(first.budget_cents, Some(0));

    // Starting a second run with None for budget_cents fails because project budget is exhausted
    let err = rpc
        .start_run(
            &owner,
            project.id,
            "Run 2 without budget".to_string(),
            None,
            None,
            None,
        )
        .await
        .expect_err("second run without explicit budget must be refused due to project exhaustion");
    assert!(
        err.message().contains("spent 0 of 0 cents")
            || err.message().to_lowercase().contains("exhausted"),
        "error must cite exhaustion: {:?}",
        err.message()
    );

    // Starting a third run with an explicit budget of 11 lifts exhaustion and succeeds
    let third = rpc
        .start_run(
            &owner,
            project.id,
            "Run 3 with explicit budget 11".to_string(),
            None,
            None,
            Some(11),
        )
        .await
        .expect("start_run with explicit budget 11 must succeed and lift project exhaustion");
    assert_eq!(third.budget_cents, Some(11));
}
