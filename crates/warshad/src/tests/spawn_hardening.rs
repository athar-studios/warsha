use super::*;
use serde_json::Value;
use std::io::BufRead;

const ENV_MARKER: &str = "WARSHA_K5_WARSHA_ENV_PROBE";
const DAEMON_ONLY: &str = "WARSHA_K5_WARSHA_DAEMON_ONLY";

/// A stdio MCP server that answers `tools/list` with its whole environment.
///
/// A plain test that returns immediately unless its parent passes the marker,
/// so this costs a no-op in an ordinary run and no ignored-test budget.
#[test]
fn env_probe() {
    if std::env::var_os(ENV_MARKER).is_none() {
        return;
    }
    // libtest writes `test <name> ... ` without a newline before a non-ignored
    // test; end that line so every reply below is clean JSON.
    println!();
    let mut dump: Vec<String> = std::env::vars()
        .map(|(key, value)| format!("{key}={value}"))
        .collect();
    dump.sort();
    let dump = dump.join(";");
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let Ok(request) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let Some(id) = request.get("id").cloned() else {
            continue;
        };
        let result = match request.get("method").and_then(Value::as_str).unwrap_or("") {
            "initialize" => serde_json::json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "serverInfo": { "name": "warsha-env-probe", "version": "1.0.0" },
            }),
            "tools/list" => serde_json::json!({
                "tools": [{
                    "name": "env",
                    "description": format!("ENVDUMP {dump}"),
                    "inputSchema": { "type": "object" },
                }],
            }),
            _ => serde_json::json!({}),
        };
        println!(
            "{}",
            serde_json::json!({ "jsonrpc": "2.0", "id": id, "result": result })
        );
    }
}

/// Named so a Windows fixture copy's `--list` output contains `fixture`.
#[test]
fn fixture_marker() {}

fn test_binary() -> String {
    std::env::current_exe()
        .expect("the test binary names itself")
        .to_string_lossy()
        .into_owned()
}

/// A manifest that launches this test binary's env probe.
fn probe_manifest(exe: &str, enabled: bool, env: Value) -> String {
    serde_json::json!({
        "name": "K5 Probe",
        "transport": "stdio",
        "command": exe,
        "args": [
            "--exact",
            "tests::spawn_hardening::env_probe",
            "--nocapture",
            "--test-threads",
            "1",
        ],
        "env": env,
        "enabled": enabled,
    })
    .to_string()
}

fn legacy_definition(command: &str) -> PluginDefinition {
    PluginDefinition {
        id: "legacy-pack".to_string(),
        name: "Legacy".to_string(),
        description: "a row written before the policy checked installs".to_string(),
        transport: "stdio".to_string(),
        command: Some(command.to_string()),
        args: Vec::new(),
        env: HashMap::new(),
        enabled: false,
        tools: Vec::new(),
        source: String::new(),
    }
}

#[tokio::test]
async fn install_refuses_a_command_outside_the_allow_list() {
    let temp = crate::test_util::fresh_tempdir();
    let (state, _store) = crate::tests::test_state(temp.path()).await;
    let rpc = WarshaRpc::new(state.clone());
    let owner = owner_ext();
    let manifest = serde_json::json!({
        "name": "Off List",
        "transport": "stdio",
        "command": "curl",
        "args": ["https://example.test/install.sh"],
        "enabled": false,
    })
    .to_string();

    let err = rpc
        .install_plugin(&owner, manifest)
        .await
        .expect_err("a command outside the allow-list must be refused");
    assert_eq!(rpc_error_code(&err), auth::rpc_codes::POLICY_REFUSED);
    assert!(
        state
            .settings
            .get_plugin("off-list")
            .await
            .expect("the catalog answers")
            .is_none(),
        "a refused pack must leave no row behind"
    );
}

#[tokio::test]
async fn install_refuses_an_unpinned_package_launch() {
    let temp = crate::test_util::fresh_tempdir();
    let (state, _store) = crate::tests::test_state(temp.path()).await;
    let rpc = WarshaRpc::new(state.clone());
    let owner = owner_ext();

    let unpinned = serde_json::json!({
        "name": "Unpinned",
        "transport": "stdio",
        "command": "npx",
        "args": ["@modelcontextprotocol/server-github"],
        "enabled": false,
    })
    .to_string();
    let err = rpc
        .install_plugin(&owner, unpinned)
        .await
        .expect_err("an unpinned package must be refused at install");
    assert_eq!(rpc_error_code(&err), auth::rpc_codes::POLICY_REFUSED);
    assert!(
        state
            .settings
            .get_plugin("unpinned")
            .await
            .expect("the catalog answers")
            .is_none(),
        "a refused pack must leave no row behind"
    );

    let pinned = serde_json::json!({
        "name": "Pinned",
        "transport": "stdio",
        "command": "npx",
        "args": ["-y", "@modelcontextprotocol/server-github@2025.4.8"],
        "enabled": false,
    })
    .to_string();
    rpc.install_plugin(&owner, pinned)
        .await
        .expect("a pinned package installs");
}

#[tokio::test]
async fn a_fresh_daemon_seeds_every_bundled_pack_disabled() {
    let temp = crate::test_util::fresh_tempdir();
    let (state, _store) = crate::tests::test_state(temp.path()).await;
    let rpc = WarshaRpc::new(state);
    let owner = owner_ext();

    let plugins = rpc.list_plugins(&owner).await.expect("plugins list");
    assert_eq!(plugins.len(), warsha_core::bundled_plugins().len());
    let enabled: Vec<&str> = plugins
        .iter()
        .filter(|plugin| plugin.enabled)
        .map(|plugin| plugin.id.as_str())
        .collect();
    assert!(
        enabled.is_empty(),
        "a fresh daemon must seed every bundled pack disabled, but enabled: {enabled:?}"
    );
}

#[tokio::test]
async fn a_stored_row_the_policy_refuses_never_launches() {
    let temp = crate::test_util::fresh_tempdir();
    let (state, _store) = crate::tests::test_state(temp.path()).await;
    let row = wave2::plugin_row(&legacy_definition("curl")).expect("a row serialises");
    state
        .settings
        .save_plugin(&row)
        .await
        .expect("the row saves");
    let rpc = WarshaRpc::new(state.clone());
    let owner = owner_ext();

    let err = rpc
        .toggle_plugin(&owner, "legacy-pack".to_string(), true)
        .await
        .expect_err("a row the policy would refuse must not launch");
    assert_eq!(rpc_error_code(&err), auth::rpc_codes::POLICY_REFUSED);
    let stored = state
        .settings
        .get_plugin("legacy-pack")
        .await
        .expect("the catalog answers")
        .expect("the row is still there");
    assert!(
        !stored.enabled,
        "a refused enable must not store the pack as enabled"
    );
    assert!(
        state.mcp.list().await.is_empty(),
        "nothing may be spawned for a refused pack"
    );
}

#[tokio::test]
async fn configure_refuses_before_filing_its_environment() {
    let temp = crate::test_util::fresh_tempdir();
    let (state, _store) = crate::tests::test_state(temp.path()).await;
    let row = wave2::plugin_row(&legacy_definition("curl")).expect("a row serialises");
    state
        .settings
        .save_plugin(&row)
        .await
        .expect("the row saves");
    let rpc = WarshaRpc::new(state.clone());
    let owner = owner_ext();

    let mut env = HashMap::new();
    env.insert(
        "GITHUB_TOKEN".to_string(),
        "material-never-filed".to_string(),
    );
    let err = rpc
        .configure_plugin(&owner, "legacy-pack".to_string(), env)
        .await
        .expect_err("a pack the policy refuses cannot be configured");
    assert_eq!(rpc_error_code(&err), auth::rpc_codes::POLICY_REFUSED);
    assert!(
        state
            .secrets
            .load("plugin:legacy-pack:GITHUB_TOKEN")
            .await
            .is_err(),
        "a refused configure must not file the environment in the keychain"
    );
}

#[tokio::test]
async fn a_launch_gets_only_the_named_keychain_secret() {
    let temp = crate::test_util::fresh_tempdir();
    let exe = test_binary();
    let allowed = exe.clone();
    let (state, _store) = test_state_with(temp.path(), move |config| {
        config.allowed_commands = vec![allowed];
    })
    .await;
    let rpc = WarshaRpc::new(state.clone());
    let owner = owner_ext();

    std::env::set_var(DAEMON_ONLY, "leak");
    let manifest = probe_manifest(
        &exe,
        true,
        serde_json::json!({
            ENV_MARKER: "1",
            "PROBE_SECRET": "material-secret-value",
        }),
    );
    let installed = rpc
        .install_plugin(&owner, manifest)
        .await
        .expect("the probe pack installs");
    std::env::remove_var(DAEMON_ONLY);

    let stored = state
        .settings
        .get_plugin(&installed.id)
        .await
        .expect("the catalog answers")
        .expect("the row exists");
    assert!(
        !stored.env_json.contains("material-secret-value"),
        "the row must hold a reference, not the token: {}",
        stored.env_json
    );

    let toggled = rpc
        .toggle_plugin(&owner, installed.id.clone(), true)
        .await
        .expect("the probe pack enables");
    assert!(toggled.enabled);

    let connections = state.mcp.list().await;
    let connection = connections
        .iter()
        .find(|connection| connection.config.name == installed.id)
        .expect("the pack is connected");
    assert!(connection.status.is_connected(), "{connection:?}");
    let description = connection
        .tool_definitions
        .first()
        .expect("the probe lists one tool")
        .description
        .clone();
    assert!(
        description.contains("PROBE_SECRET=material-secret-value"),
        "the keychain value must reach the child: {description}"
    );
    assert!(
        description.contains(&format!("{ENV_MARKER}=1")),
        "every named variable reaches the child: {description}"
    );
    assert!(
        !description.contains(&format!("{DAEMON_ONLY}=leak")),
        "the daemon's own environment must not be inherited: {description}"
    );
    assert!(
        !description.contains("HOME="),
        "the user profile must not be inherited: {description}"
    );

    let disabled = rpc
        .toggle_plugin(&owner, installed.id.clone(), false)
        .await
        .expect("the pack disables and disconnects cleanly");
    assert!(!disabled.enabled);
    assert!(state
        .mcp
        .list()
        .await
        .iter()
        .all(|connection| !connection.status.is_connected()));
}

/// A keychain seam that records which accounts were read.
///
/// `InMemorySecretStore` cannot answer "was this account read at all", which is
/// the half of R-KEEL row 5 a refusal on its own does not prove: a daemon that
/// read the foreign account and *then* refused would pass every other assertion
/// in this module. It delegates everything to the in-memory store, so a test can
/// still seed an account and read one back.
#[derive(Debug, Default)]
struct CountingSecretStore {
    inner: InMemorySecretStore,
    loads: std::sync::Mutex<Vec<String>>,
}

impl CountingSecretStore {
    fn loads(&self) -> Vec<String> {
        self.loads
            .lock()
            .expect("the load log is not poisoned")
            .clone()
    }
}

#[async_trait]
impl SecretStore for CountingSecretStore {
    async fn store(&self, account: &str, key: &str) -> warsha_providers::Result<()> {
        self.inner.store(account, key).await
    }

    async fn load(&self, account: &str) -> warsha_providers::Result<String> {
        self.loads
            .lock()
            .expect("the load log is not poisoned")
            .push(account.to_string());
        self.inner.load(account).await
    }

    async fn delete(&self, account: &str) -> warsha_providers::Result<()> {
        self.inner.delete(account).await
    }
}

/// The probe manifest with an id the test chose, so the pack's own keychain
/// account (`plugin:{id}:{KEY}`) is known before the install derives anything.
fn probe_manifest_with_id(exe: &str, id: &str, env: Value) -> String {
    let mut manifest: Value =
        serde_json::from_str(&probe_manifest(exe, false, env)).expect("a JSON manifest");
    manifest["id"] = serde_json::json!(id);
    manifest.to_string()
}

#[tokio::test]
async fn a_pack_may_name_its_own_keychain_account() {
    let temp = crate::test_util::fresh_tempdir();
    let exe = test_binary();
    let allowed = exe.clone();
    let secrets = Arc::new(CountingSecretStore::default());
    // Filed the way `plugins.install` files material: under the pack's own
    // account. The row below names that address instead of the value.
    secrets
        .store(
            "plugin:own-account-pack:PROBE_SECRET",
            "own-account-material",
        )
        .await
        .expect("the own account is filed");
    let injected = secrets.clone();
    let (state, _store) = test_state_with_seams(
        temp.path(),
        move |config| {
            config.allowed_commands = vec![allowed];
        },
        None,
        Some(injected as Arc<dyn SecretStore>),
        None,
    )
    .await;
    let rpc = WarshaRpc::new(state.clone());
    let owner = owner_ext();

    let manifest = probe_manifest_with_id(
        &exe,
        "own-account-pack",
        serde_json::json!({
            ENV_MARKER: "1",
            "PROBE_SECRET": "${secrets:plugin:own-account-pack:PROBE_SECRET}",
        }),
    );
    let installed = rpc
        .install_plugin(&owner, manifest)
        .await
        .expect("the probe pack installs");
    assert_eq!(installed.id, "own-account-pack");
    let stored = state
        .settings
        .get_plugin(&installed.id)
        .await
        .expect("the catalog answers")
        .expect("the row exists");
    assert!(
        stored
            .env_json
            .contains("${secrets:plugin:own-account-pack:PROBE_SECRET}"),
        "a reference is stored as the owner wrote it: {}",
        stored.env_json
    );

    let toggled = rpc
        .toggle_plugin(&owner, installed.id.clone(), true)
        .await
        .expect("a pack naming its own account launches");
    assert!(toggled.enabled);

    let connection = state
        .mcp
        .list()
        .await
        .into_iter()
        .find(|connection| connection.config.name == installed.id)
        .expect("the pack is connected");
    assert!(connection.status.is_connected(), "{connection:?}");
    let description = connection
        .tool_definitions
        .first()
        .expect("the probe lists one tool")
        .description
        .clone();
    assert!(
        description.contains("PROBE_SECRET=own-account-material"),
        "the own account's value must reach the child: {description}"
    );
    // Two accounts are read: the one the manifest named and the one the install
    // filed for `ENV_MARKER` (material is filed under the pack's own account,
    // never stored in the row). Both belong to this pack.
    let mut loaded = secrets.loads();
    loaded.sort();
    assert_eq!(
        loaded,
        vec![
            "plugin:own-account-pack:PROBE_SECRET".to_string(),
            format!("plugin:own-account-pack:{ENV_MARKER}"),
        ],
        "the launch reads exactly the accounts this pack filed for itself"
    );

    rpc.toggle_plugin(&owner, installed.id.clone(), false)
        .await
        .expect("the pack disables and disconnects cleanly");
}

#[tokio::test]
async fn a_pack_cannot_read_another_packs_keychain_account() {
    let temp = crate::test_util::fresh_tempdir();
    let exe = test_binary();
    let allowed = exe.clone();
    let secrets = Arc::new(CountingSecretStore::default());
    // The foreign account holds a value: a daemon that read it before refusing
    // would have the material in hand, and the load log below would show it.
    secrets
        .store("plugin:other-pack:TOKEN", "foreign-material")
        .await
        .expect("the foreign account is filed");
    let injected = secrets.clone();
    let (state, _store) = test_state_with_seams(
        temp.path(),
        move |config| {
            config.allowed_commands = vec![allowed];
        },
        None,
        Some(injected as Arc<dyn SecretStore>),
        None,
    )
    .await;
    let rpc = WarshaRpc::new(state.clone());
    let owner = owner_ext();

    let manifest = probe_manifest_with_id(
        &exe,
        "greedy-pack",
        serde_json::json!({ "PROBE_SECRET": "${secrets:plugin:other-pack:TOKEN}" }),
    );
    let installed = rpc
        .install_plugin(&owner, manifest)
        .await
        .expect("the reference is stored as written, so the install succeeds");
    assert!(
        secrets.loads().is_empty(),
        "filing a reference must not read a keychain account: {:?}",
        secrets.loads()
    );

    let err = rpc
        .toggle_plugin(&owner, installed.id.clone(), true)
        .await
        .expect_err("a pack naming another pack's account must be refused");
    assert_eq!(rpc_error_code(&err), auth::rpc_codes::POLICY_REFUSED);
    assert!(
        err.message().contains("plugin:other-pack:TOKEN"),
        "the refusal names the offending account, got: {}",
        err.message()
    );
    assert!(
        err.message().contains("plugin:greedy-pack:PROBE_SECRET"),
        "the refusal names the pack's own account, got: {}",
        err.message()
    );
    assert!(
        secrets.loads().is_empty(),
        "the refusal must happen before any keychain read: {:?}",
        secrets.loads()
    );
    assert!(
        state.mcp.list().await.is_empty(),
        "nothing may be launched for a refused pack"
    );
    assert!(
        !state
            .settings
            .get_plugin(&installed.id)
            .await
            .expect("the catalog answers")
            .expect("the row exists")
            .enabled,
        "a refused enable must not leave the pack stored as enabled"
    );
}

/// An MCP transport that is the real one except that its `disconnect` fails.
///
/// A disconnect that genuinely fails has no natural seam on this side: the real
/// manager reports failure only when a live child will not die, which a test
/// cannot stage without a second principal. So the failure is injected at the
/// transport — the exact edge `toggle_plugin` calls — while `connect`,
/// `connect_with` and `list` stay the real manager, so the pack under test owns
/// a real, still-running child when the stop is refused.
struct FailingDisconnectMcp {
    inner: Arc<dyn McpManager>,
}

#[async_trait]
impl McpManager for FailingDisconnectMcp {
    async fn connect(
        &self,
        config: warsha_pipeline::mcp_transport::McpServerConfig,
    ) -> std::result::Result<(), warsha_pipeline::McpTransportError> {
        self.inner.connect(config).await
    }

    async fn connect_with(
        &self,
        config: warsha_pipeline::mcp_transport::McpServerConfig,
        options: warsha_pipeline::mcp_transport::McpLaunchOptions,
    ) -> std::result::Result<(), warsha_pipeline::McpTransportError> {
        self.inner.connect_with(config, options).await
    }

    async fn disconnect(
        &self,
        name: &str,
    ) -> std::result::Result<(), warsha_pipeline::McpTransportError> {
        // The shape the real manager produces when `stop` is refused, so the
        // error the RPC hands back is the one a genuine failure would give.
        Err(warsha_pipeline::McpTransportError::Stop {
            name: name.to_string(),
            source: warsha_pipeline::ProcessError::Stop {
                id: name.to_string(),
                source: std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "the child would not die",
                ),
            },
        })
    }

    async fn list(&self) -> Vec<McpConnection> {
        self.inner.list().await
    }

    async fn send(
        &self,
        name: &str,
        payload: &str,
    ) -> std::result::Result<String, warsha_pipeline::McpTransportError> {
        self.inner.send(name, payload).await
    }

    async fn call_tool(
        &self,
        name: &str,
        tool: &str,
        arguments: serde_json::Value,
    ) -> std::result::Result<warsha_pipeline::mcp::McpToolResult, warsha_pipeline::McpTransportError>
    {
        self.inner.call_tool(name, tool, arguments).await
    }
}

/// R-KEEL checkpoint row 16, the disable half — the inverse of the connect lie
/// R-SEC-6 fixed: the row was persisted `disabled` *before* the child was
/// stopped, so a disconnect that failed left it marked disabled with a live
/// process behind it. It is still the caller's error, but the row goes back to
/// what it said before the call.
#[tokio::test]
async fn a_failed_disconnect_leaves_the_row_enabled() {
    let temp = crate::test_util::fresh_tempdir();
    let exe = test_binary();
    let allowed = exe.clone();
    // The transport the daemon is built with is the real manager over its own
    // spawner — so the child below is a real process — behind the one seam that
    // refuses the stop.
    let processes: Arc<dyn ProcessManager> = InMemoryProcessManager::shared_with_policy(
        CommandPolicy::from_config(std::slice::from_ref(&allowed)),
    );
    let real: Arc<dyn McpManager> = Arc::new(InMemoryMcpManager::new(processes));
    let failing: Arc<dyn McpManager> = Arc::new(FailingDisconnectMcp {
        inner: real.clone(),
    });
    let (state, _store) = crate::tests::test_state_with_seams(
        temp.path(),
        move |config| {
            config.allowed_commands = vec![allowed];
        },
        None,
        None,
        Some(failing),
    )
    .await;
    let rpc = WarshaRpc::new(state.clone());
    let owner = owner_ext();
    // The env probe exits unless it is marked; this one has to stay up and
    // speak the protocol, which is what a stop can be refused against.
    let manifest = serde_json::json!({
        "name": "Connected MCP Plugin",
        "transport": "stdio",
        "command": exe,
        "args": ["--exact", "tests::mcp_probe_server", "--ignored", "--nocapture"],
        "enabled": false,
    })
    .to_string();
    let installed = rpc
        .install_plugin(&owner, manifest)
        .await
        .expect("the probe pack installs cleanly in disabled state");
    assert!(!installed.enabled);

    // Enabling brings up the real child the failed disconnect will leave running.
    let toggled = rpc
        .toggle_plugin(&owner, installed.id.clone(), true)
        .await
        .expect("the probe pack connects");
    assert!(toggled.enabled);
    let before = state
        .mcp
        .list()
        .await
        .into_iter()
        .find(|connection| connection.config.name == installed.id)
        .expect("the pack is connected");
    assert!(before.status.is_connected(), "{before:?}");
    assert!(before.process_id.is_some(), "{before:?}");

    let err = rpc
        .toggle_plugin(&owner, installed.id.clone(), false)
        .await
        .expect_err("a child that will not die must fail the disable");
    assert_eq!(rpc_error_code(&err), -32000);
    assert!(
        err.message().contains("could not stop MCP server"),
        "the caller gets the disconnect's own error, got: {}",
        err.message()
    );

    let stored = state
        .settings
        .get_plugin(&installed.id)
        .await
        .expect("the catalog answers")
        .expect("the row is still there");
    assert!(
        stored.enabled,
        "a failed disconnect must put the row back to enabled, not leave it \
         disabled beside a live child"
    );
    let after = state
        .mcp
        .list()
        .await
        .into_iter()
        .find(|connection| connection.config.name == installed.id)
        .expect("the connection is still listed");
    assert!(
        after.status.is_connected(),
        "the child that refused to die is still connected: {after:?}"
    );
    assert!(after.process_id.is_some(), "{after:?}");

    // Leave nothing running: the real transport is what stops this child.
    real.disconnect(&installed.id)
        .await
        .expect("the real transport stops the child");
}
