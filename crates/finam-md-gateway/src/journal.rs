//! One compact JSON line per transition. No free-text/provider/error/token fields.
use crate::{Error, Result};
use broker_finam::ShadowInstrument;
use serde::Serialize;
use std::{
    io::Write,
    sync::atomic::{AtomicU64, Ordering},
    time::Instant,
};
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Event {
    Start,
    RedisConnected,
    CheckpointLoaded,
    AuthReady,
    WsConnecting,
    WsConnected,
    Handshake,
    SubscribeSent,
    BarsSubscriptionBound,
    BarsReceived,
    ResyncStarted,
    ResyncCompleted,
    Ready,
    BarPublished,
    DuplicateSuppressed,
    RevisionObserved,
    TransportLost,
    Backoff,
    Heartbeat,
    Stopped,
    SecurityHold,
    SourceHold,
    CalendarReady,
    SessionStarted,
    M10Published,
    M10EmptyConfirmed,
    EodAccounted,
    M10Recovering,
    LateBarObserved,
    EodInventoryConflict,
    TransportObserving,
    CandidateDiverged,
    ProtocolRejected,
    ProtocolControl,
    RestResyncRejected,
    PublicationVeto,
    AvailabilityState,
    UpstreamRejected,
    WsTransportRejected,
}
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CandidateStage {
    InventoryReread,
    CoverageReread,
    RestMissingKnown,
}
#[derive(Default, Serialize)]
pub struct Details {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ws_transport: Option<crate::service::ws_diagnostics::Diagnostic>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upstream: Option<crate::service::upstream_diagnostics::Diagnostic>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub availability: Option<crate::availability::Observation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shared_auth_generation: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rest_resync: Option<crate::service::rest_resync::Diagnostic>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub candidate_stage: Option<CandidateStage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protocol: Option<crate::protocol::Diagnostic>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub full_day_attested: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub confirmed_at_ms: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeframe_seconds: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub empty_slots: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_start_ms: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<Error>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auth_generation: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at_ms: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_open_ms: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_open_ms: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor_open_ms: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub received_at_ms: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rows: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delay_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub history_snapshot_rows: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fresh_bar_observed: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finalized_at_ms: Option<i64>,
}
pub struct Journal {
    run: String,
    instrument: ShadowInstrument,
    seq: AtomicU64,
    start: Instant,
    pid: u32,
    candidate_diagnostics: AtomicU64,
    protocol_rejections: AtomicU64,
    protocol_controls: AtomicU64,
    veto_diagnostics: AtomicU64,
    rest_transient_diagnostics: AtomicU64,
    rest_terminal_diagnostics: AtomicU64,
    ws_transient_diagnostics: AtomicU64,
    ws_terminal_diagnostics: AtomicU64,
    runtime: Option<std::sync::Arc<crate::continuous::Runtime>>,
    #[cfg(test)]
    lines: std::sync::Mutex<Vec<serde_json::Value>>,
}
impl Journal {
    pub fn new(run: String, instrument: ShadowInstrument) -> Self {
        Self {
            run,
            instrument,
            seq: AtomicU64::new(0),
            start: Instant::now(),
            pid: std::process::id(),
            candidate_diagnostics: AtomicU64::new(0),
            protocol_rejections: AtomicU64::new(0),
            protocol_controls: AtomicU64::new(0),
            veto_diagnostics: AtomicU64::new(0),
            rest_transient_diagnostics: AtomicU64::new(0),
            rest_terminal_diagnostics: AtomicU64::new(0),
            ws_transient_diagnostics: AtomicU64::new(0),
            ws_terminal_diagnostics: AtomicU64::new(0),
            runtime: None,
            #[cfg(test)]
            lines: std::sync::Mutex::new(Vec::new()),
        }
    }
    pub(crate) fn continuous(
        run: String,
        instrument: ShadowInstrument,
        runtime: std::sync::Arc<crate::continuous::Runtime>,
    ) -> Self {
        let mut j = Self::new(run, instrument);
        j.runtime = Some(runtime);
        j
    }
    pub(crate) fn runtime(&self) -> Option<&std::sync::Arc<crate::continuous::Runtime>> {
        self.runtime.as_ref()
    }
    pub(crate) fn permits(&self, tf: u32, from: i64, to: i64) -> Result<bool> {
        self.runtime
            .as_ref()
            .map_or(Ok(true), |r| r.permits(self.instrument, tf, from, to))
    }
    pub fn line(&self, event: Event, generation: u64, details: Details) -> Result<Vec<u8>> {
        let seq = self
            .seq
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |s| s.checked_add(1))
            .map_err(|_| Error::LogWrite)?
            + 1;
        let mut b=serde_json::to_vec(&serde_json::json!({"schema":"finam.md.lifecycle.v1","run_id":self.run,"instance_id":self.runtime.as_ref().map(|r|r.instance()),"instrument":self.instrument,"pid":self.pid,"sequence":seq,
    "at_ms":chrono::Utc::now().timestamp_millis(),"elapsed_ms":self.start.elapsed().as_millis(),"connection_generation":generation,"event":event,"details":details,
    "timeframe_seconds":details.timeframe_seconds.unwrap_or(60),"models_attached":false,"orders":false})).map_err(|_|Error::LogWrite)?;
        b.push(b'\n');
        Ok(b)
    }
    pub fn emit(&self, event: Event, generation: u64, details: Details) -> Result<()> {
        if let Some(r) = &self.runtime {
            r.record(self.instrument, event, generation, &details)?;
        }
        let mut out = std::io::stdout().lock();
        let b = self.line(event, generation, details)?;
        out.write_all(&b)
            .and_then(|_| out.flush())
            .map_err(|_| Error::LogWrite)?;
        #[cfg(test)]
        self.lines
            .lock()
            .unwrap()
            .push(serde_json::from_slice(&b).unwrap());
        Ok(())
    }
    /// At most 16 lines per class (candidate/rejection/control), instrument/process.
    /// Repeated recoverable controls cannot exhaust rejecting-branch diagnostics.
    /// Suppression allocates no sequence number and does not alter retry policy.
    pub fn emit_bounded(&self, event: Event, generation: u64, details: Details) -> Result<()> {
        let budget = if event == Event::WsTransportRejected {
            if details.ws_transport.as_ref().is_some_and(|d| d.retryable) {
                &self.ws_transient_diagnostics
            } else {
                &self.ws_terminal_diagnostics
            }
        } else if event == Event::RestResyncRejected || event == Event::UpstreamRejected {
            if details.rest_resync.as_ref().is_some_and(|d| d.retryable)
                || details.upstream.as_ref().is_some_and(|d| d.retryable)
            {
                &self.rest_transient_diagnostics
            } else {
                &self.rest_terminal_diagnostics
            }
        } else if event == Event::CandidateDiverged {
            &self.candidate_diagnostics
        } else if event == Event::ProtocolControl {
            &self.protocol_controls
        } else if event == Event::PublicationVeto {
            &self.veto_diagnostics
        } else {
            &self.protocol_rejections
        };
        if budget
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| {
                (n < 16).then_some(n + 1)
            })
            .is_ok()
        {
            self.emit(event, generation, details)?;
        } else if let Some(r) = &self.runtime {
            r.record(self.instrument, event, generation, &details)?;
        }
        Ok(())
    }
    #[cfg(test)]
    pub(crate) fn fixture_lines(&self) -> Vec<serde_json::Value> {
        self.lines.lock().unwrap().clone()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compact_typed_causal_lines() {
        let j = Journal::new("fixture-only".into(), ShadowInstrument::Imoexf);
        for (n, e) in [
            Event::Start,
            Event::AuthReady,
            Event::WsConnected,
            Event::SubscribeSent,
            Event::BarsSubscriptionBound,
            Event::BarsReceived,
            Event::TransportLost,
            Event::Backoff,
        ]
        .into_iter()
        .enumerate()
        {
            let b = j.line(e, 1, Details::default()).unwrap();
            assert_eq!(b.iter().filter(|&&x| x == b'\n').count(), 1);
            let v: serde_json::Value = serde_json::from_slice(&b).unwrap();
            assert_eq!(v["sequence"], n + 1);
            assert_eq!(v["orders"], false);
            assert!(v.get("token").is_none());
        }
    }
    #[test]
    fn diagnostics_have_independent_fixed_caps_without_sequence_gaps() {
        let j = Journal::new("x".repeat(80), ShadowInstrument::Imoexf);
        for event in [
            Event::CandidateDiverged,
            Event::ProtocolControl,
            Event::ProtocolRejected,
        ] {
            for _ in 0..100 {
                j.emit_bounded(
                    event,
                    u64::MAX,
                    Details {
                        timeframe_seconds: Some(600),
                        candidate_stage: Some(CandidateStage::RestMissingKnown),
                        auth_generation: Some(u64::MAX),
                        last_open_ms: Some(i64::MAX),
                        rows: Some(usize::MAX),
                        protocol: Some(crate::protocol::Diagnostic::new(
                            crate::protocol::Stage::Identity,
                            crate::protocol::Reason::ForeignBinding,
                            crate::protocol::FrameKind::Text,
                            262144,
                            Error::Protocol,
                        )),
                        ..Default::default()
                    },
                )
                .unwrap();
            }
        }
        let rows = j.fixture_lines();
        assert_eq!(rows.len(), 48);
        for (index, row) in rows.iter().enumerate() {
            assert_eq!(row["sequence"], index + 1);
            assert!(serde_json::to_vec(row).unwrap().len() < 1024);
        }
        j.emit(Event::Stopped, 1, Details::default()).unwrap();
        assert_eq!(j.fixture_lines().last().unwrap()["sequence"], 49);
    }
}
