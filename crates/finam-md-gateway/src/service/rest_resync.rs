//! Bounded typed evidence at REST-resync rejecting branches, not raw errors.
use super::*;
use broker_finam::sparse_m10::{ClosedM1SnapshotError, ClosedM1SnapshotEvidenceV1};
use serde::Serialize;

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Stage {
    Fetch,
    Admission,
    Inventory,
}
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SnapshotReason {
    Identity,
    Range,
    Transport,
    Body,
    Freshness,
    Bar,
    Conflict,
    EmptyBucket,
    SelectionMismatch,
}
impl From<ClosedM1SnapshotError> for SnapshotReason {
    fn from(e: ClosedM1SnapshotError) -> Self {
        match e {
            ClosedM1SnapshotError::Identity => Self::Identity,
            ClosedM1SnapshotError::Range => Self::Range,
            ClosedM1SnapshotError::Transport => Self::Transport,
            ClosedM1SnapshotError::Body => Self::Body,
            ClosedM1SnapshotError::Freshness => Self::Freshness,
            ClosedM1SnapshotError::Bar => Self::Bar,
            ClosedM1SnapshotError::Conflict => Self::Conflict,
            ClosedM1SnapshotError::EmptyBucket => Self::EmptyBucket,
            ClosedM1SnapshotError::SelectionMismatch => Self::SelectionMismatch,
        }
    }
}
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Reason {
    Fetch(PrimaryGetReason),
    Snapshot(SnapshotReason),
    MissingPart,
    KnownM1Missing,
}
#[derive(Debug, Clone, Serialize)]
pub struct Diagnostic {
    pub stage: Stage,
    pub reason: Reason,
    pub fetch_failure: Option<PrimaryGetFailure>,
    pub instrument: ShadowInstrument,
    pub connection_generation: u64,
    pub auth_generation: u64,
    pub attempt_in_resync: u64,
    pub request_start_ms: i64,
    pub request_end_ms: i64,
    pub part_count: Option<usize>,
    pub metadata: PrimaryGetMetadata,
    pub retryable: bool,
}
impl Diagnostic {
    pub(super) fn snapshot(
        i: ShadowInstrument,
        gen: u64,
        auth: u64,
        attempt: u64,
        plan: &ClosedM1RequestPlan,
        e: &ClosedM1SnapshotEvidenceV1,
    ) -> Self {
        let metadata = e
            .parts
            .first()
            .map(|p| PrimaryGetMetadata {
                transport: None,
                requested_at_ms: Some(p.requested_at.timestamp_millis()),
                observed_at_ms: Some(p.received_at.timestamp_millis()),
                http_status: Some(p.status),
                transport_complete: p.transport_complete,
                declared_body_bytes: p.declared_body_bytes,
                observed_body_bytes: p.raw_body.len() as u64,
                response_sha256: p
                    .transport_complete
                    .then(|| crate::digest(p.raw_body.as_bytes())),
            })
            .unwrap_or_default();
        Self {
            stage: Stage::Admission,
            reason: Reason::MissingPart,
            fetch_failure: None,
            instrument: i,
            connection_generation: gen,
            auth_generation: auth,
            attempt_in_resync: attempt,
            request_start_ms: plan.start().timestamp_millis(),
            request_end_ms: plan.end().timestamp_millis(),
            part_count: Some(e.parts.len()),
            metadata,
            retryable: false,
        }
    }
    pub(super) fn inventory_missing(mut self) -> Self {
        self.stage = Stage::Inventory;
        self.reason = Reason::KnownM1Missing;
        self
    }
}
pub(super) fn reject(j: &Journal, diagnostic: Diagnostic, error: Error) -> Result<()> {
    j.emit_bounded(
        Event::RestResyncRejected,
        diagnostic.connection_generation,
        Details {
            auth_generation: Some(diagnostic.auth_generation),
            reason: Some(error),
            rest_resync: Some(diagnostic),
            ..Default::default()
        },
    )
}
pub(super) async fn fetch(
    a: &Upstream,
    i: ShadowInstrument,
    g: &crate::auth::Grant,
    plan: &ClosedM1RequestPlan,
    j: &Journal,
    gen: u64,
    attempt: u64,
) -> Result<ClosedM1SnapshotEvidenceV1> {
    let mut meta = PrimaryGetMetadata {
        requested_at_ms: Some(Utc::now().timestamp_millis()),
        ..Default::default()
    };
    let result = tokio::time::timeout(
        Duration::from_secs(5),
        a.history_diagnosed(i, &g.token, plan, &mut meta),
    )
    .await;
    let result = match result {
        Ok(r) => r,
        Err(_) => Err(PrimaryGetRejection::new(
            PrimaryGetFailure::Timeout,
            PrimaryGetReason::Deadline,
            &meta,
        )),
    };
    result.map_err(|r| {
        let error = if r.failure == PrimaryGetFailure::Authentication {
            Error::AuthBinding
        } else if r.retryable() || r.opaque_connect_without_response() {
            // Same WAIT/backoff as other external unavailability: pause the
            // existing data/subscription budget without refilling either.
            // A new connection still needs strict resync and fresh WS DATA.
            Error::UpstreamUnavailable
        } else {
            Error::Protocol
        };
        let diagnostic = Diagnostic {
            stage: Stage::Fetch,
            reason: Reason::Fetch(r.reason),
            fetch_failure: Some(r.failure),
            instrument: i,
            connection_generation: gen,
            auth_generation: g.generation,
            attempt_in_resync: attempt,
            request_start_ms: plan.start().timestamp_millis(),
            request_end_ms: plan.end().timestamp_millis(),
            part_count: None,
            metadata: r.metadata,
            retryable: error.retryable(),
        };
        match reject(j, diagnostic, error) {
            Ok(()) => error,
            Err(logging) => logging,
        }
    })
}
#[cfg(test)]
pub(super) fn admit(
    i: ShadowInstrument,
    e: ClosedM1SnapshotEvidenceV1,
    plan: &ClosedM1RequestPlan,
    j: &Journal,
    d: Diagnostic,
) -> Result<AdmittedClosedM1Snapshot> {
    admit_at(i, e, plan, j, d, Utc::now())
}
pub(super) fn admit_at(
    i: ShadowInstrument,
    e: ClosedM1SnapshotEvidenceV1,
    plan: &ClosedM1RequestPlan,
    j: &Journal,
    mut d: Diagnostic,
    now: DateTime<Utc>,
) -> Result<AdmittedClosedM1Snapshot> {
    if e.parts.is_empty() {
        reject(j, d, Error::Protocol)?;
        return Err(Error::Protocol);
    }
    AdmittedClosedM1Snapshot::admit_for(i, e, plan, now).map_err(|e| {
        d.reason = Reason::Snapshot(e.into());
        match reject(j, d, Error::Protocol) {
            Ok(()) => Error::Protocol,
            Err(logging) => logging,
        }
    })
}
