//! Feedback the user writes and sends from Help, delivered to Sentry's User
//! Feedback inbox through the diagnostics DSN.
//!
//! Like Switchify for Android, sending feedback needs diagnostics consent. A
//! message is sent once, when the user presses Send, and the result goes back
//! to the form. It is never queued, written to disk, logged or added to a
//! diagnostics event, so the free text and email leave only in this envelope.

use serde::Deserialize;
use serde_json::json;

use super::{
    base_event, envelope_header, BuildInfo, EventBase, SendOutcome, TelemetryConsent,
    TelemetryService, SDK_NAME,
};

/// The longest message accepted, in characters. The UI reads it from the
/// settings contract.
pub(crate) const MAX_FEEDBACK_MESSAGE_CHARS: usize = 4000;
/// The longest contact email accepted, in characters (RFC 5321's path limit).
pub(crate) const MAX_FEEDBACK_EMAIL_CHARS: usize = 254;

/// What the feedback is about, as on Android.
#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) enum FeedbackKind {
    BugReport,
    FeatureRequest,
    Suggestion,
    Other,
}

impl FeedbackKind {
    /// The tag value, matching the `feedback_type` Android sends.
    fn tag(self) -> &'static str {
        match self {
            Self::BugReport => "bug_report",
            Self::FeatureRequest => "feature_request",
            Self::Suggestion => "suggestion",
            Self::Other => "other",
        }
    }
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Feedback {
    pub(crate) kind: FeedbackKind,
    pub(crate) message: String,
    #[serde(default)]
    pub(crate) contact_email: Option<String>,
}

/// Leaves out what the user wrote, so a `{:?}` in a log cannot leak it.
impl std::fmt::Debug for Feedback {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Feedback")
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FeedbackError {
    /// Diagnostics sharing is off or undecided.
    NotShared,
    /// This build has no diagnostics DSN, or has not started telemetry yet.
    Unavailable,
    EmptyMessage,
    MessageTooLong,
    InvalidEmail,
    /// Sentry could not be reached or refused the envelope, or the user
    /// turned diagnostics off while it was being sent.
    NotSent,
}

impl FeedbackError {
    /// What the form shows. None of them repeat what the user wrote.
    pub(crate) fn message(self) -> &'static str {
        match self {
            Self::NotShared => "Turn on anonymous diagnostics to send feedback.",
            Self::Unavailable => "This copy of Switchify PC is not set up to send feedback.",
            Self::EmptyMessage => "Write your feedback first.",
            Self::MessageTooLong => "Your feedback is too long. Shorten it and try again.",
            Self::InvalidEmail => "Check the email address, or leave it empty.",
            Self::NotSent => {
                "Your feedback could not be sent. Check your internet connection and try again."
            }
        }
    }
}

/// Checked feedback, trimmed and within the limits. No `Debug`, so it
/// cannot be logged; tests compare its fields.
#[derive(Clone, PartialEq, Eq)]
struct ValidFeedback {
    kind: FeedbackKind,
    message: String,
    contact_email: Option<String>,
}

fn validate(feedback: Feedback) -> Result<ValidFeedback, FeedbackError> {
    let message = feedback.message.trim();
    if message.is_empty() {
        return Err(FeedbackError::EmptyMessage);
    }
    if message.chars().count() > MAX_FEEDBACK_MESSAGE_CHARS {
        return Err(FeedbackError::MessageTooLong);
    }
    let contact_email = feedback
        .contact_email
        .as_deref()
        .map(str::trim)
        .filter(|email| !email.is_empty())
        .map(|email| {
            if is_plausible_email(email) {
                Ok(email.to_owned())
            } else {
                Err(FeedbackError::InvalidEmail)
            }
        })
        .transpose()?;
    Ok(ValidFeedback {
        kind: feedback.kind,
        message: message.to_owned(),
        contact_email,
    })
}

/// One `@` between a non-empty local part and a dotted domain, with no
/// spaces or control characters. Only a typo check: the address is used only
/// to reply.
fn is_plausible_email(email: &str) -> bool {
    if email.chars().count() > MAX_FEEDBACK_EMAIL_CHARS
        || email
            .chars()
            .any(|character| character.is_whitespace() || character.is_control())
    {
        return false;
    }
    let Some((local, domain)) = email.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && !domain.contains('@')
        && domain.split('.').filter(|label| !label.is_empty()).count() >= 2
        && !domain.starts_with('.')
        && !domain.ends_with('.')
}

impl TelemetryService {
    /// Sends feedback once and reports whether Sentry accepted it. Opting out
    /// while it is in flight cancels it.
    pub(crate) async fn send_feedback(&self, feedback: Feedback) -> Result<(), FeedbackError> {
        let feedback = validate(feedback)?;
        let config = self
            .inner
            .config
            .clone()
            .ok_or(FeedbackError::Unavailable)?;
        // Subscribe before reading consent, so an opt-out after the read
        // still cancels the send.
        let mut consent = self.inner.consent_tx.subscribe();
        let (install_id, build) = {
            let data = self
                .inner
                .data
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if data.consent != TelemetryConsent::Enabled {
                return Err(FeedbackError::NotShared);
            }
            let install_id = data.install_id.clone().ok_or(FeedbackError::NotShared)?;
            let build = data.build.clone().ok_or(FeedbackError::Unavailable)?;
            (install_id, build)
        };
        if !*consent.borrow_and_update() {
            return Err(FeedbackError::NotShared);
        }
        let envelope = feedback_envelope(
            &feedback,
            &install_id,
            &build,
            &uuid::Uuid::new_v4().simple().to_string(),
            crate::state::now_ms(),
        );
        let outcome = tokio::select! {
            biased;
            _ = consent.wait_for(|enabled| !*enabled) => return Err(FeedbackError::NotSent),
            outcome = self.inner.transport.send(config, envelope) => outcome,
        };
        match outcome {
            SendOutcome::Sent => Ok(()),
            SendOutcome::Retry | SendOutcome::Drop => Err(FeedbackError::NotSent),
        }
    }
}

/// A Sentry envelope with one `feedback` item. Apart from the message and the
/// optional contact email, it carries only what a diagnostics event does.
fn feedback_envelope(
    feedback: &ValidFeedback,
    install_id: &str,
    build: &BuildInfo,
    event_id: &str,
    now_ms: i64,
) -> String {
    let mut context = json!({ "message": feedback.message, "source": SDK_NAME });
    if let Some(email) = &feedback.contact_email {
        context["contact_email"] = json!(email);
    }
    let mut event = base_event(&EventBase {
        event_id,
        timestamp_ms: now_ms,
        level: "info",
        version: &build.version,
        platform: &build.platform,
        install_id,
    });
    // Sentry's JavaScript SDK marks the event body as feedback as well as the item.
    event["type"] = json!("feedback");
    event["tags"]["feedback_type"] = json!(feedback.kind.tag());
    event["contexts"]["feedback"] = context;
    [
        envelope_header(event_id, now_ms),
        json!({ "type": "feedback" }).to_string(),
        event.to_string(),
    ]
    .join("\n")
        + "\n"
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::Value;

    use super::*;
    use crate::telemetry::tests::{lines, test_service, BlockingTransport, FakeTransport};

    fn feedback(kind: FeedbackKind, message: &str, email: Option<&str>) -> Feedback {
        Feedback {
            kind,
            message: message.into(),
            contact_email: email.map(Into::into),
        }
    }

    /// Records the build as `start` does, without opening a session that
    /// would take a fake transport's first outcome.
    fn record_build(service: &TelemetryService, platform: &str) {
        service.inner.data.lock().unwrap().build = Some(BuildInfo {
            version: "1.30.0".into(),
            platform: platform.into(),
        });
    }

    #[test]
    fn the_json_the_ui_sends_deserializes() {
        for (kind, expected) in [
            ("bugReport", FeedbackKind::BugReport),
            ("featureRequest", FeedbackKind::FeatureRequest),
            ("suggestion", FeedbackKind::Suggestion),
            ("other", FeedbackKind::Other),
        ] {
            let parsed: Feedback = serde_json::from_value(
                json!({ "kind": kind, "message": "Hi", "contactEmail": "me@example.com" }),
            )
            .unwrap();
            assert_eq!(parsed.kind, expected);
            assert_eq!(parsed.contact_email.as_deref(), Some("me@example.com"));
        }
        let without: Feedback = serde_json::from_value(
            json!({ "kind": "other", "message": "Hi", "contactEmail": null }),
        )
        .unwrap();
        assert_eq!(without.contact_email, None);
        let missing: Feedback =
            serde_json::from_value(json!({ "kind": "other", "message": "Hi" })).unwrap();
        assert_eq!(missing.contact_email, None);
        assert!(
            serde_json::from_value::<Feedback>(json!({ "kind": "praise", "message": "Hi" }))
                .is_err()
        );
    }

    fn feedback_items(transport: &FakeTransport) -> Vec<Vec<Value>> {
        transport
            .sent()
            .iter()
            .map(|envelope| lines(envelope))
            .filter(|envelope| envelope[1]["type"] == "feedback")
            .collect()
    }

    #[test]
    fn messages_are_trimmed_and_must_not_be_empty_or_too_long() {
        let valid = validate(feedback(
            FeedbackKind::Suggestion,
            "  More voices  ",
            Some("  "),
        ))
        .unwrap();
        assert_eq!(valid.message, "More voices");
        assert_eq!(valid.contact_email, None);
        assert_eq!(
            validate(feedback(FeedbackKind::Other, " \n\t", None)).err(),
            Some(FeedbackError::EmptyMessage)
        );
        let longest = "é".repeat(MAX_FEEDBACK_MESSAGE_CHARS);
        assert!(validate(feedback(FeedbackKind::Other, &longest, None)).is_ok());
        assert_eq!(
            validate(feedback(FeedbackKind::Other, &format!("{longest}e"), None)).err(),
            Some(FeedbackError::MessageTooLong)
        );
    }

    #[test]
    fn contact_emails_get_a_typo_check() {
        for good in ["me@example.com", " me+switch@mail.example.co.uk "] {
            assert!(
                validate(feedback(FeedbackKind::Other, "hi", Some(good))).is_ok(),
                "{good}"
            );
        }
        let too_long = format!("{}@example.com", "a".repeat(MAX_FEEDBACK_EMAIL_CHARS));
        for bad in [
            "me",
            "me@",
            "@example.com",
            "me@example",
            "me@.example.com",
            "me@example.com.",
            "me@@example.com",
            "me @example.com",
            too_long.as_str(),
        ] {
            assert_eq!(
                validate(feedback(FeedbackKind::Other, "hi", Some(bad))).err(),
                Some(FeedbackError::InvalidEmail),
                "{bad}"
            );
        }
    }

    #[test]
    fn the_envelope_is_a_sentry_feedback_item_with_only_the_allowed_fields() {
        let valid = validate(feedback(
            FeedbackKind::BugReport,
            "Scanning stops",
            Some("me@example.com"),
        ))
        .unwrap();
        let build = BuildInfo {
            version: "1.30.0-rc.1".into(),
            platform: "windows".into(),
        };
        let envelope = lines(&feedback_envelope(
            &valid,
            "install",
            &build,
            "0123456789abcdef0123456789abcdef",
            1_700_000_000_000,
        ));
        assert_eq!(envelope.len(), 3);
        assert_eq!(
            envelope[0],
            json!({ "event_id": "0123456789abcdef0123456789abcdef", "sent_at": "2023-11-14T22:13:20.000Z" })
        );
        assert_eq!(envelope[1], json!({ "type": "feedback" }));
        let event = &envelope[2];
        let mut keys = event
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect::<Vec<_>>();
        keys.sort();
        assert_eq!(
            keys,
            [
                "contexts",
                "environment",
                "event_id",
                "level",
                "platform",
                "release",
                "sdk",
                "tags",
                "timestamp",
                "type",
                "user"
            ]
        );
        assert_eq!(
            event["contexts"]["feedback"],
            json!({ "message": "Scanning stops", "contact_email": "me@example.com", "source": "switchify-pc" })
        );
        assert_eq!(
            event["tags"],
            json!({ "os": "windows", "feedback_type": "bug_report" })
        );
        assert_eq!(event["user"], json!({ "id": "install", "geo": {} }));
        assert_eq!(event["release"], "switchify-pc@1.30.0-rc.1");
        assert_eq!(event["environment"], "prerelease");
        assert_eq!(event["sdk"]["settings"]["infer_ip"], "never");
    }

    #[test]
    fn an_envelope_without_an_email_leaves_it_out() {
        let valid = validate(feedback(FeedbackKind::Suggestion, "Thanks", None)).unwrap();
        let build = BuildInfo {
            version: "1.30.0".into(),
            platform: "macos".into(),
        };
        let envelope = lines(&feedback_envelope(&valid, "install", &build, "id", 0));
        assert_eq!(
            envelope[2]["contexts"]["feedback"],
            json!({ "message": "Thanks", "source": "switchify-pc" })
        );
    }

    #[tokio::test]
    async fn feedback_is_sent_once_with_the_install_id_and_never_stored() {
        let transport = Arc::new(FakeTransport::new([]));
        let (service, path) = test_service(TelemetryConsent::Enabled, transport.clone());
        service.start("1.30.0", "windows");
        service
            .send_feedback(feedback(
                FeedbackKind::FeatureRequest,
                "Add dwell scanning",
                Some("me@example.com"),
            ))
            .await
            .unwrap();
        let items = feedback_items(&transport);
        assert_eq!(items.len(), 1);
        let disk = std::fs::read_to_string(&path).unwrap();
        assert_eq!(
            items[0][2]["user"]["id"],
            serde_json::from_str::<Value>(&disk).unwrap()["installId"]
        );
        assert_eq!(items[0][2]["tags"]["feedback_type"], "feature_request");
        assert!(!disk.contains("dwell scanning"));
        assert!(!disk.contains("me@example.com"));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[tokio::test]
    async fn feedback_needs_diagnostics_consent() {
        for consent in [TelemetryConsent::Undecided, TelemetryConsent::Disabled] {
            let transport = Arc::new(FakeTransport::new([]));
            let (service, path) = test_service(consent, transport.clone());
            service.start("1.30.0", "macos");
            assert_eq!(
                service
                    .send_feedback(feedback(FeedbackKind::Other, "Hello", None))
                    .await,
                Err(FeedbackError::NotShared)
            );
            assert!(transport.sent().is_empty());
            assert!(!path.exists());
        }
    }

    #[tokio::test]
    async fn invalid_feedback_is_rejected_before_anything_is_sent() {
        let transport = Arc::new(FakeTransport::new([]));
        let (service, path) = test_service(TelemetryConsent::Enabled, transport.clone());
        service.start("1.30.0", "macos");
        assert_eq!(
            service
                .send_feedback(feedback(FeedbackKind::Other, "   ", None))
                .await,
            Err(FeedbackError::EmptyMessage)
        );
        assert!(feedback_items(&transport).is_empty());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[tokio::test]
    async fn a_failed_send_is_reported_and_not_retried() {
        for outcome in [SendOutcome::Retry, SendOutcome::Drop] {
            let transport = Arc::new(FakeTransport::new([outcome]));
            let (service, path) = test_service(TelemetryConsent::Enabled, transport.clone());
            // The build is recorded without `start`, so no session opening
            // takes the failing outcome.
            record_build(&service, "windows");
            assert_eq!(
                service
                    .send_feedback(feedback(FeedbackKind::BugReport, "Crash", None))
                    .await,
                Err(FeedbackError::NotSent)
            );
            // Only the one attempt: feedback is never queued for a retry.
            assert_eq!(transport.sent().len(), 1);
            let disk = std::fs::read_to_string(&path).unwrap();
            assert!(!disk.contains("Crash"));
            let _ = std::fs::remove_dir_all(path.parent().unwrap());
        }
    }

    #[tokio::test]
    async fn a_build_without_a_dsn_or_build_info_cannot_send() {
        let transport = Arc::new(FakeTransport::new([]));
        let (service, path) = test_service(TelemetryConsent::Enabled, transport.clone());
        // `start` has not recorded the build yet.
        assert_eq!(
            service
                .send_feedback(feedback(FeedbackKind::Other, "Hi", None))
                .await,
            Err(FeedbackError::Unavailable)
        );
        let _ = std::fs::remove_dir_all(path.parent().unwrap());

        let path = crate::telemetry::tests::temp_path();
        let service = TelemetryService::with_transport(
            path.clone(),
            TelemetryConsent::Enabled,
            None,
            transport.clone(),
        );
        service.start("1.30.0", "macos");
        assert_eq!(
            service
                .send_feedback(feedback(FeedbackKind::Other, "Hi", None))
                .await,
            Err(FeedbackError::Unavailable)
        );
        assert!(transport.sent().is_empty());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[tokio::test]
    async fn opting_out_while_feedback_is_in_flight_cancels_it() {
        let started = Arc::new(tokio::sync::Notify::new());
        let release = Arc::new(tokio::sync::Notify::new());
        let delivered = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let transport = Arc::new(BlockingTransport {
            started: started.clone(),
            release: release.clone(),
            delivered: delivered.clone(),
        });
        let (service, path) = test_service(TelemetryConsent::Enabled, transport);
        record_build(&service, "macos");
        let started_signal = started.notified();
        let sender = service.clone();
        let send = tokio::spawn(async move {
            sender
                .send_feedback(feedback(FeedbackKind::Other, "Hello", None))
                .await
        });
        started_signal.await;
        service.set_consent(TelemetryConsent::Disabled);
        assert_eq!(send.await.unwrap(), Err(FeedbackError::NotSent));
        release.notify_waiters();
        assert_eq!(delivered.load(std::sync::atomic::Ordering::SeqCst), 0);
        assert!(!path.exists());
    }
}
