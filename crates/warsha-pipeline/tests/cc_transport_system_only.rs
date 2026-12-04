#![allow(
    clippy::expect_used,
    clippy::panic,
    clippy::unwrap_used,
    unused_crate_dependencies
)]

//! D-RN-E2E-CC-1 at pipeline level: a stage routed to an Anthropic-shaped or
//! OpenAI-compatible endpoint (9Router `cc/...`) completes.
//!
//! Every pipeline stage sends its whole prompt as ONE `System` message. The owner's v0.4.0
//! e2e run got `HTTP 400 messages: at least one message is required` from Claude on the
//! Idea stage because the Anthropic adapter moves system text out of `messages`. The
//! loopback mock here behaves like that endpoint: 400 with that exact text when the
//! body carries no non-system message, 200 otherwise. No real network, no real model.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use chrono::Utc;
use serde_json::{json, Value};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::RwLock;
use warsha_core::{
    Project, ProjectId, ProviderKind, Role, RoleRouting, RoutingTarget, RunStatus, Stage,
};
use warsha_pipeline::{settings::SettingsStore, PipelineEngine};
use warsha_providers::{AnthropicProvider, OpenAIProvider, ProviderRouter};
use warsha_store::Store;

const MODEL: &str = "cc/claude-sonnet-5-5";
const EMPTY_MESSAGES: &str = "messages: at least one message is required";

type Bodies = Arc<Mutex<Vec<Value>>>;

fn fresh_tempdir() -> TempDir {
    if let Some(base) = std::env::var_os("CARGO_TARGET_TMPDIR") {
        let base = PathBuf::from(base);
        if base.is_dir() {
            if let Ok(dir) = TempDir::new_in(&base) {
                return dir;
            }
        }
    }
    TempDir::new().expect("tempdir for the test data")
}

async fn serve(mut socket: tokio::net::TcpStream, bodies: Bodies) {
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 8192];
    let head_end = loop {
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
        match socket.read(&mut chunk).await {
            Ok(n) if n > 0 => buf.extend_from_slice(&chunk[..n]),
            _ => return,
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let length: usize = head
        .lines()
        .find_map(|l| {
            l.to_ascii_lowercase()
                .strip_prefix("content-length:")
                .map(|v| v.trim().parse().unwrap_or(0))
        })
        .unwrap_or(0);
    while buf.len() < head_end + length {
        match socket.read(&mut chunk).await {
            Ok(n) if n > 0 => buf.extend_from_slice(&chunk[..n]),
            _ => return,
        }
    }
    let path = head.split_whitespace().nth(1).unwrap_or("").to_string();
    let anthropic_shape = path.ends_with("/v1/messages");
    let openai_shape = path.ends_with("/chat/completions");
    let (status, reply) = if !(anthropic_shape || openai_shape) {
        ("404 Not Found", json!({"error": "not found"}))
    } else {
        let value: Value =
            serde_json::from_slice(&buf[head_end..head_end + length]).unwrap_or(Value::Null);
        let non_system = value["messages"]
            .as_array()
            .map(|m| m.iter().filter(|x| x["role"] != "system").count())
            .unwrap_or(0);
        let code = value["max_tokens"] == 16000;
        bodies.lock().expect("lock").push(value);
        if non_system == 0 {
            (
                "400 Bad Request",
                json!({"type": "error", "error": {"type": "invalid_request_error", "message": EMPTY_MESSAGES}}),
            )
        } else if anthropic_shape {
            (
                "200 OK",
                json!({"id": "msg_1", "model": MODEL, "content": [{"type": "text", "text": "ok"}], "stop_reason": "end_turn", "usage": {"input_tokens": 3, "output_tokens": 1}}),
            )
        } else if code {
            (
                "200 OK",
                json!({"id":"code", "model":MODEL, "choices":[{"index":0,"message":{"role":"assistant","content":[{"type":"text","text":"```html index.html\n<!doctype html><html><body>25:00 Start Pause Reset</body></html>\n```"}]},"finish_reason":"stop"}],"usage":{"prompt_tokens":20,"completion_tokens":40}}),
            )
        } else {
            (
                "200 OK",
                json!({"id": "c_1", "model": MODEL, "choices": [{"index": 0, "message": {"role": "assistant", "content": "ok"}, "finish_reason": "stop"}], "usage": {"prompt_tokens": 3, "completion_tokens": 1}}),
            )
        }
    };
    let text = reply.to_string();
    let out = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
        text.len()
    );
    let _ = socket.write_all(out.as_bytes()).await;
    let _ = socket.shutdown().await;
}

async fn start_mock() -> (String, Bodies) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let bodies: Bodies = Arc::new(Mutex::new(Vec::new()));
    let shared = bodies.clone();
    tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            tokio::spawn(serve(socket, shared.clone()));
        }
    });
    (format!("http://{addr}"), bodies)
}

/// Run the Idea stage (the first executed stage) routed to `router`; return the walked run status.
async fn walk_idea(router: ProviderRouter) -> RunStatus {
    let dir = fresh_tempdir();
    let store = Arc::new(
        Store::open_at(dir.path().join("pipeline.db"))
            .await
            .expect("the store opens"),
    );
    let project = Project {
        id: ProjectId::new(),
        name: "cc-transport".to_string(),
        description: "تطبيق حجز مواعيد".to_string(),
        language: "ar".to_string(),
        created_at: Utc::now(),
        updated_at: Utc::now(),
        ..Default::default()
    };
    store.create_project(&project).await.expect("a project");
    let engine =
        PipelineEngine::<SettingsStore>::new_test(store.clone(), Arc::new(RwLock::new(router)));
    let run = engine
        .start_run(project.id, "تطبيق حجز مواعيد لعيادة")
        .await
        .expect("the run starts");
    let walked = engine
        .advance_to_next_gate(run.id)
        .await
        .expect("the walk answers");
    assert_ne!(
        walked.current_stage,
        Stage::Idea,
        "Idea stage ran to completion"
    );
    walked.status
}

fn route_all(router: &mut ProviderRouter, provider_id: &str) {
    for role in [
        Role::Intake,
        Role::Researcher,
        Role::PM,
        Role::Designer,
        Role::Architect,
        Role::Coder,
        Role::Reviewer,
        Role::Release,
        Role::Marketer,
        Role::Feedback,
    ] {
        router.set_role_routing(RoleRouting {
            role,
            targets: vec![RoutingTarget {
                provider_id: provider_id.to_string(),
                model_id: MODEL.to_string(),
                weight: 100,
            }],
            fallback_enabled: false,
            budget_cents_per_run: None,
        });
    }
}

#[tokio::test]
async fn structured_cc_code_payload_writes_file_and_release_delivers_checkout() {
    let (base, bodies) = start_mock().await;
    let provider = OpenAIProvider::with_api_key(
        "cc".into(),
        ProviderKind::CustomOpenAICompatible,
        Some(base),
        "test-key".into(),
    )
    .await
    .expect("provider");
    let mut router = ProviderRouter::new();
    router.register_provider(Box::new(provider));
    route_all(&mut router, "cc");
    let dir = fresh_tempdir();
    let repo = dir.path().join("project");
    std::fs::create_dir(&repo).expect("repo directory");
    for args in [
        vec!["init"],
        vec!["config", "user.email", "test@example.invalid"],
        vec!["config", "user.name", "Test"],
        vec!["commit", "--allow-empty", "-m", "initial"],
    ] {
        assert!(std::process::Command::new("git")
            .arg("-C")
            .arg(&repo)
            .args(args)
            .output()
            .expect("git")
            .status
            .success());
    }
    let store = Arc::new(
        Store::open_at(dir.path().join("pipeline.db"))
            .await
            .expect("store"),
    );
    let project = Project {
        id: ProjectId::new(),
        name: "timer".into(),
        language: "en".into(),
        repo_path: Some(repo.to_string_lossy().into_owned()),
        created_at: Utc::now(),
        updated_at: Utc::now(),
        ..Default::default()
    };
    store.create_project(&project).await.expect("project");
    let engine =
        PipelineEngine::<SettingsStore>::new_test(store.clone(), Arc::new(RwLock::new(router)));
    let mut run = engine
        .start_run(
            project.id,
            "POMODORO ORIGINAL IDEA: single-file 25 minute timer",
        )
        .await
        .expect("run");
    let checkout = warsha_pipeline::worktree::create_run_worktree(
        &repo,
        &dir.path().join("runs"),
        &run.id.0.to_string(),
        "HEAD",
    )
    .await
    .expect("checkout");
    run.worktree_path = Some(checkout.path.to_string_lossy().into_owned());
    store.update_run(&run).await.expect("save");
    // Only synthetic test gates are approved here, never an owner's project.
    for _ in 0..30 {
        run = store.get_run(run.id).await.expect("run");
        if run.current_stage == Stage::Release {
            break;
        }
        if run.current_stage.is_gate() {
            engine
                .approve_gate(run.id, run.current_stage, warsha_core::DeviceId::new())
                .await
                .expect("fixture gate");
        }
        engine.advance_stage(run.id).await.expect("advance");
    }
    assert_eq!(run.current_stage, Stage::Release);
    assert!(checkout.path.join("index.html").is_file());
    assert_eq!(
        std::fs::read(repo.join("index.html")).expect("delivered"),
        std::fs::read(checkout.path.join("index.html")).expect("run file")
    );
    std::fs::write(repo.join("index.html"), "user edits").expect("user change");
    let blocked = warsha_pipeline::worktree::deliver_run_worktree(&repo, &checkout.path)
        .await
        .expect_err("dirty checkout must block");
    assert!(blocked.to_string().contains("local changes"));
    assert_eq!(
        std::fs::read_to_string(repo.join("index.html")).expect("preserved"),
        "user edits"
    );
    let seen = bodies.lock().expect("lock");
    let code = seen
        .iter()
        .find(|body| body["max_tokens"] == 16000)
        .expect("coder request");
    assert_eq!(code["model"], MODEL);
    assert!(code["messages"][0]["content"]
        .as_str()
        .expect("payload")
        .contains("POMODORO ORIGINAL IDEA"));
}

fn assert_no_empty_message_requests(bodies: &Bodies) {
    let seen = bodies.lock().expect("lock");
    assert!(!seen.is_empty(), "the stage reached the endpoint");
    for body in seen.iter() {
        let non_system = body["messages"]
            .as_array()
            .map(|m| m.iter().filter(|x| x["role"] != "system").count())
            .unwrap_or(0);
        assert!(
            non_system >= 1,
            "a request carried no non-system message: {body}"
        );
    }
}

#[tokio::test]
async fn idea_stage_routed_to_anthropic_endpoint_completes() {
    let (base, bodies) = start_mock().await;
    let provider = AnthropicProvider::with_api_key("cc".into(), Some(base), "test-key".into())
        .await
        .expect("anthropic provider");
    let mut router = ProviderRouter::new();
    router.register_provider(Box::new(provider));
    route_all(&mut router, "cc");

    let status = walk_idea(router).await;
    assert_ne!(
        status,
        RunStatus::Failed,
        "the stage must not fail with a 400"
    );
    assert_no_empty_message_requests(&bodies);
}

#[tokio::test]
async fn idea_stage_routed_to_custom_openai_compatible_endpoint_completes() {
    let (base, bodies) = start_mock().await;
    let provider = OpenAIProvider::with_api_key(
        "cc".into(),
        ProviderKind::CustomOpenAICompatible,
        Some(base),
        "test-key".into(),
    )
    .await
    .expect("openai-compatible provider");
    let mut router = ProviderRouter::new();
    router.register_provider(Box::new(provider));
    route_all(&mut router, "cc");

    let status = walk_idea(router).await;
    assert_ne!(
        status,
        RunStatus::Failed,
        "the stage must not fail with a 400"
    );
    assert_no_empty_message_requests(&bodies);
}
