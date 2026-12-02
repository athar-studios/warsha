//! Is Git installed? (D-RN-E2E-BACKEND-1, fix 1.)
//!
//! Every project operation shells out to `git`. On a machine without it, the first
//! `projects.create` used to die with the raw `cannot initialize repository at …: io
//! error: No such file or directory`. This module probes `git --version` first so the
//! failure is a typed, actionable error (`data.kind = "git_missing"`) and so a client
//! can ask `projects.git_status` at first run, before the owner types anything.

use std::cell::RefCell;
use std::ffi::OsStr;
use std::time::Duration;

use jsonrpsee::types::{ErrorObject, ErrorObjectOwned};
use serde::{Deserialize, Serialize};

#[cfg(test)]
thread_local! {
    static TEST_GIT_PROGRAM: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// The `data.kind` of the typed error a missing Git produces.
pub const GIT_MISSING_KIND: &str = "git_missing";

/// The plain, actionable message. Free of paths and secrets.
pub const GIT_MISSING_MESSAGE: &str = "Git is not installed or not on PATH. Install Git from https://git-scm.com/downloads and restart Warsha.";

/// How long `git --version` may take before it counts as unavailable.
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

/// What `projects.git_status` answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitStatus {
    /// Whether a runnable `git` was found on `PATH`.
    pub git_available: bool,
    /// The trimmed `git --version` line (e.g. `git version 2.43.0`), when available.
    pub git_version: Option<String>,
}

/// Run `<program> --version` and report what came back.
///
/// `program` is a seam: production passes `git`; a test passes a path that does not
/// exist, so the missing-Git branch is exercised without touching the process `PATH`.
pub async fn probe_git_program(program: impl AsRef<OsStr>) -> GitStatus {
    let mut command = tokio::process::Command::new(program);
    command
        .arg("--version")
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    let output = tokio::time::timeout(PROBE_TIMEOUT, command.output()).await;
    match output {
        Ok(Ok(out)) if out.status.success() => {
            let line = String::from_utf8_lossy(&out.stdout).trim().to_string();
            GitStatus {
                git_available: true,
                git_version: if line.is_empty() { None } else { Some(line) },
            }
        }
        _ => GitStatus {
            git_available: false,
            git_version: None,
        },
    }
}

/// The probe for the real `git` on `PATH`.
///
/// In tests, `with_git_program` can override the program for a single
/// call, avoiding process-wide env var leakage across parallel tests.
pub async fn probe_git() -> GitStatus {
    // Test-only thread-local override (module-level)
    #[cfg(test)]
    {
        if let Some(program) = TEST_GIT_PROGRAM.with(|cell| cell.borrow().clone()) {
            return probe_git_program(program).await;
        }
    }
    probe_git_program("git").await
}

/// Test-only: run a closure that returns a future, with a temporary git program override.
/// This avoids process-wide env var leakage across parallel tests.
#[cfg(test)]
pub async fn with_git_program<F, Fut>(program: &str, f: F) -> Fut::Output
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future,
{
    TEST_GIT_PROGRAM.with(|cell| {
        *cell.borrow_mut() = Some(program.to_string());
    });
    let result = f().await;
    TEST_GIT_PROGRAM.with(|cell| {
        *cell.borrow_mut() = None;
    });
    result
}

/// Test-only: run an async closure with a temporary git program override.
/// Convenience wrapper that accepts an async block directly.
#[cfg(test)]
pub async fn with_git_program_async<F, Fut>(program: &str, f: F) -> Fut::Output
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future,
{
    with_git_program(program, f).await
}

/// The typed refusal a missing Git produces.
pub(crate) fn git_missing_error() -> ErrorObjectOwned {
    ErrorObject::owned(
        -32000,
        GIT_MISSING_MESSAGE,
        Some(serde_json::json!({ "kind": GIT_MISSING_KIND })),
    )
}

/// `Ok(())` when Git runs, otherwise the typed [`git_missing_error`].
pub(crate) async fn ensure_git_available() -> Result<(), ErrorObjectOwned> {
    if probe_git().await.git_available {
        Ok(())
    } else {
        Err(git_missing_error())
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_missing_program_is_reported_unavailable() {
        let status = probe_git_program("/nonexistent/warsha-no-such-git").await;
        assert!(!status.git_available);
        assert_eq!(status.git_version, None);
    }

    #[test]
    fn the_error_is_typed_and_actionable() {
        let error = git_missing_error();
        assert_eq!(error.message(), GIT_MISSING_MESSAGE);
        let data: serde_json::Value =
            serde_json::from_str(error.data().map(|d| d.get()).unwrap_or("null"))
                .expect("data is json");
        assert_eq!(data["kind"], "git_missing");
        assert!(error.message().contains("https://git-scm.com/downloads"));
    }

    #[tokio::test]
    async fn test_git_program_override_works() {
        use crate::git_preflight::{with_git_program_async, probe_git};
        let status = with_git_program_async("/no/such/git", || async {
            probe_git().await
        }).await;
        assert!(!status.git_available);
        assert_eq!(status.git_version, None);
    }
}
