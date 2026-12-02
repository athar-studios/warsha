//! Plain wording for "the routed provider has no credentials" (D-RN-E2E-BACKEND-1).
//!
//! The 9Router-style daemons answer a call for a provider they hold no key for with
//! `No active credentials for provider: <id>`, which the router adapter surfaces as a
//! `Model not found: …` error. That text is accurate but reads as a missing model; the
//! owner's problem is a missing credential. This module is the one place that
//! recognises the text and writes the message, so the stage-failure event and the
//! daemon's `runs.start` preflight say the same thing.

/// The stable machine tag a typed error / event payload carries for this failure.
pub const PROVIDER_NO_CREDENTIALS_KIND: &str = "provider_no_credentials";

/// The phrase an upstream router uses when it holds no key for a provider.
const NEEDLE: &str = "no active credentials";

/// The plain message for a provider id. Free of any key, URL or header.
pub fn no_credentials_message(provider: &str) -> String {
    let provider = provider.trim();
    if provider.is_empty() {
        "A provider this role is routed to has no credentials. Add its API key in \
         Settings -> Models & providers, or route the role to a provider that has one."
            .to_string()
    } else {
        format!(
            "Provider `{provider}` has no credentials. Add its API key in \
             Settings -> Models & providers, or route the role to a provider that has one."
        )
    }
}

/// When `raw` is an upstream "no active credentials" error, the provider id it names
/// (empty when the text names none) — otherwise `None`.
pub fn detect_no_credentials(raw: &str) -> Option<String> {
    let lower = raw.to_ascii_lowercase();
    let at = lower.find(NEEDLE)?;
    let rest = &raw[at + NEEDLE.len()..];
    let rest_lower = &lower[at + NEEDLE.len()..];
    let Some(after) = rest_lower.find("for provider") else {
        return Some(String::new());
    };
    let tail = rest[after + "for provider".len()..]
        .trim_start_matches(|c: char| c == ':' || c.is_whitespace() || c == '`' || c == '"');
    let id: String = tail
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/'))
        .collect();
    Some(id)
}

/// Normalize provider failures at the daemon wire boundary, without changing pipeline storage.
pub(crate) fn normalize_failure_payload(payload: &mut serde_json::Value) {
    let named = payload
        .get("message")
        .and_then(serde_json::Value::as_str)
        .and_then(detect_no_credentials);
    if let Some(named) = named {
        let provider = if named.is_empty() {
            payload
                .get("provider")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .to_string()
        } else {
            named
        };
        payload["message"] = serde_json::json!(no_credentials_message(&provider));
        payload["kind"] = serde_json::json!(PROVIDER_NO_CREDENTIALS_KIND);
        payload["provider"] = serde_json::json!(provider);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_the_router_text_and_names_the_provider() {
        assert_eq!(
            detect_no_credentials("No active credentials for provider: router"),
            Some("router".to_string())
        );
        assert_eq!(
            detect_no_credentials(
                "Provider error: Model not found: No active credentials for provider: openrouter"
            ),
            Some("openrouter".to_string())
        );
    }

    #[test]
    fn detects_text_that_names_no_provider() {
        assert_eq!(
            detect_no_credentials("Model not found: No active credentials"),
            Some(String::new())
        );
    }

    #[test]
    fn ignores_unrelated_failures() {
        assert_eq!(detect_no_credentials("Model not found: gpt-9"), None);
        assert_eq!(detect_no_credentials("rate limited"), None);
    }

    #[test]
    fn the_message_is_plain_and_names_the_provider() {
        let message = no_credentials_message("router");
        assert!(message.contains("`router`"));
        assert!(message.contains("no credentials"));
        assert!(!message.contains("Model not found"));
        assert!(no_credentials_message("").starts_with("A provider"));
    }
}
