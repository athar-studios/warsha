use super::*;

/// Re-audit LOAD-1 finding 3: the listener lines are written once per daemon start.
///
/// The measured startup log carried each of them twice — once from `start_daemon`,
/// which is the code that knows the ports, and once from `run_daemon`, which only
/// repeats them. Asserted two ways on purpose: the runtime capture proves one start
/// writes one of each, and the source scan proves nothing has grown a second format
/// string for the same line, which is how the duplicate came back the first time.
#[test]
fn the_startup_listener_lines_are_written_once() {
    let capture = LogCapture::default();
    let subscriber = capture_subscriber(&capture);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a current-thread runtime");
    let temp = crate::test_util::fresh_tempdir();
    let data_dir = temp.path().to_path_buf();

    tracing::subscriber::with_default(subscriber, || {
        runtime.block_on(async move {
            let config = DaemonConfig {
                data_dir,
                auth_token: "one-line-token".to_string(),
                http_port: 0,
                ws_port: 0,
                ..Default::default()
            };
            let handle = start_daemon_with_secrets(config, Arc::new(InMemorySecretStore::new()))
                .await
                .expect("the daemon starts");
            assert!(handle.http_port() > 0 && handle.rpc_port() > 0);
            handle.shutdown().await;
        });
    });

    assert_eq!(
        capture.count_matching("HTTP server listening"),
        1,
        "the HTTP listener line was written more than once: {:?}",
        capture.lines()
    );
    assert_eq!(
        capture.count_matching("JSON-RPC server listening"),
        1,
        "the RPC listener line was written more than once: {:?}",
        capture.lines()
    );

    // The source-level guard: exactly one format string each, in the production part of
    // the crate. The duplicate this batch removed was a second call site in
    // `run_daemon`, and a second call site is exactly what this catches — the runtime
    // count above only sees the one start this test performed. P-H1 moved the listener
    // owner to `startup.rs`, so the guard scans both production parts (path seam only;
    // the one-owner assertion is unchanged). A10 moved this module to `tests/mod.rs`,
    // so the two paths are one directory up — the scan set and the assertion are the same.
    let production = [include_str!("../lib.rs"), include_str!("../startup.rs")]
        .into_iter()
        .map(|source| {
            source
                .split("#[cfg(test)]")
                .next()
                .expect("the crate has a test module to exclude")
        })
        .collect::<String>();
    for shape in ["HTTP server listening on", "JSON-RPC server listening on"] {
        let sites = production
            .lines()
            .filter(|line| line.contains(shape))
            .count();
        assert_eq!(
            sites, 1,
            "`{shape}` is written from {sites} places; a listener line has one owner"
        );
    }
}

/// Re-audit LOAD-1 finding 2 at the daemon: a flood of refusals is a count, and one
/// line — not a line per refusal.
///
/// Asserted on the meter the handler actually drives (refusals counted, lines handed
/// out, tallies kept) rather than on a log the test process intercepts. A subscriber
/// installed inside one test of a parallel suite only sees the events whose callsites
/// route to it, and the callsite here is shared with the other refusal tests in this
/// binary, so a capture assertion is flaky by construction; a counter is not. What the
/// line *says* — counts, a ceiling, a one-way digest, never an identity or a token —
/// is asserted next to the function that builds it, in `warsha-remote`.
#[test]
fn a_flood_of_refusals_is_counted_and_earns_one_line() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a current-thread runtime");
    let temp = crate::test_util::fresh_tempdir();

    runtime.block_on(async {
        let (state, _store) = test_state_with(temp.path(), |config| {
            config.rate_limits = RateLimitConfig {
                standard: QuotaConfig {
                    burst: 1,
                    sustained: 1,
                    window_secs: 60,
                },
                ..RateLimitConfig::default()
            };
        })
        .await;
        let rpc = WarshaRpc::new(state.clone());
        let owner = owner_ext();

        // The first call is served; every one after it is a refusal.
        rpc.list_projects(&owner).await.expect("the burst");
        for _ in 0..500 {
            let refused = rpc
                .list_projects(&owner)
                .await
                .map(|_| ())
                .expect_err("a caller past its ceiling was served");
            assert_eq!(rpc_error_code(&refused), auth::rpc_codes::RATE_LIMITED);
        }

        let meter = state.rates.refusals();
        assert_eq!(meter.refusals_total(), 500, "every refusal is counted");
        assert_eq!(
            meter.lines_written(),
            1,
            "500 refusals earned one line, not 500 of them"
        );
        assert_eq!(meter.tracked(), 1, "one caller earned one tally");
        assert_eq!(meter.untracked(), 0, "the meter overflowed its bound");

        // And nothing about the caller survives in the state that prints: the limiter
        // keys, the identity labels and the daemon's own credential are all absent, so
        // a `debug!` of the governor cannot leak what the refusal line already refuses
        // to print.
        let printed = format!("{:?}", state.rates);
        assert!(
            !printed.contains("test-token"),
            "the ceilings printed the owner credential: {printed}"
        );
        assert!(
            !printed.contains("identity:") && !printed.contains("peer:"),
            "the ceilings printed a limiter key: {printed}"
        );
    });
}

/// R-KEEL checkpoint row 9: the CSP headers are read off a real response.
///
/// The middleware's whole point was unverified by construction: deleting
/// `.layer(csp_middleware)` or any one of the three header inserts left the suite
/// green, because no test ever read a header off the wire. This drives [`http_app`] —
/// the app the listener actually serves — through its whole stack, on the one route
/// that needs no credential and on the static fallback, so both places a response can
/// come from are covered. Every assertion is an equality against the canonical value
/// ([`REMOTE_CSP`], `nosniff`, `DENY`), which is what makes a dropped layer or a
/// drifted string a failure rather than a pass.
///
/// The app is driven in process rather than over a socket on purpose: the other test
/// in this binary that starts a daemon (`the_startup_listener_lines_are_written_once`)
/// counts its startup lines through a thread-scoped subscriber, and a second daemon
/// starting in parallel makes that capture flaky — measured: a socket-level version of
/// this test left it red in 2 of 3 full runs, while 4 of 4 runs without this test were
/// green. Driving the router keeps the same assertion without adding a second caller
/// of the callsite that test counts.
#[tokio::test]
async fn the_http_listener_sends_the_canonical_csp_and_framing_headers() {
    use tower::ServiceExt as _;

    let temp = crate::test_util::fresh_tempdir();
    let bundle = temp.path().join("bundle");
    std::fs::create_dir_all(&bundle).expect("the bundle directory");
    std::fs::write(
        bundle.join("index.html"),
        "<div id=\"root\">csp probe</div>",
    )
    .expect("the bundle shell");
    let (state, _store) = test_state_with(temp.path(), |config| {
        config.remote_assets_dir = Some(bundle);
    })
    .await;

    // `/health` is the router's own route; `/index.html` is the static fallback.
    for path in ["/health", "/index.html"] {
        let mut request = axum::http::Request::builder()
            .uri(path)
            .body(axum::body::Body::empty())
            .expect("a request the listener would receive");
        // What `axum::serve(…into_make_service_with_connect_info())` supplies to the
        // auth layer: without it the ceiling has no peer to key on and the extractor
        // answers before the CSP layer runs.
        request
            .extensions_mut()
            .insert(ConnectInfo(std::net::SocketAddr::from((
                [127, 0, 0, 1],
                40_000,
            ))));
        let response = http_app(state.clone())
            .oneshot(request)
            .await
            .expect("the app answers");
        assert_eq!(
            response.status(),
            axum::http::StatusCode::OK,
            "{path} answered HTTP {}",
            response.status()
        );
        let header = |name: &str| {
            response
                .headers()
                .get(name)
                .and_then(|value| value.to_str().ok())
                .map(str::to_string)
        };
        assert_eq!(
            header("content-security-policy").as_deref(),
            Some(REMOTE_CSP),
            "{path} did not carry the canonical policy: the CSP middleware is not layered, \
             or its string is not the one `apps/remote/index.html` declares"
        );
        assert_eq!(
            header("x-content-type-options").as_deref(),
            Some("nosniff"),
            "{path} did not carry `X-Content-Type-Options: nosniff`"
        );
        assert_eq!(
            header("x-frame-options").as_deref(),
            Some("DENY"),
            "{path} did not carry `X-Frame-Options: DENY`"
        );
    }
}
