use super::*;
use draft_access::{Destination, DraftAdapter, DraftRequest};
use mcp::contracts::{
    DraftArguments, DraftOutcome, DraftResult, ForwardDraftArguments, ReplyDraftArguments,
};
use mcp::error::ToolError;
use mcp::ids::UntrustedKey;

#[derive(Default)]
struct Adapter {
    message: Option<Message<&'static str>>,
    destination: Option<Destination>,
    prepare_error: Option<ToolError>,
    outcome: Option<DraftOutcome>,
    calls: Vec<&'static str>,
    source: Option<&'static str>,
    appended: Option<String>,
}

impl Adapter {
    fn new(outcome: DraftOutcome) -> Self {
        Self {
            outcome: Some(outcome),
            ..Self::default()
        }
    }

    fn with_message(mut self, resource: &'static str, received_at: i64) -> Self {
        self.message = Some(Message {
            resource: resource.to_owned(),
            received_at,
            value: "source-handle",
        });
        self
    }

    fn with_destination(mut self, destination: Destination) -> Self {
        self.destination = Some(destination);
        self
    }

    fn failing(mut self, error: ToolError) -> Self {
        self.prepare_error = Some(error);
        self
    }

    fn calls(&self, name: &str) -> usize {
        self.calls.iter().filter(|call| **call == name).count()
    }

    fn counts(&self) -> [usize; 3] {
        ["message", "prepare", "append"].map(|name| self.calls(name))
    }
}

impl DraftAdapter for Adapter {
    type Source = &'static str;
    type Prepared = &'static str;

    fn message(&mut self, _: &UntrustedKey) -> Result<Option<Message<Self::Source>>, ToolError> {
        self.calls.push("message");
        Ok(self.message.take())
    }

    fn destination(&mut self) -> Option<Destination> {
        self.calls.push("destination");
        self.destination.take()
    }

    fn prepare(
        &mut self,
        request: DraftRequest<'_>,
        source: Option<Self::Source>,
    ) -> Result<Self::Prepared, ToolError> {
        self.calls.push("prepare");
        if let DraftRequest::New(args) = request {
            assert_eq!(args.subject, "Subject");
            assert!(source.is_none());
        }
        self.source = source;
        self.prepare_error.map_or(Ok("prepared"), Err)
    }

    fn append(&mut self, destination: &str, _: Self::Prepared) -> DraftOutcome {
        self.calls.push("append");
        self.appended = Some(destination.to_owned());
        self.outcome.take().unwrap_or(DraftOutcome::Unknown)
    }
}

fn error<T>(result: Result<T, ToolError>) -> ToolError {
    result.err().expect("expected error")
}

fn saved(result: Result<DraftResult, ToolError>) {
    let result = result.unwrap_or_else(|error| panic!("unexpected error: {error:?}"));
    assert_eq!(serde_json::to_string(&result).unwrap(), r#"{"saved":true}"#);
}

fn key(value: &str) -> UntrustedKey {
    ResourceKind::Message
        .decode(&ResourceKind::Message.encode(value.as_bytes()).unwrap())
        .unwrap()
}

fn new_args() -> DraftArguments {
    DraftArguments {
        identity: None,
        to: vec!["to@example.invalid".into()],
        cc: Vec::new(),
        bcc: Vec::new(),
        subject: "Subject".into(),
        body: "Body".into(),
    }
}

fn reply_args(message: &str) -> ReplyDraftArguments {
    ReplyDraftArguments {
        message: key(message),
        identity: None,
        reply_all: false,
        body: "Reply".into(),
    }
}

fn forward_args(message: &str) -> ForwardDraftArguments {
    ForwardDraftArguments {
        message: key(message),
        identity: None,
        to: vec!["to@example.invalid".into()],
        cc: Vec::new(),
        bcc: Vec::new(),
        include_attachments: false,
        body: "Forward".into(),
    }
}

fn mail_ready(env: &Environment, mail: &str) -> ReadyConfig {
    prepared(
        env,
        &format!(
            "draft_creation = true
             mail = {{ username = 'u', credential = 'shared', {mail} }}"
        ),
    )
}

fn allowed(ready: &ReadyConfig, request: DraftRequest<'_>, now: i64) {
    let mut adapter = Adapter::new(DraftOutcome::Confirmed)
        .with_message("INBOX", now)
        .with_destination(Destination::SpecialUse("Drafts".into()));
    saved(ready.save_draft(request, now, 0, &mut adapter));
    assert_eq!(adapter.source, Some("source-handle"));
    assert_eq!(adapter.counts(), [1, 1, 1]);
}

#[test]
fn disabled_draft_tools_fail_before_adapter_work() {
    let env = Environment::new().unwrap();
    let ready = prepared(&env, "mail = { username = 'u', credential = 'shared' }");
    let args = new_args();
    let mut adapter = Adapter::new(DraftOutcome::Confirmed)
        .with_destination(Destination::SpecialUse("Drafts".into()));
    assert_eq!(
        error(ready.save_draft(DraftRequest::New(&args), 0, 0, &mut adapter)),
        ToolUnavailable
    );
    assert!(adapter.calls.is_empty());
}

#[test]
fn destinations_ignore_read_allowlists_and_return_exact_saved_json() {
    let env = Environment::new().unwrap();
    for (folders, destination, name) in [
        (
            "",
            Destination::Configured("Configured/Drafts".into()),
            "Configured/Drafts",
        ),
        (
            "'INBOX'",
            Destination::SpecialUse("Drafts".into()),
            "Drafts",
        ),
    ] {
        let ready = mail_ready(&env, &format!("allowed_folders = [{folders}]"));
        assert!(!ready.allows_folder(name));
        let args = new_args();
        let mut adapter = Adapter::new(DraftOutcome::Confirmed).with_destination(destination);
        saved(ready.save_draft(DraftRequest::New(&args), 0, 0, &mut adapter));
        assert_eq!(adapter.appended.as_deref(), Some(name));
        assert_eq!(adapter.counts(), [0, 1, 1]);
    }
}

#[test]
fn missing_ambiguous_and_invalid_destinations_fail_before_prepare() {
    let env = Environment::new().unwrap();
    let ready = mail_ready(&env, "allowed_folders = []");
    let args = new_args();
    let invalid = "x".repeat(4097);
    for destination in [
        None,
        Some(Destination::Configured(String::new())),
        Some(Destination::SpecialUse("bad\nname".into())),
        Some(Destination::Configured(invalid)),
    ] {
        let mut adapter = Adapter::new(DraftOutcome::Confirmed);
        adapter.destination = destination;
        assert_eq!(
            error(ready.save_draft(DraftRequest::New(&args), 0, 0, &mut adapter)),
            ResourceUnavailable
        );
        assert_eq!(adapter.counts(), [0, 0, 0]);
        assert_eq!(adapter.calls("destination"), 1);
    }
}

#[test]
fn denied_stale_and_expired_sources_stop_before_prepare_or_append() {
    let env = Environment::new().unwrap();
    let ready = mail_ready(&env, "allowed_folders = ['INBOX'], history_seconds = 60");
    let now = 1_000;
    let reply = reply_args("reply");
    let mut stale = Adapter::default();
    assert_eq!(
        error(ready.save_draft(DraftRequest::Reply(&reply), now, 0, &mut stale)),
        ResourceUnavailable
    );
    assert_eq!(stale.calls, ["message"]);
    let mut adapter = Adapter::new(DraftOutcome::Confirmed)
        .with_message("Sent", now)
        .with_destination(Destination::SpecialUse("Drafts".into()));
    assert_eq!(
        error(ready.save_draft(DraftRequest::Reply(&reply), now, 0, &mut adapter)),
        ResourceUnavailable
    );
    assert_eq!(adapter.counts(), [1, 0, 0]);
    assert_eq!(adapter.calls("destination"), 0);

    let forward = forward_args("forward");
    let mut adapter = Adapter::new(DraftOutcome::Confirmed)
        .with_message("INBOX", now - 61)
        .with_destination(Destination::SpecialUse("Drafts".into()));
    assert_eq!(
        error(ready.save_draft(DraftRequest::Forward(&forward), now, 0, &mut adapter)),
        ResourceUnavailable
    );
    assert_eq!(adapter.counts(), [1, 0, 0]);
}

#[test]
fn allowed_reply_and_forward_pass_authorized_source_to_prepare() {
    let env = Environment::new().unwrap();
    let ready = mail_ready(&env, "allowed_folders = ['INBOX'], history_seconds = 60");
    let now = 1_000;
    let reply = reply_args("reply");
    allowed(&ready, DraftRequest::Reply(&reply), now);
    let forward = forward_args("forward");
    allowed(&ready, DraftRequest::Forward(&forward), now);
}

#[test]
fn validation_failure_and_unknown_outcome_do_not_retry_append() {
    let env = Environment::new().unwrap();
    let ready = mail_ready(&env, "allowed_folders = []");
    let args = new_args();
    let mut adapter = Adapter::new(DraftOutcome::Confirmed)
        .with_destination(Destination::Configured("Drafts".into()))
        .failing(InvalidArguments);
    assert_eq!(
        error(ready.save_draft(DraftRequest::New(&args), 0, 0, &mut adapter)),
        InvalidArguments
    );
    assert_eq!(adapter.counts(), [0, 1, 0]);

    let mut adapter = Adapter::new(DraftOutcome::Unknown)
        .with_destination(Destination::SpecialUse("Drafts".into()));
    assert_eq!(
        error(ready.save_draft(DraftRequest::New(&args), 0, 0, &mut adapter)),
        DraftStatusUnknown
    );
    assert_eq!(adapter.calls("append"), 1);
    assert_eq!(adapter.appended.as_deref(), Some("Drafts"));
}

#[test]
fn insufficient_response_budget_stops_before_lookup() {
    let env = Environment::new().unwrap();
    let ready = mail_ready(&env, "allowed_folders = ['INBOX']");
    let mut adapter = Adapter::default();
    let request = forward_args("forward");
    assert_eq!(
        error(ready.save_draft(DraftRequest::Forward(&request), 0, usize::MAX, &mut adapter)),
        ToolError::LimitExceeded
    );
    assert!(adapter.calls.is_empty());
}

#[test]
fn draft_creation_never_grants_access_to_the_destination() {
    const TARGET: &str = "private-marker/Drafts";
    let env = Environment::new().unwrap();
    for folders in ["[]", "['INBOX']"] {
        let ready = mail_ready(&env, &format!("allowed_folders = {folders}"));
        let adapter = |outcome| {
            Adapter::new(outcome).with_destination(Destination::Configured(TARGET.into()))
        };
        let mut create = adapter(DraftOutcome::Confirmed);
        saved(ready.save_draft(DraftRequest::New(&new_args()), 100, 0, &mut create));
        assert_eq!(create.appended.as_deref(), Some(TARGET));
        assert!(!ready.allows_folder(TARGET));
        let rows = [message(TARGET, 100, 1)];
        assert_eq!(ready.message_count(&rows, 100), 0);
        assert!(ready
            .message_candidates(&rows, 100, 0, PageSize::new(None).unwrap())
            .is_empty());

        let reply = reply_args("previously-issued");
        let forward = forward_args("previously-issued");
        assert_eq!(
            ready.resolve_message(&reply.message, 100, |_| Ok(Some(message(TARGET, 100, 1)))),
            Err(ResourceUnavailable)
        );
        for request in [DraftRequest::Reply(&reply), DraftRequest::Forward(&forward)] {
            let mut source = adapter(DraftOutcome::Confirmed).with_message(TARGET, 100);
            let denied = error(ready.save_draft(request, 100, 0, &mut source));
            assert_eq!(denied, ResourceUnavailable);
            assert!(!denied.message().contains(TARGET));
            assert_eq!(source.calls, ["message"]);
        }

        let mut uncertain = adapter(DraftOutcome::Unknown);
        let err = error(ready.save_draft(DraftRequest::New(&new_args()), 100, 0, &mut uncertain));
        assert_eq!(err, DraftStatusUnknown);
        assert!(!err.message().contains(TARGET));
        assert_eq!(uncertain.calls("append"), 1);
    }
}
