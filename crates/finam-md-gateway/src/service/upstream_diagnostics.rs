//! Schedule/M10 rejecting branches share the existing bounded REST log budget.
use super::*;
use serde::Serialize;
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Operation {
    Schedule,
    M10History,
}
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Stage {
    Fetch,
    Admission,
}
#[derive(Debug, Clone, Serialize)]
pub struct Diagnostic {
    pub operation: Operation,
    pub stage: Stage,
    pub shared_auth_generation: u64,
    pub request_range: Option<(i64, i64)>,
    pub metadata: PrimaryGetMetadata,
    pub fetch_reason: Option<PrimaryGetReason>,
    pub retryable: bool,
}

/// Read-only MD fetch policy, not the shared GET or auth/ISSUANCE policy.
/// A guarded GET rejected at HTTP 499 headers or matching the qualified opaque
/// connect predicate supplied no usable snapshot. Use the existing MD availability
/// wait/backoff, then fetch again through the normal admission path.
pub(super) fn readonly_fetch_error(e: &PrimaryGetRejection, strict: Error) -> Error {
    let m = &e.metadata;
    let status_499_before_body = e.failure == PrimaryGetFailure::Integrity
        && e.reason == PrimaryGetReason::HttpStatus
        && m.http_status == Some(499)
        && !m.transport_complete
        && m.observed_body_bytes == 0
        && m.response_sha256.is_none();
    if e.failure == PrimaryGetFailure::Authentication {
        Error::AuthBinding
    } else if e.retryable() || status_499_before_body || e.opaque_connect_without_response() {
        Error::UpstreamUnavailable
    } else {
        strict
    }
}

fn emit(j: &Journal, tf: u32, diagnostic: Diagnostic, error: Error) -> Result<()> {
    j.emit_bounded(
        Event::UpstreamRejected,
        0,
        Details {
            timeframe_seconds: Some(tf),
            upstream: Some(diagnostic),
            reason: Some(error),
            ..Default::default()
        },
    )
}
pub(super) fn fetch(
    j: &Journal,
    operation: Operation,
    tf: u32,
    auth: u64,
    range: Option<(i64, i64)>,
    e: PrimaryGetRejection,
    strict: Error,
) -> Error {
    let error = readonly_fetch_error(&e, strict);
    emit(
        j,
        tf,
        Diagnostic {
            operation,
            stage: Stage::Fetch,
            shared_auth_generation: auth,
            request_range: range,
            metadata: e.metadata,
            fetch_reason: Some(e.reason),
            retryable: error.retryable(),
        },
        error,
    )
    .err()
    .unwrap_or(error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn md_http_499_policy_schedule_and_history_keep_strict_neighbors() {
        let j = Journal::new("md-http-499".into(), ShadowInstrument::Imoexf);
        for (operation, strict, range) in [
            (Operation::Schedule, Error::Calendar, None),
            (Operation::M10History, Error::Protocol, Some((1, 2))),
        ] {
            for (status, expected) in [
                (499, Error::UpstreamUnavailable),
                (401, Error::AuthBinding),
                (403, Error::AuthBinding),
                (404, strict),
                (498, strict),
                (501, strict),
            ] {
                let e = PrimaryGetRejection::http(
                    status,
                    &PrimaryGetMetadata {
                        declared_body_bytes: Some(47),
                        ..Default::default()
                    },
                )
                .unwrap();
                if status == 499 {
                    // This exception must not leak into authentication or
                    // other clients of the broker's shared GET classifier.
                    assert!(!e.retryable());
                }
                assert_eq!(fetch(&j, operation, 600, 1, range, e, strict), expected);
            }
        }
        let rows: Vec<_> = j
            .fixture_lines()
            .into_iter()
            .filter(|v| v["details"]["upstream"]["metadata"]["http_status"] == 499)
            .collect();
        assert_eq!(rows.len(), 2);
        for (row, op) in rows.iter().zip(["SCHEDULE", "M10_HISTORY"]) {
            let d = &row["details"]["upstream"];
            assert_eq!(row["event"], "UPSTREAM_REJECTED");
            assert_eq!(d["operation"], op);
            assert_eq!(d["stage"], "FETCH");
            assert_eq!(d["fetch_reason"], "HTTP_STATUS");
            assert_eq!(d["retryable"], true);
        }
    }

    #[test]
    fn md_http_499_policy_does_not_retry_body_or_admission_rejections() {
        let mut e = PrimaryGetRejection::http(499, &PrimaryGetMetadata::default()).unwrap();
        e.reason = PrimaryGetReason::BodyRead;
        assert_eq!(readonly_fetch_error(&e, Error::Protocol), Error::Protocol);
        e.reason = PrimaryGetReason::HttpStatus;
        e.metadata.observed_body_bytes = 1;
        assert_eq!(readonly_fetch_error(&e, Error::Protocol), Error::Protocol);
        e.metadata.observed_body_bytes = 0;
        e.metadata.transport_complete = true;
        assert_eq!(readonly_fetch_error(&e, Error::Protocol), Error::Protocol);
    }
}
pub(crate) fn admission(
    j: &Journal,
    operation: Operation,
    tf: u32,
    auth: u64,
    range: Option<(i64, i64)>,
    metadata: PrimaryGetMetadata,
    error: Error,
) -> Result<()> {
    emit(
        j,
        tf,
        Diagnostic {
            operation,
            stage: Stage::Admission,
            shared_auth_generation: auth,
            request_range: range,
            metadata,
            fetch_reason: None,
            retryable: false,
        },
        error,
    )
}
#[cfg(test)]
pub(super) fn fixture_failure(
    j: &Journal,
    operation: Operation,
    tf: u32,
    auth: u64,
    range: Option<(i64, i64)>,
    error: Error,
) -> Error {
    emit(
        j,
        tf,
        Diagnostic {
            operation,
            stage: Stage::Fetch,
            shared_auth_generation: auth,
            request_range: range,
            metadata: Default::default(),
            fetch_reason: None,
            retryable: error.retryable(),
        },
        error,
    )
    .err()
    .unwrap_or(error)
}
pub(super) fn schedule_metadata(e: &broker_finam::PrimaryScheduleSnapshotV1) -> PrimaryGetMetadata {
    PrimaryGetMetadata {
        requested_at_ms: Some(e.requested_at.timestamp_millis()),
        observed_at_ms: Some(e.received_at.timestamp_millis()),
        http_status: Some(e.status),
        transport_complete: e.transport_complete,
        declared_body_bytes: e.declared_body_bytes,
        observed_body_bytes: e.raw_body.len() as u64,
        response_sha256: Some(e.response_sha256.clone()),
        transport: None,
    }
}
pub(crate) fn history_metadata(
    e: &broker_finam::sparse_m10::ClosedM1SnapshotEvidenceV1,
) -> PrimaryGetMetadata {
    e.parts
        .first()
        .map(|p| PrimaryGetMetadata {
            requested_at_ms: Some(p.requested_at.timestamp_millis()),
            observed_at_ms: Some(p.received_at.timestamp_millis()),
            http_status: Some(p.status),
            transport_complete: p.transport_complete,
            declared_body_bytes: p.declared_body_bytes,
            observed_body_bytes: p.raw_body.len() as u64,
            response_sha256: Some(p.response_sha256.clone()),
            transport: None,
        })
        .unwrap_or_default()
}
