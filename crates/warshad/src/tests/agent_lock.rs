use super::*;

#[tokio::test]
async fn a_second_agent_state_call_answers_while_a_command_runs() {
    let temp = crate::test_util::fresh_tempdir();
    let (state, store) = test_state_with(temp.path(), |config| {
        config.allowed_commands = vec!["ping".to_string(), "sleep".to_string()];
    })
    .await;
    let rpc = WarshaRpc::new(state.clone());
    let owner = owner_ext();
    // The turn is a run's own loop (`agent.turn` is retired by OD-E2); the
    // mode `agent.state` answers is still the daemon-wide record.
    let run_id = approved_agent_run(&state, &store).await;
    state
        .agent_loop
        .write()
        .await
        .approve_agent_mode("owner")
        .expect("approve agent mode");

    #[cfg(windows)]
    let cmd_text = "run command ping -n 3 127.0.0.1".to_string();
    #[cfg(not(windows))]
    let cmd_text = "run command sleep 2".to_string();

    let state_clone = state.clone();
    let owner_clone = owner.clone();
    let turn_handle = tokio::spawn(async move {
        let rpc_bg = WarshaRpc::new(state_clone);
        rpc_bg.agent_turn_run(&owner_clone, run_id, cmd_text).await
    });

    // Give the turn time to prepare and enter child command execution
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;

    let start = std::time::Instant::now();
    let state_res = rpc.agent_state(&owner, None).await;
    let elapsed = start.elapsed();

    assert!(
        elapsed < std::time::Duration::from_millis(500),
        "agent.state was blocked across command execution: elapsed = {elapsed:?}"
    );
    let agent_state = state_res.expect("agent_state should succeed while command runs");
    assert_eq!(agent_state.mode, warsha_pipeline::AgentMode::Agent);

    let turn_res = turn_handle
        .await
        .expect("turn task finished")
        .expect("the run's turn succeeded");
    assert_eq!(turn_res.tools.len(), 1);
    assert!(
        turn_res.tools[0].success,
        "unexpected tool failure: {:?}",
        turn_res.tools[0]
    );
}

/// A run's todos are the run's: the turn's finished todo comes back on the
/// run's own result, and repeated reads of the daemon-wide record answer
/// without deadlocking and without showing it.
#[tokio::test]
async fn concurrent_agent_state_queries_answer_while_a_run_turn_keeps_its_todos() {
    let temp = crate::test_util::fresh_tempdir();
    let (state, store) = test_state_with(temp.path(), |config| {
        config.allowed_commands = vec!["ping".to_string(), "sleep".to_string()];
    })
    .await;
    let rpc = WarshaRpc::new(state.clone());
    let owner = owner_ext();
    let run_id = approved_agent_run(&state, &store).await;

    state
        .agent_loop
        .write()
        .await
        .approve_agent_mode("owner")
        .expect("approve agent mode");

    #[cfg(windows)]
    let cmd_text = "run command ping -n 2 127.0.0.1".to_string();
    #[cfg(not(windows))]
    let cmd_text = "run command sleep 1".to_string();

    let state_clone = state.clone();
    let owner_clone = owner.clone();
    let turn_handle = tokio::spawn(async move {
        let rpc_bg = WarshaRpc::new(state_clone);
        rpc_bg.agent_turn_run(&owner_clone, run_id, cmd_text).await
    });

    tokio::time::sleep(std::time::Duration::from_millis(60)).await;

    for _ in 0..5 {
        let st = rpc
            .agent_state(&owner, None)
            .await
            .expect("agent_state query");
        assert_eq!(st.mode, warsha_pipeline::AgentMode::Agent);
        // The running turn's todo lives in the run's own loop, so the
        // daemon-wide record has none to show.
        assert!(
            st.todos.is_empty(),
            "a run's turn wrote the daemon-wide record: {:?}",
            st.todos
        );
        tokio::time::sleep(std::time::Duration::from_millis(15)).await;
    }

    let turn_res = turn_handle
        .await
        .expect("turn task finished")
        .expect("the run's turn succeeded");
    assert_eq!(turn_res.tools.len(), 1);
    assert!(turn_res.tools[0].success);
    assert_eq!(turn_res.todos.len(), 1);
    assert_eq!(turn_res.todos[0].status, warsha_pipeline::TodoStatus::Done);

    let final_state = rpc
        .agent_state(&owner, None)
        .await
        .expect("final agent_state query");
    assert!(final_state.todos.is_empty());
}

#[tokio::test]
async fn agent_command_execution_obeys_daemon_allowed_commands_policy() {
    let temp = crate::test_util::fresh_tempdir();
    // A toolchain name and a program inside the data directory are both
    // admitted by configuration, so the test covers the two ways the
    // policy can allow a program.
    let fixture = fixture_program(temp.path());
    let allowed = fixture.clone();
    let (state, store) = test_state_with(temp.path(), move |config| {
        config.allowed_commands = vec!["cargo".to_string(), allowed];
    })
    .await;
    let rpc = WarshaRpc::new(state.clone());
    let owner = owner_ext();
    // The run's loop is built from this daemon's configuration, which is what
    // makes the per-run turn the one under test.
    let run_id = approved_agent_run(&state, &store).await;

    // Shell execution must be refused by the wired CommandPolicy
    let turn_res = rpc
        .agent_turn_run(&owner, run_id, "run command sh -c id".to_string())
        .await
        .expect("turn completes with failed tool result");
    assert_eq!(turn_res.tools.len(), 1);
    assert!(!turn_res.tools[0].success);
    assert!(turn_res.tools[0].output.contains("refused"));

    // Allow-listed cargo --version succeeds
    let turn_cargo = rpc
        .agent_turn_run(&owner, run_id, "run command cargo --version".to_string())
        .await
        .expect("turn completes with ok tool result");
    assert_eq!(turn_cargo.tools.len(), 1);
    assert!(turn_cargo.tools[0].success);
    assert!(turn_cargo.tools[0].output.contains("cargo"));

    // `git` is in the default allow-list but not in this daemon's
    // configured set (`cargo` and the data-directory fixture): a revert
    // to `CommandPolicy::default()` would run it, so this half makes the
    // test distinguish the wired configuration from the default.
    let turn_git = rpc
        .agent_turn_run(&owner, run_id, "run command git --version".to_string())
        .await
        .expect("turn completes with failed tool result");
    assert_eq!(turn_git.tools.len(), 1);
    assert!(
        !turn_git.tools[0].success,
        "git is default-allowed but was not configured, so it must be refused: {:?}",
        turn_git.tools[0]
    );
    assert!(
        turn_git.tools[0]
            .output
            .contains("not in the allowed commands list"),
        "expected the configured allow-list refusal, got {:?}",
        turn_git.tools[0].output
    );

    // A program admitted by configuration inside the data directory runs
    // under the same policy; the allow-list is not limited to bare names.
    let turn_ok = rpc
        .agent_turn_run(&owner, run_id, format!("run command \"{fixture}\" --list"))
        .await
        .expect("turn completes with ok tool result");
    assert_eq!(turn_ok.tools.len(), 1);
    assert!(turn_ok.tools[0].success);
    assert!(
        turn_ok.tools[0].output.contains("fixture"),
        "the allowed program's output is the turn's: {}",
        turn_ok.tools[0].output
    );
}

/// Two turns in one run must not interleave: the run's session covers
/// prepare → execute → finish, so the shorter turn finishes *after* the
/// longer one that started first. Without the session lock both execute at
/// once and the shorter one finishes first.
#[tokio::test]
async fn two_concurrent_turns_are_serialized_by_the_turn_gate() {
    let temp = crate::test_util::fresh_tempdir();
    let (state, store) = test_state_with(temp.path(), |config| {
        config.allowed_commands = vec!["ping".to_string(), "sleep".to_string()];
    })
    .await;
    let owner = owner_ext();
    let run_id = approved_agent_run(&state, &store).await;

    #[cfg(windows)]
    let (long_cmd, short_cmd) = (
        "run command ping -n 4 127.0.0.1".to_string(),
        "run command ping -n 2 127.0.0.1".to_string(),
    );
    #[cfg(not(windows))]
    let (long_cmd, short_cmd) = (
        "run command sleep 2".to_string(),
        "run command sleep 1".to_string(),
    );

    let started = std::time::Instant::now();
    let long_rpc = WarshaRpc::new(state.clone());
    let short_rpc = WarshaRpc::new(state.clone());
    let long_owner = owner.clone();
    let long = tokio::spawn(async move {
        let result = long_rpc.agent_turn_run(&long_owner, run_id, long_cmd).await;
        (result, started.elapsed())
    });
    // Let the first turn reach its command before the second asks for
    // the gate, so the two are genuinely concurrent.
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    let short_owner = owner.clone();
    let short = tokio::spawn(async move {
        let result = short_rpc
            .agent_turn_run(&short_owner, run_id, short_cmd)
            .await;
        (result, started.elapsed())
    });

    let (long_result, long_at) = long.await.expect("long turn task");
    let (short_result, short_at) = short.await.expect("short turn task");
    for (label, result) in [("long", long_result), ("short", short_result)] {
        let turn = result.expect("turn completes");
        assert_eq!(turn.tools.len(), 1);
        assert!(
            turn.tools[0].success,
            "{label} turn tool failed: {:?}",
            turn.tools[0]
        );
    }
    assert!(
        short_at > long_at,
        "the second turn finished before the first, so turns interleaved: \
         long={long_at:?} short={short_at:?}"
    );
}

/// The mode RPCs answer the daemon-wide record when they carry no run id, and
/// a turn is a run's own loop, so a switch to Plan no longer waits for a
/// command that is already executing: the barrier left with the retired
/// `agent.turn`. OD-E2b puts it back where it belongs — a `run_id` makes the
/// switch take the run's own session lock, which the turn holds throughout.
#[tokio::test]
async fn plan_mode_answers_while_a_runs_command_runs() {
    let temp = crate::test_util::fresh_tempdir();
    let (state, store) = test_state_with(temp.path(), |config| {
        config.allowed_commands = vec!["ping".to_string(), "sleep".to_string()];
    })
    .await;
    let rpc = WarshaRpc::new(state.clone());
    let owner = owner_ext();
    let run_id = approved_agent_run(&state, &store).await;

    state
        .agent_loop
        .write()
        .await
        .approve_agent_mode("owner")
        .expect("approve agent mode");

    #[cfg(windows)]
    let cmd_text = "run command ping -n 4 127.0.0.1".to_string();
    #[cfg(not(windows))]
    let cmd_text = "run command sleep 2".to_string();

    let state_clone = state.clone();
    let owner_clone = owner.clone();
    let turn_handle = tokio::spawn(async move {
        let rpc_bg = WarshaRpc::new(state_clone);
        rpc_bg.agent_turn_run(&owner_clone, run_id, cmd_text).await
    });

    // Give the turn time to start its command.
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;

    let start = std::time::Instant::now();
    let transition = rpc
        .return_agent_to_plan(&owner, None)
        .await
        .expect("plan_mode succeeds");
    let waited = start.elapsed();

    assert_eq!(transition.from, warsha_pipeline::AgentMode::Agent);
    assert_eq!(transition.to, warsha_pipeline::AgentMode::Plan);
    assert!(
        waited < std::time::Duration::from_millis(1500),
        "plan_mode waited for a run's command: waited = {waited:?}"
    );

    let agent_state = rpc.agent_state(&owner, None).await.expect("state");
    assert_eq!(agent_state.mode, warsha_pipeline::AgentMode::Plan);

    turn_handle
        .await
        .expect("turn task finished")
        .expect("the run's turn succeeded");
}
