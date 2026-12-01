use super::*;

#[tokio::test]
async fn process_and_mcp_control_refuse_an_unlisted_program_and_a_remote_transport() {
    let temp = crate::test_util::fresh_tempdir();
    // Only the fixture program is admitted, by configuration rather than by a
    // caller.
    let fixture = fixture_program(temp.path());
    let allowed = fixture.clone();
    let (state, _store) = test_state_with(temp.path(), move |config| {
        config.allowed_commands = vec![allowed];
    })
    .await;
    let rpc = WarshaRpc::new(state);
    let ext = owner_ext();

    for (command, args) in [
        ("rm", vec!["-rf".to_string()]),
        ("sh", vec![]),
        ("npm", vec![]),
        ("", vec![]),
    ] {
        let error = rpc
            .spawn_process(&ext, command.to_string(), args, HashMap::new())
            .await
            .expect_err(&format!("`{command}` was started"));
        assert_eq!(
            rpc_error_code(&error),
            auth::rpc_codes::POLICY_REFUSED,
            "`{command}` was refused for a reason other than the policy"
        );
    }

    // An environment variable that changes execution is refused on its own.
    for key in ["PATH", "LD_PRELOAD", "NODE_OPTIONS"] {
        let mut env = HashMap::new();
        env.insert(key.to_string(), "/tmp".to_string());
        let error = rpc
            .spawn_process(&ext, "cargo".to_string(), vec![], env)
            .await
            .expect_err(&format!("{key} was handed to a child"));
        assert_eq!(
            rpc_error_code(&error),
            auth::rpc_codes::POLICY_REFUSED,
            "{key} reached a child process"
        );
    }

    // An allowed program is still startable: the policy restricts, it does not
    // disable the daemon's own workflow.
    let started = rpc
        .spawn_process(&ext, fixture, vec!["--list".to_string()], HashMap::new())
        .await
        .expect("an allowed program starts");
    rpc.stop_process(&ext, started).await.ok();

    // MCP transports: a stdio program is bounded like a spawn, and a remote one is
    // bounded to a secure or loopback endpoint.
    let unlisted =
        warsha_pipeline::mcp_transport::McpServerConfig::new_stdio("bad", "sh", Vec::new());
    let error = rpc
        .connect_mcp(&ext, unlisted)
        .await
        .expect_err("an unlisted stdio MCP server connected");
    assert_eq!(rpc_error_code(&error), auth::rpc_codes::POLICY_REFUSED);

    for url in [
        "http://evil.example/mcp",
        "file:///etc/passwd",
        "http://169.254.169.254/latest",
    ] {
        let error = rpc
            .connect_mcp(
                &ext,
                warsha_pipeline::mcp_transport::McpServerConfig::new_http("remote", url),
            )
            .await
            .expect_err(&format!("{url} was recorded"));
        assert_eq!(
            rpc_error_code(&error),
            auth::rpc_codes::POLICY_REFUSED,
            "{url} passed the transport policy"
        );
    }
    rpc.connect_mcp(
        &ext,
        warsha_pipeline::mcp_transport::McpServerConfig::new_http(
            "secure",
            "https://mcp.example/mcp",
        ),
    )
    .await
    .expect("an https MCP endpoint is allowed");
    rpc.connect_mcp(
        &ext,
        warsha_pipeline::mcp_transport::McpServerConfig::new_http(
            "local",
            "http://127.0.0.1:9100/mcp",
        ),
    )
    .await
    .expect("a loopback MCP endpoint is allowed");

    // None of it is reachable without the owner's role.
    let phone = uuid::Uuid::new_v4().to_string();
    let error = rpc
        .spawn_process(
            &paired_ext(&phone),
            "cargo".to_string(),
            vec![],
            HashMap::new(),
        )
        .await
        .expect_err("a paired device reached the process table");
    assert_eq!(rpc_error_code(&error), auth::rpc_codes::FORBIDDEN);
}

/// The same probe as a program plus args, which is what `mcp.connect` takes.
fn probe_command(test: &str) -> (String, Vec<String>) {
    let exe = std::env::current_exe().expect("the test binary names itself");
    (
        exe.to_string_lossy().into_owned(),
        vec![
            "--exact".to_string(),
            format!("tests::{test}"),
            "--ignored".to_string(),
            "--nocapture".to_string(),
        ],
    )
}

/// A program plus args that keeps running until the test stops it.
#[cfg(windows)]
fn long_running() -> (String, Vec<String>) {
    (
        "cmd".to_string(),
        vec!["/C".to_string(), "more".to_string()],
    )
}

/// A program plus args that keeps running until the test stops it (Unix).
#[cfg(not(windows))]
fn long_running() -> (String, Vec<String>) {
    ("sh".to_string(), vec!["-c".to_string(), "cat".to_string()])
}

#[tokio::test]
async fn process_rpcs_spawn_list_report_and_stop_a_real_process() {
    let temp = crate::test_util::fresh_tempdir();
    // The owner's own configuration is what admits a program: this test's
    // long-running stand-in is `cmd`/`sh`, which the default list deliberately
    // does not carry.
    let (state, _store) = test_state_with(temp.path(), |config| {
        config.allowed_commands = vec!["cmd".to_string(), "sh".to_string()];
    })
    .await;
    let rpc = WarshaRpc::new(state);
    let (command, args) = long_running();

    let id = rpc
        .spawn_process(&owner_ext(), command.clone(), args.clone(), HashMap::new())
        .await
        .expect("the process starts");
    assert_eq!(
        rpc.process_status(&owner_ext(), id.clone()).await.unwrap(),
        ProcessStatus::Running
    );
    let listed = rpc
        .list_processes(&owner_ext())
        .await
        .expect("the list is served");
    let process = listed.first().expect("the process is listed");
    assert_eq!(process.id, id);
    assert_eq!(process.command, command);
    assert_eq!(process.args, args);
    assert!(process.started_at.is_some());

    rpc.stop_process(&owner_ext(), id.clone())
        .await
        .expect("the process stops");
    assert_eq!(
        rpc.process_status(&owner_ext(), id.clone()).await.unwrap(),
        ProcessStatus::Stopped
    );

    // A second stop has nothing left to signal, and an unknown id is refused.
    assert!(rpc.stop_process(&owner_ext(), id).await.is_err());
    assert!(rpc
        .process_status(&owner_ext(), "proc-404".to_string())
        .await
        .is_err());
}

#[tokio::test]
async fn mcp_connect_requires_pinned_stdio_launch() {
    let temp = crate::test_util::fresh_tempdir();
    let (command, args) = probe_command("mcp_probe_server");
    // The policy must allow 'npx' and the probe command.
    let allowed_probe = command.clone();
    let (state, _store) = test_state_with(temp.path(), move |config| {
        config.allowed_commands = vec!["npx".to_string(), allowed_probe];
    })
    .await;
    let rpc = WarshaRpc::new(state);

    // (a) Unpinned npx launch: refused by wave2::require_pinned_launch BEFORE spawn.
    let unpinned_res = rpc
        .connect_mcp(
            &owner_ext(),
            warsha_pipeline::mcp_transport::McpServerConfig::new_stdio(
                "unpinned",
                "npx".to_string(),
                vec!["pkg".to_string()],
            ),
        )
        .await;
    let err = unpinned_res.expect_err("an unpinned npx launch must be refused");
    assert_eq!(rpc_error_code(&err), auth::rpc_codes::POLICY_REFUSED);
    assert!(
        err.message().contains("unpinned package `pkg`"),
        "expected unpinned package message, got: {}",
        err.message()
    );

    // (b) Pinned / safe launch: connects successfully using probe server.
    rpc.connect_mcp(
        &owner_ext(),
        warsha_pipeline::mcp_transport::McpServerConfig::new_stdio("pinned", command, args),
    )
    .await
    .expect("a valid probe command should connect");

    rpc.disconnect_mcp(&owner_ext(), "pinned".to_string())
        .await
        .expect("the server disconnects");
}

#[tokio::test]
async fn mcp_rpcs_connect_send_and_disconnect_a_stdio_server() {
    let temp = crate::test_util::fresh_tempdir();
    let (command, args) = probe_command("mcp_probe_server");
    // The stdio transport starts this test's own binary as the MCP server, and the
    // daemon's configuration is what admits that exact program.
    let allowed = command.clone();
    let (state, _store) = test_state_with(temp.path(), move |config| {
        config.allowed_commands = vec![allowed];
    })
    .await;
    let rpc = WarshaRpc::new(state);

    rpc.connect_mcp(
        &owner_ext(),
        warsha_pipeline::mcp_transport::McpServerConfig::new_stdio("files", command, args),
    )
    .await
    .expect("the server connects");
    let listed = rpc
        .list_mcp(&owner_ext())
        .await
        .expect("the list is served");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].status, warsha_pipeline::McpStatus::Connected);
    assert!(listed[0].process_id.is_some());
    // The handshake ran, so `mcp.list` reports what the server said it can do.
    assert_eq!(listed[0].tools, vec![PROBE_TOOL.to_string()]);

    let frame = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#;
    assert_eq!(
        rpc.send_mcp(&owner_ext(), "files".to_string(), frame.to_string())
            .await
            .expect("the frame is written"),
        frame
    );

    // `mcp.call` consults the permission table like every other path to the
    // transport (K6, R-KEEL row 6), and an empty table is `Ask`, so this owner
    // grants the tool the way the desktop would before the call below.
    rpc.set_mcp_permission(
        &owner_ext(),
        "files".to_string(),
        PROBE_TOOL.to_string(),
        warsha_pipeline::MCP_AGENT_ROLE.to_string(),
        "allow".to_string(),
    )
    .await
    .expect("the owner grants the probe tool");

    let call_res = rpc
        .call_mcp(
            &owner_ext(),
            "files".to_string(),
            PROBE_TOOL.to_string(),
            serde_json::json!({}),
        )
        .await
        .expect("call_mcp succeeds");
    assert!(!call_res.is_error);
    assert_eq!(call_res.content.len(), 1);
    match &call_res.content[0] {
        warsha_pipeline::mcp::McpContent::Text { text } => {
            assert_eq!(text, &format!("mcp called {PROBE_TOOL}"));
        }
        _ => panic!("expected text content"),
    }

    rpc.disconnect_mcp(&owner_ext(), "files".to_string())
        .await
        .expect("the server disconnects");
    let listed = rpc
        .list_mcp(&owner_ext())
        .await
        .expect("the list is served");
    assert_eq!(listed[0].status, warsha_pipeline::McpStatus::Disconnected);
    assert_eq!(listed[0].process_id, None);
    // Nothing is dialled for a *wired* name after the disconnect.
    assert!(rpc
        .send_mcp(&owner_ext(), "files".to_string(), "{}".to_string())
        .await
        .is_err());
}

/// The pipeline's own default, reached through the RPCs: a manager with **no** HTTP
/// client injected records an `http` config and dials nothing. Since R-EXT-4 the
/// daemon's startup injects one, so this pins the default rather than the daemon —
/// what a pipeline-only host (and every other test in this file) gets.
#[tokio::test]
async fn mcp_connect_records_an_http_transport_without_dialling_it() {
    let temp = crate::test_util::fresh_tempdir();
    let (state, _store) = test_state(temp.path()).await;
    let rpc = WarshaRpc::new(state);

    rpc.connect_mcp(
        &owner_ext(),
        warsha_pipeline::mcp_transport::McpServerConfig::new_http(
            "remote",
            "https://mcp.example/mcp",
        ),
    )
    .await
    .expect("the config is recorded");

    let listed = rpc
        .list_mcp(&owner_ext())
        .await
        .expect("the list is served");
    assert_eq!(listed[0].status, warsha_pipeline::McpStatus::Disconnected);
    assert_eq!(listed[0].process_id, None);
    assert!(rpc
        .list_processes(&owner_ext())
        .await
        .expect("the list is served")
        .is_empty());
    // The transport is recorded, not wired, and the error says so.
    let error = rpc
        .send_mcp(&owner_ext(), "remote".to_string(), "{}".to_string())
        .await
        .expect_err("nothing dials an http transport yet");
    assert!(format!("{error:?}").contains("not wired"));
}

#[tokio::test]
async fn preview_rpcs_start_report_and_stop_one_dev_server_per_project() {
    let temp = crate::test_util::fresh_tempdir();
    let command = probe_line("preview_probe");
    // A preview's command line names this test binary as its program, so the
    // owner's configuration is what admits that exact path.
    let program = command
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .to_string();
    let (state, _store) = test_state_with(temp.path(), move |config| {
        config.allowed_commands = vec![program];
    })
    .await;
    let rpc = WarshaRpc::new(state.clone());

    let started = rpc
        .start_preview(&owner_ext(), "project-1".to_string(), command.clone())
        .await
        .expect("the preview starts");
    assert_eq!(started.project_id, "project-1");
    // The dev server prints its address, and `preview.start` reports it (D4).
    assert_eq!(started.url.as_deref(), Some(PROBE_URL));
    let status = rpc
        .preview_status(&owner_ext(), "project-1".to_string())
        .await
        .expect("the preview is tracked");
    assert_eq!(status.process_id, started.process_id);
    assert_eq!(status.status, ProcessStatus::Running);
    assert_eq!(status.url.as_deref(), Some(PROBE_URL));
    // The dev server is a real child, so `process.list` sees it too.
    assert_eq!(
        rpc.list_processes(&owner_ext())
            .await
            .expect("the list is served")
            .len(),
        1
    );

    // One preview per project, and an unknown project is refused.
    assert!(rpc
        .start_preview(&owner_ext(), "project-1".to_string(), command)
        .await
        .is_err());
    assert!(rpc
        .preview_status(&owner_ext(), "nobody".to_string())
        .await
        .is_err());

    rpc.stop_preview(&owner_ext(), "project-1".to_string())
        .await
        .expect("the preview stops");
    assert_eq!(
        rpc.preview_status(&owner_ext(), "project-1".to_string())
            .await
            .expect("the preview is still tracked")
            .status,
        ProcessStatus::Stopped
    );
    // The process stays in the list as a stopped record.
    let listed = rpc
        .list_processes(&owner_ext())
        .await
        .expect("the list is served");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].status, ProcessStatus::Stopped);
}
