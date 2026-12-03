//! Safe closed-GET failure evidence. No URL, error text, headers or raw body.
use super::*;

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct PrimaryGetMetadata {
    pub requested_at_ms: Option<i64>,
    pub observed_at_ms: Option<i64>,
    pub http_status: Option<u16>,
    pub transport_complete: bool,
    pub declared_body_bytes: Option<u64>,
    pub observed_body_bytes: u64,
    /// Full received body only; never a partial-prefix hash labelled as full.
    pub response_sha256: Option<String>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PrimaryGetReason {
    MissingToken,
    RequestPreflight,
    RequestParts,
    Route,
    Clock,
    Timeout,
    Connect,
    UnknownTransport,
    BodyRead,
    HttpStatus,
    BodyLimit,
    BodyLength,
    BodyDecode,
    Deadline,
}
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct PrimaryGetRejection {
    pub failure: PrimaryGetFailure,
    pub reason: PrimaryGetReason,
    pub metadata: PrimaryGetMetadata,
}
impl PrimaryGetRejection {
    pub fn new(
        failure: PrimaryGetFailure,
        reason: PrimaryGetReason,
        metadata: &PrimaryGetMetadata,
    ) -> Self {
        let mut metadata = metadata.clone();
        metadata.observed_at_ms = Some(Utc::now().timestamp_millis());
        Self {
            failure,
            reason,
            metadata,
        }
    }
    /// Exact allowlist, not retry of all Integrity/Unknown/Protocol errors.
    pub fn retryable(&self) -> bool {
        matches!(
            self.reason,
            PrimaryGetReason::Timeout | PrimaryGetReason::Connect | PrimaryGetReason::Deadline
        ) && self.metadata.http_status.is_none()
            || self.reason == PrimaryGetReason::HttpStatus
                && matches!(
                    self.metadata.http_status,
                    Some(408 | 429 | 500 | 502 | 503 | 504)
                )
    }
    pub fn http(code: u16, metadata: &PrimaryGetMetadata) -> Option<Self> {
        let mut metadata = metadata.clone();
        metadata.http_status = Some(code);
        status(code)
            .err()
            .map(|failure| Self::new(failure, PrimaryGetReason::HttpStatus, &metadata))
    }
    /// Only a positively identified socket-connect failure is transient. TLS,
    /// certificate/DNS/other errors not proven temporary remain unknown/closed.
    pub fn transport(error: reqwest::Error, body: bool, metadata: &PrimaryGetMetadata) -> Self {
        use std::error::Error as _;
        let failure = super::transport_kind(&error);
        let mut source = error.source();
        let mut temporary_socket = false;
        while let Some(e) = source {
            if let Some(io) = e.downcast_ref::<std::io::Error>() {
                temporary_socket |= matches!(
                    io.kind(),
                    std::io::ErrorKind::ConnectionRefused
                        | std::io::ErrorKind::ConnectionReset
                        | std::io::ErrorKind::ConnectionAborted
                        | std::io::ErrorKind::TimedOut
                        | std::io::ErrorKind::NotConnected
                );
            }
            source = e.source();
        }
        let reason = if body {
            PrimaryGetReason::BodyRead
        } else if error.is_timeout() {
            PrimaryGetReason::Timeout
        } else if error.is_connect() && temporary_socket {
            PrimaryGetReason::Connect
        } else {
            PrimaryGetReason::UnknownTransport
        };
        Self::new(failure, reason, metadata)
    }
}

#[cfg(test)]
mod tests;

async fn complete_diagnosed(
    request: reqwest::RequestBuilder,
    attempts: &AtomicU64,
    limit: usize,
    meta: &mut PrimaryGetMetadata,
) -> Result<String, PrimaryGetRejection> {
    attempts.fetch_add(1, Ordering::SeqCst);
    let mut response = request
        .send()
        .await
        .map_err(|e| PrimaryGetRejection::transport(e, false, meta))?;
    meta.http_status = Some(response.status().as_u16());
    meta.declared_body_bytes = response.content_length();
    if let Some(e) = PrimaryGetRejection::http(response.status().as_u16(), meta) {
        return Err(e);
    }
    let reject = |reason, meta: &PrimaryGetMetadata| {
        PrimaryGetRejection::new(PrimaryGetFailure::Integrity, reason, meta)
    };
    let mut body = CompletedBody::new(200, meta.declared_body_bytes, limit)
        .map_err(|_| reject(PrimaryGetReason::BodyLimit, meta))?;
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| PrimaryGetRejection::transport(e, true, meta))?
    {
        meta.observed_body_bytes = meta.observed_body_bytes.saturating_add(chunk.len() as u64);
        body.push(&chunk).map_err(|e| {
            reject(
                if matches!(e, Stage8bP1fO2GetErrorV1::ResponseTooLarge) {
                    PrimaryGetReason::BodyLimit
                } else {
                    PrimaryGetReason::BodyLength
                },
                meta,
            )
        })?;
    }
    meta.transport_complete = true;
    meta.response_sha256 = Some(lower_hex(&Sha256::digest(&body.bytes)));
    let raw = body.finish().map_err(|e| {
        reject(
            if matches!(e, Stage8bP1fO2GetErrorV1::Decode) {
                PrimaryGetReason::BodyDecode
            } else {
                PrimaryGetReason::BodyLength
            },
            meta,
        )
    })?;
    meta.observed_at_ms = Some(Utc::now().timestamp_millis());
    Ok(raw)
}

impl Stage8bP1fO2GetOnlyClientV1 {
    /// Same fixed-origin guarded single GET. Mutable safe metadata survives an
    /// outer deadline/cancellation; no raw evidence/secret enters diagnostics.
    pub async fn fetch_closed_m1_primary_diagnosed(
        &self,
        token: &AccessToken,
        plan: &ClosedM1RequestPlan,
        attempts: &AtomicU64,
        meta: &mut PrimaryGetMetadata,
    ) -> Result<ClosedM1SnapshotEvidenceV1, PrimaryGetRejection> {
        *meta = PrimaryGetMetadata {
            requested_at_ms: Some(Utc::now().timestamp_millis()),
            ..Default::default()
        };
        let reject = |reason, meta: &PrimaryGetMetadata| {
            PrimaryGetRejection::new(PrimaryGetFailure::Integrity, reason, meta)
        };
        if token.is_empty() {
            return Err(PrimaryGetRejection::new(
                PrimaryGetFailure::Authentication,
                PrimaryGetReason::MissingToken,
                meta,
            ));
        }
        plan.preflight(Utc::now())
            .map_err(|_| reject(PrimaryGetReason::RequestPreflight, meta))?;
        let ranges: Vec<_> = plan.ranges().collect();
        if ranges.len() != 1 {
            return Err(reject(PrimaryGetReason::RequestParts, meta));
        }
        let (start, end) = ranges[0];
        let url = self
            .render_and_validate(&Stage8bP1fO2GetRouteV1::Bars {
                start_time: start.to_rfc3339_opts(SecondsFormat::Secs, true),
                end_time: end.to_rfc3339_opts(SecondsFormat::Secs, true),
            })
            .map_err(|_| reject(PrimaryGetReason::Route, meta))?;
        let requested_at = Utc::now();
        meta.requested_at_ms = Some(requested_at.timestamp_millis());
        plan.preflight(requested_at)
            .map_err(|_| reject(PrimaryGetReason::RequestPreflight, meta))?;
        let raw_body = complete_diagnosed(
            self.http.get(url).bearer_auth(token.as_str()),
            attempts,
            SNAPSHOT_MAX_BODY_BYTES,
            meta,
        )
        .await?;
        let received_at = Utc::now();
        if received_at < requested_at {
            return Err(reject(PrimaryGetReason::Clock, meta));
        }
        Ok(ClosedM1SnapshotEvidenceV1 {
            policy: OBSERVED_M1_POLICY_V1.into(),
            start,
            end,
            parts: vec![ClosedM1RestPartV1 {
                method: "GET".into(),
                endpoint: format!(
                    "{STAGE8B_P1F_O2_FINAM_BASE_URL}/v1/instruments/{}/bars",
                    self.venue_symbol
                ),
                symbol: self.venue_symbol.clone(),
                timeframe: STAGE8B_P1F_O2_BARS_TIMEFRAME.into(),
                start,
                end,
                requested_at,
                received_at,
                status: 200,
                transport_complete: true,
                declared_body_bytes: meta.declared_body_bytes,
                response_sha256: meta.response_sha256.clone().expect("completed body hash"),
                raw_body,
            }],
        })
    }
}
