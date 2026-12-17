//! Safe closed-GET failure evidence. No URL, error text, headers or raw body.
use super::*;

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct PrimaryGetMetadata {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transport: Option<TransportDiagnostic>,
    pub requested_at_ms: Option<i64>,
    pub observed_at_ms: Option<i64>,
    pub http_status: Option<u16>,
    pub transport_complete: bool,
    pub declared_body_bytes: Option<u64>,
    pub observed_body_bytes: u64,
    /// Full received body only; never a partial-prefix hash labelled as full.
    pub response_sha256: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct TransportDiagnostic {
    pub is_timeout: bool,
    pub is_connect: bool,
    pub is_request: bool,
    pub is_body: bool,
    pub is_decode: bool,
    pub tls_error: bool,
    pub io: Vec<IoDiagnostic>,
    pub source_depth: u8,
    pub source_truncated: bool,
}
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct IoDiagnostic {
    pub kind: String,
    pub raw_os_error: Option<i32>,
}
impl TransportDiagnostic {
    pub fn capture(error: &reqwest::Error) -> Self {
        use std::error::Error as _;
        let mut source = error.source();
        let mut io = Vec::new();
        let mut depth = 0;
        // reqwest/hyper can nest multiple io::Error layers around rustls.
        // Follow their payloads, not just Error::source() (which can skip one).
        let mut tls_error = false;
        let mut security_source = error.source();
        for _ in 0..16 {
            let Some(e) = security_source else { break };
            tls_error |= e.is::<rustls::Error>();
            security_source = if let Some(io) = e.downcast_ref::<std::io::Error>() {
                io.get_ref()
                    .map(|inner| inner as &dyn std::error::Error)
                    .or_else(|| e.source())
            } else {
                e.source()
            };
        }
        while let Some(e) = source {
            if depth == 8 {
                break;
            }
            if let Some(e) = e.downcast_ref::<std::io::Error>() {
                io.push(IoDiagnostic {
                    kind: format!("{:?}", e.kind()),
                    raw_os_error: e.raw_os_error(),
                });
            }
            depth += 1;
            source = e.source();
        }
        Self {
            is_timeout: error.is_timeout(),
            is_connect: error.is_connect(),
            is_request: error.is_request(),
            is_body: error.is_body(),
            is_decode: error.is_decode(),
            tls_error,
            io,
            source_depth: depth,
            source_truncated: source.is_some() || security_source.is_some(),
        }
    }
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
    pub fn transport_diagnostic(error: &reqwest::Error) -> TransportDiagnostic {
        TransportDiagnostic::capture(error)
    }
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
    /// Opaque connection availability signature, not a diagnosis of TCP, DNS
    /// or TLS root cause. Callers must explicitly opt in to this predicate;
    /// it does not change the shared GET retry policy.
    pub fn opaque_connect_without_response(&self) -> bool {
        let m = &self.metadata;
        self.reason == PrimaryGetReason::UnknownTransport
            && self.failure == PrimaryGetFailure::Unavailable
            && m.http_status.is_none()
            && m.declared_body_bytes.is_none()
            && m.observed_body_bytes == 0
            && m.response_sha256.is_none()
            && !m.transport_complete
            && m.transport.as_ref().is_some_and(|t| {
                t.is_connect
                    && t.is_request
                    && !t.is_timeout
                    && !t.is_body
                    && !t.is_decode
                    && !t.tls_error
                    && !t.source_truncated
                    && matches!(t.io.as_slice(), [io] if io.kind == "Other" && io.raw_os_error.is_none())
            })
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
        let mut metadata = metadata.clone();
        metadata.transport = Some(TransportDiagnostic::capture(&error));
        let mut source = error.source();
        let mut temporary_socket = false;
        let mut depth = 0;
        while let Some(e) = source {
            if depth == 8 {
                temporary_socket = false;
                break;
            }
            depth += 1;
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
        Self::new(failure, reason, &metadata)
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
    pub async fn fetch_schedule_primary_diagnosed(
        &self,
        token: &AccessToken,
        attempts: &AtomicU64,
        meta: &mut PrimaryGetMetadata,
    ) -> Result<PrimaryScheduleSnapshotV1, PrimaryGetRejection> {
        let requested_at = Utc::now();
        *meta = PrimaryGetMetadata {
            requested_at_ms: Some(requested_at.timestamp_millis()),
            ..Default::default()
        };
        if token.is_empty() {
            return Err(PrimaryGetRejection::new(
                PrimaryGetFailure::Authentication,
                PrimaryGetReason::MissingToken,
                meta,
            ));
        }
        let url = self
            .render_and_validate(&Stage8bP1fO2GetRouteV1::AssetSchedule)
            .map_err(|_| {
                PrimaryGetRejection::new(
                    PrimaryGetFailure::Integrity,
                    PrimaryGetReason::Route,
                    meta,
                )
            })?;
        let raw_body = complete_diagnosed(
            self.http.get(url).bearer_auth(token.as_str()),
            attempts,
            65536,
            meta,
        )
        .await?;
        let received_at = Utc::now();
        if received_at < requested_at {
            return Err(PrimaryGetRejection::new(
                PrimaryGetFailure::Integrity,
                PrimaryGetReason::Clock,
                meta,
            ));
        }
        Ok(PrimaryScheduleSnapshotV1 {
            endpoint: format!(
                "{STAGE8B_P1F_O2_FINAM_BASE_URL}/v1/assets/{}/schedule",
                self.venue_symbol
            ),
            symbol: self.venue_symbol.clone(),
            requested_at,
            received_at,
            status: 200,
            transport_complete: true,
            declared_body_bytes: meta.declared_body_bytes,
            response_sha256: meta.response_sha256.clone().expect("full body"),
            raw_body,
        })
    }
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
