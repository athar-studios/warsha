use super::*;

// ---- R-BRIDGE-B5: a run owns its preview, and a preview dies with its run.

/// A project in the store, which is what a run needs before it can start.
async fn stored_project(store: &Store) -> Project {
    let project = Project {
        id: ProjectId::new(),
        name: "Preview Project".to_string(),
        description: "R-BRIDGE-B5".to_string(),
        language: "en".to_string(),
        created_at: Utc::now(),
        updated_at: Utc::now(),
        repo_path: None,
        repo_url: None,
        ..Default::default()
    };
    store
        .create_project(&project)
        .await
        .expect("the project is stored");
    project
}

/// The daemon, its store and the probe command line, with the probe admitted.
///
/// A preview's command line names this test binary as its program, so the
/// owner's configuration is what admits that exact path — the same wiring the
/// preview RPC test above uses.
async fn preview_state(data_dir: &std::path::Path) -> (Arc<DaemonState>, Arc<Store>, String) {
    let command = probe_line("preview_probe");
    let program = command
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .to_string();
    let (state, store) = test_state_with(data_dir, move |config| {
        config.allowed_commands = vec![program];
    })
    .await;
    (state, store, command)
}

/// T1 (R-BRIDGE-B5 D3): a second live run on the project never inherits the
/// server the first one owns.
#[tokio::test]
async fn second_run_never_inherits_a_live_server() {
    let temp = crate::test_util::fresh_tempdir();
    let (state, store, command) = preview_state(temp.path()).await;
    let project = stored_project(&store).await;
    let rpc = WarshaRpc::new(state.clone());

    let first = rpc
        .start_run(
            &owner_ext(),
            project.id,
            "the first run".to_string(),
            None,
            None,
            None,
        )
        .await
        .expect("run A starts");
    let started = rpc
        .start_preview(&owner_ext(), project.id.to_string(), command.clone())
        .await
        .expect("run A starts the project's preview");

    let second = rpc
        .start_run(
            &owner_ext(),
            project.id,
            "the second run".to_string(),
            None,
            None,
            None,
        )
        .await
        .expect("run B starts");
    // Run B is the project's newest live run, so it is the run context a
    // `preview.start` call arrives in (the wire carries no run id, D4).
    let runs = store.list_runs(project.id).await.expect("the runs list");
    assert_eq!(
        runs.first().map(|run| run.id),
        Some(second.id),
        "run B is the newest run of the project"
    );

    let error = rpc
        .start_preview(&owner_ext(), project.id.to_string(), command)
        .await
        .expect_err("run B cannot take the server run A owns");
    let message = format!("{error:?}");
    assert!(message.contains("owned by run"), "{message}");
    assert!(message.contains(&first.id.0.to_string()), "{message}");
    assert!(message.contains(&second.id.0.to_string()), "{message}");

    // The refusal took nothing: run A's server is still A's own. The RPC would
    // answer in run B's context now, which is exactly why this reads A's.
    assert_eq!(
        state
            .previews
            .status(&project.id.to_string(), Some(&first.id.0.to_string()))
            .await
            .expect("run A's server still answers for run A")
            .process_id,
        started.process_id
    );

    // And run A's close is what takes it down, not run B.
    rpc.cancel_run(&owner_ext(), first.id, None)
        .await
        .expect("run A closes");
    assert_eq!(
        state
            .processes
            .status(&started.process_id)
            .await
            .expect("the server is tracked"),
        ProcessStatus::Stopped
    );
    assert!(state.previews.list().await.is_empty());
}

/// T2 (R-BRIDGE-B5 D2): the terminal `runs.advance` arm stops the server the
/// run owned and drops its entry.
#[tokio::test]
async fn terminal_advance_stops_the_owned_server() {
    let temp = crate::test_util::fresh_tempdir();
    let (state, store, command) = preview_state(temp.path()).await;
    let project = stored_project(&store).await;
    let rpc = WarshaRpc::new(state.clone());

    let run = rpc
        .start_run(
            &owner_ext(),
            project.id,
            "a run".to_string(),
            None,
            None,
            None,
        )
        .await
        .expect("the run starts");
    let started = rpc
        .start_preview(&owner_ext(), project.id.to_string(), command)
        .await
        .expect("the run starts the project's preview");

    // `Feedback` is the last stage, so advancing a run there completes it — the
    // terminal arm the hook sits on. The stage is moved directly, as the Gate C
    // tests move it, so no model call is involved.
    let mut stored = store.get_run(run.id).await.expect("the run is stored");
    stored.current_stage = Stage::Feedback;
    store.update_run(&stored).await.expect("the stage moves");

    let finished = rpc
        .advance_run(&owner_ext(), run.id)
        .await
        .expect("the run advances");
    assert_eq!(finished.status, RunStatus::Completed);

    assert_eq!(
        state
            .processes
            .status(&started.process_id)
            .await
            .expect("the server is tracked"),
        ProcessStatus::Stopped,
        "the run's server outlived the run"
    );
    assert!(
        state.previews.list().await.is_empty(),
        "a completed run left a preview entry behind"
    );
    assert!(
        rpc.preview_status(&owner_ext(), project.id.to_string())
            .await
            .is_err(),
        "preview.status still answered for a finished run"
    );
}

/// T3 (R-BRIDGE-B5 D2): `runs.cancel` stops the server the run owned.
#[tokio::test]
async fn cancel_stops_the_owned_server() {
    let temp = crate::test_util::fresh_tempdir();
    let (state, store, command) = preview_state(temp.path()).await;
    let project = stored_project(&store).await;
    let rpc = WarshaRpc::new(state.clone());

    let run = rpc
        .start_run(
            &owner_ext(),
            project.id,
            "a run".to_string(),
            None,
            None,
            None,
        )
        .await
        .expect("the run starts");
    let started = rpc
        .start_preview(&owner_ext(), project.id.to_string(), command)
        .await
        .expect("the run starts the project's preview");

    let cancelled = rpc
        .cancel_run(&owner_ext(), run.id, None)
        .await
        .expect("the run cancels");
    assert_eq!(cancelled.status, RunStatus::Cancelled);

    assert_eq!(
        state
            .processes
            .status(&started.process_id)
            .await
            .expect("the server is tracked"),
        ProcessStatus::Stopped,
        "a cancelled run left its server running"
    );
    assert!(
        state.previews.list().await.is_empty(),
        "a cancelled run left a preview entry behind"
    );
}

/// T4 (R-BRIDGE-B5 D3): a run that died without its close leaves an entry that
/// the next start/status for the project sweeps — never a refusal.
#[tokio::test]
async fn dead_run_entry_swept_lazily() {
    let temp = crate::test_util::fresh_tempdir();
    let (state, store, command) = preview_state(temp.path()).await;
    let project = stored_project(&store).await;
    let rpc = WarshaRpc::new(state.clone());

    let dead = rpc
        .start_run(
            &owner_ext(),
            project.id,
            "the run that dies".to_string(),
            None,
            None,
            None,
        )
        .await
        .expect("the run starts");
    let abandoned = rpc
        .start_preview(&owner_ext(), project.id.to_string(), command.clone())
        .await
        .expect("the run starts the project's preview");

    // The run record is killed directly: no hook, no `stop_run`, exactly the
    // crash a daemon restart hands over.
    let mut stored = store.get_run(dead.id).await.expect("the run is stored");
    stored.status = RunStatus::Cancelled;
    store.update_run(&stored).await.expect("the record moves");

    // The next status for the project is what sweeps the abandoned entry ...
    assert!(
        rpc.preview_status(&owner_ext(), project.id.to_string())
            .await
            .is_err(),
        "a dead run's preview still answered"
    );
    assert_eq!(
        state
            .processes
            .status(&abandoned.process_id)
            .await
            .expect("the swept server is tracked"),
        ProcessStatus::Stopped,
        "the swept server was left running"
    );

    // ... and the next run starts clean instead of being refused.
    let next = rpc
        .start_run(
            &owner_ext(),
            project.id,
            "the next run".to_string(),
            None,
            None,
            None,
        )
        .await
        .expect("the next run starts");
    let fresh = rpc
        .start_preview(&owner_ext(), project.id.to_string(), command)
        .await
        .expect("the next run starts a server of its own");
    assert_ne!(fresh.process_id, abandoned.process_id);

    rpc.cancel_run(&owner_ext(), next.id, None)
        .await
        .expect("the next run closes");
    assert!(state.previews.list().await.is_empty());
}

/// T5 (R-BRIDGE-B5 D2), the close half: a run closes cleanly even when the
/// server it owns cannot be stopped any more.
///
/// The poisoned stop path itself is the pipeline's
/// `stop_failure_never_fails_run_close`; this is the daemon's side of the same
/// claim — `runs.cancel` answers with the run, not with an error, when the
/// preview's stop finds nothing to kill.
#[tokio::test]
async fn a_run_closes_even_when_its_server_is_already_down() {
    let temp = crate::test_util::fresh_tempdir();
    let (state, store, command) = preview_state(temp.path()).await;
    let project = stored_project(&store).await;
    let rpc = WarshaRpc::new(state.clone());

    let run = rpc
        .start_run(
            &owner_ext(),
            project.id,
            "a run".to_string(),
            None,
            None,
            None,
        )
        .await
        .expect("the run starts");
    let started = rpc
        .start_preview(&owner_ext(), project.id.to_string(), command)
        .await
        .expect("the run starts the project's preview");
    // The server dies on its own: the entry is still the run's, the child is not.
    rpc.stop_preview(&owner_ext(), project.id.to_string())
        .await
        .expect("the server stops");

    let cancelled = rpc
        .cancel_run(&owner_ext(), run.id, None)
        .await
        .expect("the run still closes");
    assert_eq!(cancelled.status, RunStatus::Cancelled);
    assert_eq!(
        state
            .processes
            .status(&started.process_id)
            .await
            .expect("the server is tracked"),
        ProcessStatus::Stopped
    );
    assert!(
        state.previews.list().await.is_empty(),
        "the run's entry outlived the close"
    );
}
