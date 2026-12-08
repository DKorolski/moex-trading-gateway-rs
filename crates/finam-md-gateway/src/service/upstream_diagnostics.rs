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
    let error = if e.failure == PrimaryGetFailure::Authentication {
        Error::AuthBinding
    } else if e.retryable() {
        Error::UpstreamUnavailable
    } else {
        strict
    };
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
