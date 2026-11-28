use super::*;

#[test]
fn a_providers_endpoint_falls_back_to_its_kinds_default() {
    let stored = StoredProvider {
        name: "mine".to_string(),
        kind: "qwen".to_string(),
        api_base: Some("http://127.0.0.1:8000/v1".to_string()),
        enabled: true,
        created_at: 1_700_000_000,
        last_test_ok: None,
        last_test_at: None,
        last_test_error: None,
    };
    // What the owner named wins.
    assert_eq!(
        provider_endpoint(&stored).as_deref(),
        Some("http://127.0.0.1:8000/v1")
    );

    // The kind's published default when the owner named none, which is what
    // makes "paste one API key" the whole first-run input.
    let defaulted = StoredProvider {
        api_base: None,
        ..stored.clone()
    };
    assert_eq!(
        provider_endpoint(&defaulted).as_deref(),
        Some(
            OneClickProvider::Qwen
                .default_base_url()
                .expect("qwen has a default")
        )
    );

    // Standard vendor kinds default to their canonical endpoints when none is named.
    let openai = StoredProvider {
        name: "openai".to_string(),
        kind: "openai".to_string(),
        api_base: None,
        enabled: true,
        created_at: 1_700_000_000,
        last_test_ok: None,
        last_test_at: None,
        last_test_error: None,
    };
    assert_eq!(
        provider_endpoint(&openai).as_deref(),
        Some("https://api.openai.com/v1")
    );

    let anthropic = StoredProvider {
        name: "anthropic".to_string(),
        kind: "anthropic".to_string(),
        api_base: None,
        enabled: true,
        created_at: 1_700_000_000,
        last_test_ok: None,
        last_test_at: None,
        last_test_error: None,
    };
    assert_eq!(
        provider_endpoint(&anthropic).as_deref(),
        Some("https://api.anthropic.com")
    );

    let ollama = StoredProvider {
        name: "ollama".to_string(),
        kind: "ollama".to_string(),
        api_base: None,
        enabled: true,
        created_at: 1_700_000_000,
        last_test_ok: None,
        last_test_at: None,
        last_test_error: None,
    };
    assert_eq!(
        provider_endpoint(&ollama).as_deref(),
        Some("http://127.0.0.1:11434")
    );

    // A custom endpoint is the owner's to name: no default URL, no default
    // model, and the setup check is what says so.
    let custom = StoredProvider {
        kind: "custom".to_string(),
        api_base: None,
        ..stored
    };
    assert_eq!(provider_endpoint(&custom), None);
    assert_eq!(provider_model(&custom), "");
}

#[test]
fn a_providers_model_comes_from_its_kind_and_blank_input_is_no_input() {
    let kimi = StoredProvider {
        name: "kimi".to_string(),
        kind: "kimi".to_string(),
        api_base: None,
        enabled: true,
        created_at: 1_700_000_000,
        last_test_ok: None,
        last_test_at: None,
        last_test_error: None,
    };
    assert_eq!(
        provider_model(&kimi),
        OneClickProvider::Kimi
            .default_model()
            .expect("kimi has a default")
    );
    assert!(!provider_model(&kimi).is_empty());

    // A blank string is no string, and a padded one is trimmed.
    assert_eq!(non_empty(None), None);
    assert_eq!(non_empty(Some("   ".to_string())), None);
    assert_eq!(
        non_empty(Some(" http://127.0.0.1:9/v1 ".to_string())).as_deref(),
        Some("http://127.0.0.1:9/v1")
    );
}

#[tokio::test]
async fn providers_check_models_rpc() {
    let temp = crate::test_util::fresh_tempdir();
    let (state, _store) = test_state(temp.path()).await;
    let rpc = WarshaRpc::new(state.clone());

    {
        let mut router = state.providers.write().await;
        router.register_provider(Box::new(
            warsha_providers::MockProvider::new("ollama_test").with_models(vec![
                warsha_providers::ModelInfo {
                    id: "qwen2.5-coder:7b".to_string(),
                    name: "Qwen 2.5 Coder 7B".to_string(),
                    provider: "ollama_test".to_string(),
                    context_window: 32_000,
                    max_output: 8_192,
                    pricing: warsha_core::ModelPricing {
                        input_per_million_cents: 0,
                        output_per_million_cents: 0,
                    },
                },
            ]),
        ));
    }

    let diff = rpc
        .check_provider_models(&owner_ext(), "ollama_test".to_string(), None, None, None)
        .await
        .expect("check_provider_models succeeds");
    assert_eq!(diff.provider, "ollama_test");
    assert_eq!(diff.new_models.len(), 1);
    assert_eq!(diff.new_models[0].id, "qwen2.5-coder:7b");

    assert!(rpc
        .check_provider_models(&owner_ext(), "non_existent".to_string(), None, None, None,)
        .await
        .is_err());
}

#[tokio::test]
async fn providers_check_models_diffs_against_local_catalog() {
    let temp = crate::test_util::fresh_tempdir();
    let (state, _store) = test_state(temp.path()).await;
    let rpc = WarshaRpc::new(state.clone());

    state
        .settings
        .save_custom_model(&warsha_store::StoredCustomModel {
            provider: "ollama_test".to_string(),
            model_id: "qwen2.5-coder:7b".to_string(),
            display_name: Some("Local Qwen".to_string()),
            context_window: Some(32_000),
            enabled: true,
        })
        .await
        .expect("save custom model succeeds");

    {
        let mut router = state.providers.write().await;
        router.register_provider(Box::new(
            warsha_providers::MockProvider::new("ollama_test").with_models(vec![
                warsha_providers::ModelInfo {
                    id: "qwen2.5-coder:7b".to_string(),
                    name: "Qwen 2.5 Coder 7B".to_string(),
                    provider: "ollama_test".to_string(),
                    context_window: 32_000,
                    max_output: 8_192,
                    pricing: warsha_core::ModelPricing {
                        input_per_million_cents: 0,
                        output_per_million_cents: 0,
                    },
                },
                warsha_providers::ModelInfo {
                    id: "llama3.2:3b".to_string(),
                    name: "Llama 3.2 3B".to_string(),
                    provider: "ollama_test".to_string(),
                    context_window: 8_192,
                    max_output: 2_048,
                    pricing: warsha_core::ModelPricing {
                        input_per_million_cents: 0,
                        output_per_million_cents: 0,
                    },
                },
            ]),
        ));
    }

    let diff = rpc
        .check_provider_models(&owner_ext(), "ollama_test".to_string(), None, None, None)
        .await
        .expect("check_provider_models succeeds");
    assert_eq!(diff.provider, "ollama_test");
    assert_eq!(diff.retained_count, 1);
    assert_eq!(diff.new_models.len(), 1);
    assert_eq!(diff.new_models[0].id, "llama3.2:3b");
    assert_eq!(diff.updated_catalog.len(), 2);
}

#[tokio::test]
async fn providers_check_models_surfaces_error_without_leaking_key() {
    let temp = crate::test_util::fresh_tempdir();
    let (state, _store) = test_state(temp.path()).await;
    let rpc = WarshaRpc::new(state.clone());

    let secret = "sk-live-super-secret-key-12345";
    state
        .secrets
        .store("failing_provider", secret)
        .await
        .expect("store secret succeeds");

    {
        let mut router = state.providers.write().await;
        router.register_provider(Box::new(
            warsha_providers::MockProvider::new("failing_provider").with_failure(
                warsha_providers::ProviderError::Auth(format!("rejected key {secret}")),
            ),
        ));
    }

    let err = rpc
        .check_provider_models(
            &owner_ext(),
            "failing_provider".to_string(),
            None,
            None,
            None,
        )
        .await
        .expect_err("failing provider must surface an error");

    let err_msg = err.to_string();
    assert!(
        !err_msg.contains(secret),
        "error must not leak secret: {err_msg}"
    );
    assert!(err_msg.contains("rejected key") || err_msg.contains("[REDACTED]"));
}

#[tokio::test]
async fn check_models_uses_kind_default_without_url() {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback port");
    let port = listener.local_addr().expect("the bound address").port();
    let mock_url = format!("http://127.0.0.1:{port}/v1");

    // Spawn mock HTTP server returning an OpenAI-compatible models list
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let mut reader = BufReader::new(stream.try_clone().expect("a cloned stream"));
            let mut line = String::new();
            while reader.read_line(&mut line).is_ok() && line != "\r\n" {
                line.clear();
            }
            let body = r#"{"data":[{"id":"gpt-4o","object":"model"}]}"#;
            let response = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
        }
    });

    std::env::set_var("WARSHA_TEST_DEFAULT_BASE_URL", &mock_url);
    struct EnvGuard;
    impl Drop for EnvGuard {
        fn drop(&mut self) {
            std::env::remove_var("WARSHA_TEST_DEFAULT_BASE_URL");
        }
    }
    let _guard = EnvGuard;

    let temp = crate::test_util::fresh_tempdir();
    let (state, _store) = test_state(temp.path()).await;
    let rpc = WarshaRpc::new(state.clone());

    // Call check_provider_models with kind "openai", key, and NO api_base (None)
    let diff = rpc
        .check_provider_models(
            &owner_ext(),
            "new_openai_provider".to_string(),
            None,
            Some("sk-test-key".to_string()),
            Some("openai".to_string()),
        )
        .await
        .expect("check_provider_models with preset kind should succeed via mock server, not fail with not-found");

    assert_eq!(diff.provider, "new_openai_provider");
    assert_eq!(diff.new_models.len(), 1);
    assert_eq!(diff.new_models[0].id, "gpt-4o");
}
