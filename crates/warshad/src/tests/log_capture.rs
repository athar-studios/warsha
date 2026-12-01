use super::*;

/// The log lines a daemon wrote, kept by a test subscriber.
///
/// Two of this batch's findings are about the *shape* of the log rather than the value
/// of any field: a startup line written twice, and a refusal line written 1.3 million
/// times. Neither is assertable from a handler's return value, so the daemon's own
/// output is captured and counted.
#[derive(Clone, Default)]
pub(super) struct LogCapture(Arc<std::sync::Mutex<Vec<String>>>);

impl LogCapture {
    /// Every line written so far.
    pub(super) fn lines(&self) -> Vec<String> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// How many lines carry `needle`.
    pub(super) fn count_matching(&self, needle: &str) -> usize {
        self.lines()
            .iter()
            .filter(|line| line.contains(needle))
            .count()
    }
}

/// The one field of an event a log-shape test needs: its message.
#[derive(Default)]
pub(super) struct MessageVisitor {
    message: String,
}

impl tracing::field::Visit for MessageVisitor {
    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        if field.name() == "message" {
            self.message = value.to_string();
        } else {
            // Every other field too: a value logged as `args = ...` is exactly
            // what a no-secrets-in-logs assertion has to be able to see.
            self.message.push_str(&format!(" {}={value}", field.name()));
        }
    }

    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            self.message = format!("{value:?}");
        } else {
            self.message
                .push_str(&format!(" {}={value:?}", field.name()));
        }
    }
}

/// A subscriber layer that appends each event's level and message to a [`LogCapture`].
pub(super) struct CaptureLayer(LogCapture);

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for CaptureLayer {
    fn on_event(
        &self,
        event: &tracing::Event<'_>,
        _ctx: tracing_subscriber::layer::Context<'_, S>,
    ) {
        let mut visitor = MessageVisitor::default();
        event.record(&mut visitor);
        self.0
             .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(format!("{} {}", event.metadata().level(), visitor.message));
    }
}

/// The capture, with a filter mounted beside it.
///
/// The filter is not decoration. tracing caches, per callsite, whether it is *ever*
/// enabled, and a callsite first reached by another test running in parallel — with no
/// subscriber of its own — is cached as "never", which blinds a thread-local capture to
/// exactly the line it is looking for. A subscriber that answers `Interest::sometimes()`
/// bypasses that cache, so the capture sees the events whatever the rest of the suite
/// has already done to the callsite: without the filter these two tests pass under
/// `--test-threads=1` and fail in a parallel run.
pub(super) fn capture_subscriber(
    capture: &LogCapture,
) -> impl tracing::Subscriber + Send + Sync + 'static {
    use tracing_subscriber::layer::SubscriberExt;

    tracing_subscriber::Registry::default()
        .with(CaptureLayer(capture.clone()))
        .with(tracing_subscriber::filter::Targets::new().with_default(tracing::Level::TRACE))
}
