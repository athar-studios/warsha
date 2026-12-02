//! Credential preflight (D-RN-E2E-BACKEND-1, fix 3).
//!
//! The shipped default route sends Idea to a provider (`router`) whose daemon holds no
//! upstream credentials; the run used to start and die at Idea with a `model_not_found`
//! that read as a missing model. This module answers, before a run starts, which routed
//! provider has no credentials — as the `roles.preflight` RPC — and gives `runs.start` a
//! guard that refuses with the typed `provider_no_credentials` error instead of creating
//! a run that cannot get past Idea.
//!
//! The rule is deliberately narrow: a provider blocks only when it *needs* a key (not a
//! local Ollama/LM Studio server, not a loopback base URL), the keychain answers cleanly
//! that it holds none, and the last `providers.test` did not succeed. Anything unknown
//! (a keychain timeout, a provider row the routing names but the store lacks) does not
//! block: the preflight must never refuse a run on a guess.

use crate::provider_credentials::{no_credentials_message, PROVIDER_NO_CREDENTIALS_KIND};
use serde::{Deserialize, Serialize};

use super::*;

/// The per-provider answer of `roles.preflight`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderPreflight {
    pub provider_id: String,
    /// `ok` | `no_credentials` | `unknown` | `not_configured`.
    pub status: String,
    /// Whether this provider needs a key at all (false for local servers / loopback bases).
    pub key_required: bool,
    /// `Some(true)` / `Some(false)` from the keychain, `None` when it could not say.
    pub has_stored_key: Option<bool>,
    pub last_test_ok: Option<bool>,
    pub last_test_error: Option<String>,
    /// Plain-language reason when `status == "no_credentials"`.
    pub message: Option<String>,
}

/// One routed role in the `roles.preflight` answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RolePreflight {
    pub role: String,
    /// False when every target of the role is known to have no credentials.
    pub ok: bool,
    /// The first provider that has no credentials, when `ok` is false.
    pub blocking_provider: Option<String>,
    pub message: Option<String>,
    pub provider_ids: Vec<String>,
}

/// The `roles.preflight` answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreflightReport {
    /// False when any checked role is blocked.
    /// No network probe is performed; gateway upstream credentials remain unknown.
    pub upstream_credentials_verified: bool,
    pub ok: bool,
    pub roles: Vec<RolePreflight>,
    pub providers: Vec<ProviderPreflight>,
}

fn is_keyless_provider_id(id: &str) -> bool {
    id == MOCK_PROVIDER_ID || id == "mock-503" || id == "fake"
}

/// Whether `endpoint` points at this machine, where a key is not expected.
fn is_loopback_endpoint(endpoint: &str) -> bool {
    let without_scheme = endpoint.split("://").nth(1).unwrap_or(endpoint);
    let authority = without_scheme.split(['/', '?', '#']).next().unwrap_or("");
    let authority = authority.rsplit('@').next().unwrap_or(authority);
    let host = if let Some(rest) = authority.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else {
        authority.split(':').next().unwrap_or("")
    };
    host.eq_ignore_ascii_case("localhost")
        || host == "::1"
        || host == "0.0.0.0"
        || host.starts_with("127.")
}

impl WarshaRpc {
    /// What is known about one routed provider's credentials. Reads the store and the
    /// keychain only; it never calls the provider.
    pub(crate) async fn provider_preflight(&self, provider_id: &str) -> ProviderPreflight {
        let unconstrained = |status: &str| ProviderPreflight {
            provider_id: provider_id.to_string(),
            status: status.to_string(),
            key_required: false,
            has_stored_key: None,
            last_test_ok: None,
            last_test_error: None,
            message: None,
        };
        if is_keyless_provider_id(provider_id) {
            return unconstrained("ok");
        }
        let stored = match self.state.settings.load_provider(provider_id).await {
            Ok(Some(stored)) => stored,
            Ok(None) => return unconstrained("not_configured"),
            Err(_) => return unconstrained("unknown"),
        };
        let local = adapter_kind(&stored.kind) == crate::providers::AdapterKind::Ollama
            || provider_endpoint(&stored)
                .as_deref()
                .is_some_and(is_loopback_endpoint);
        let key_required = !local && self.state.provider_factory.requires_credentials();
        let has_stored_key =
            crate::helpers::provider_has_stored_key(&self.state.secrets, provider_id).await;
        let last_test_error = stored
            .last_test_error
            .as_deref()
            .map(warsha_core::mask_secrets);
        // A gateway may have a local key yet lack the upstream credential. Only an
        // explicit saved no-credentials failure can establish that without a network call.
        let upstream_failure = stored.last_test_ok == Some(false)
            && stored
                .last_test_error
                .as_deref()
                .and_then(crate::provider_credentials::detect_no_credentials)
                .is_some();
        let blocked = upstream_failure
            || (key_required && has_stored_key == Some(false) && stored.last_test_ok != Some(true));
        ProviderPreflight {
            provider_id: provider_id.to_string(),
            status: if blocked {
                "no_credentials"
            } else if key_required && has_stored_key.is_none() && stored.last_test_ok != Some(true)
            {
                "unknown"
            } else {
                "ok"
            }
            .to_string(),
            key_required,
            has_stored_key,
            last_test_ok: stored.last_test_ok,
            last_test_error,
            message: blocked.then(|| no_credentials_message(provider_id)),
        }
    }

    /// The preflight of every routed role (or only `only`, when given).
    pub(crate) async fn preflight_report(&self, only: Option<&[String]>) -> PreflightReport {
        let routings: Vec<RoleRoutingConfig> = {
            let table = self.state.role_routings.read().await;
            let mut rows: Vec<RoleRoutingConfig> = table.values().cloned().collect();
            rows.sort_by(|a, b| a.role.cmp(&b.role));
            rows
        };
        let mut providers: Vec<ProviderPreflight> = Vec::new();
        let mut roles = Vec::new();
        for routing in routings {
            if let Some(only) = only {
                if !only
                    .iter()
                    .any(|r| r.trim().eq_ignore_ascii_case(&routing.role))
                {
                    continue;
                }
            }
            let mut statuses = Vec::new();
            for target in routing.targets.iter().take(if routing.fallback_enabled {
                usize::MAX
            } else {
                1
            }) {
                let id = target.provider_id.trim();
                let status = match providers.iter().find(|p| p.provider_id == id) {
                    Some(known) => known.clone(),
                    None => {
                        let fresh = self.provider_preflight(id).await;
                        providers.push(fresh.clone());
                        fresh
                    }
                };
                statuses.push(status);
            }
            let blocking = statuses
                .iter()
                .find(|s| s.status == "no_credentials")
                .cloned();
            // A role with a working fallback still runs: it is blocked only when every
            // target is known to have no credentials.
            let all_blocked =
                !statuses.is_empty() && statuses.iter().all(|s| s.status == "no_credentials");
            roles.push(RolePreflight {
                role: routing.role.clone(),
                ok: !all_blocked,
                blocking_provider: all_blocked
                    .then(|| blocking.clone())
                    .flatten()
                    .map(|b| b.provider_id),
                message: all_blocked
                    .then(|| blocking.and_then(|b| b.message))
                    .flatten(),
                provider_ids: statuses.iter().map(|s| s.provider_id.clone()).collect(),
            });
        }
        PreflightReport {
            upstream_credentials_verified: false,
            ok: roles.iter().all(|r| r.ok),
            roles,
            providers,
        }
    }

    pub(crate) async fn roles_preflight_impl(
        &self,
        ext: &RpcExtensions,
        roles: Option<Vec<String>>,
    ) -> RpcResult<PreflightReport> {
        self.authorize(ext, "roles.preflight").await?;
        Ok(self.preflight_report(roles.as_deref()).await)
    }

    /// `runs.start`'s guard: refuse, before any run row exists, when the role that
    /// answers the Idea stage is routed only to providers with no credentials.
    pub(crate) async fn require_idea_credentials(&self) -> RpcResult<()> {
        let intake = vec!["intake".to_string()];
        let report = self.preflight_report(Some(&intake)).await;
        if let Some(row) = report.roles.iter().find(|r| !r.ok) {
            let provider = row.blocking_provider.clone().unwrap_or_default();
            return Err(ErrorObject::owned(
                -32000,
                no_credentials_message(&provider),
                Some(serde_json::json!({
                    "kind": PROVIDER_NO_CREDENTIALS_KIND,
                    "provider": provider,
                    "role": row.role,
                })),
            ));
        }
        Ok(())
    }
}
