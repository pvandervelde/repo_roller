//! Records the spans and log lines of this workspace's crates, to check where
//! the GitHub host ends up (#383).

use std::fmt::Write as _;
use std::sync::{Arc, Mutex, OnceLock};

use tracing::span::{Attributes, Id, Record};
use tracing::{Dispatch, Event, Subscriber};
use tracing_subscriber::layer::{Context, SubscriberExt as _};
use tracing_subscriber::registry::LookupSpan;
use tracing_subscriber::{Layer, Registry};

/// Only these targets are looked at: other crates record request URLs.
const WORKSPACE_CRATES: [&str; 7] = [
    "auth_handler",
    "config_manager",
    "github_client",
    "repo_roller_api",
    "repo_roller_core",
    "template_engine",
    "test_cleanup",
];

/// One recorded field of a span or an event.
#[derive(Debug, Clone)]
pub struct Field {
    /// Name of the span, or of the event's callsite.
    pub span: String,
    /// Field name; `message` for the text of a log line.
    pub name: String,
    /// The value, formatted with `Debug`.
    pub value: String,
}

/// A layer that stores every field of every span and event of the workspace.
#[derive(Clone, Default)]
pub struct Capture {
    fields: Arc<Mutex<Vec<Field>>>,
}

impl Capture {
    /// Records on this thread until the guard is dropped. Use it in a
    /// single-threaded runtime.
    pub fn install() -> (Self, tracing::subscriber::DefaultGuard) {
        // With a second live dispatcher, `tracing` can't cache a callsite as
        // disabled because another test's thread reached it first.
        static SECOND: OnceLock<Dispatch> = OnceLock::new();
        SECOND.get_or_init(|| Dispatch::new(Registry::default()));

        let capture = Self::default();
        let subscriber = Registry::default().with(capture.clone());
        let guard = tracing::subscriber::set_default(subscriber);
        (capture, guard)
    }

    /// Every recorded field.
    pub fn fields(&self) -> Vec<Field> {
        self.fields.lock().expect("capture lock").clone()
    }

    /// The names of the fields recorded for the span `span`.
    pub fn field_names(&self, span: &str) -> Vec<String> {
        self.fields()
            .into_iter()
            .filter(|field| field.span == span)
            .map(|field| field.name)
            .collect()
    }

    /// The values of field `name` of the span `span`.
    pub fn values(&self, span: &str, name: &str) -> Vec<String> {
        self.fields()
            .into_iter()
            .filter(|field| field.span == span && field.name == name)
            .map(|field| field.value)
            .collect()
    }

    /// Panics when a recorded value contains `secret`, or when nothing at all
    /// was recorded, which would make the check empty.
    pub fn assert_hides(&self, secret: &str) {
        let fields = self.fields();
        assert!(!fields.is_empty(), "nothing was captured");
        let leaks: Vec<&Field> = fields
            .iter()
            .filter(|field| field.value.contains(secret))
            .collect();
        assert!(leaks.is_empty(), "the secret was recorded in {leaks:?}");
    }

    fn push(&self, target: &str, span: &str, record: impl FnOnce(&mut Visitor)) {
        let krate = target.split("::").next().unwrap_or_default();
        if !WORKSPACE_CRATES.contains(&krate) {
            return;
        }
        let mut visitor = Visitor(Vec::new());
        record(&mut visitor);
        let mut fields = self.fields.lock().expect("capture lock");
        // A span without fields still counts as recorded.
        if visitor.0.is_empty() {
            visitor.0.push((String::new(), String::new()));
        }
        fields.extend(visitor.0.into_iter().map(|(name, value)| Field {
            span: span.to_string(),
            name,
            value,
        }));
    }
}

struct Visitor(Vec<(String, String)>);

impl tracing::field::Visit for Visitor {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        let mut text = String::new();
        let _ = write!(text, "{value:?}");
        self.0.push((field.name().to_string(), text));
    }
}

impl<S> Layer<S> for Capture
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    fn on_new_span(&self, attributes: &Attributes<'_>, _id: &Id, _context: Context<'_, S>) {
        let metadata = attributes.metadata();
        self.push(metadata.target(), metadata.name(), |visitor| {
            attributes.record(visitor);
        });
    }

    fn on_record(&self, id: &Id, values: &Record<'_>, context: Context<'_, S>) {
        if let Some(metadata) = context.metadata(id) {
            self.push(metadata.target(), metadata.name(), |visitor| {
                values.record(visitor);
            });
        }
    }

    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        let metadata = event.metadata();
        self.push(metadata.target(), metadata.name(), |visitor| {
            event.record(visitor);
        });
    }
}
