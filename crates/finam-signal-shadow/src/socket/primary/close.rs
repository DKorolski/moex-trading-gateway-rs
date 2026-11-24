//! Allowlisted Close metadata only. Provider reason text is never retained.
use super::*;
#[derive(Clone, Debug, serde::Serialize)]
pub struct CloseDiagnostic {
    pub kind: CloseKind,
    pub generation: u64,
    pub auth_generation: u64,
    pub instrument: broker_finam::ShadowInstrument,
    pub observed_at_ms: i64,
    pub code: Option<u16>,
    pub reason_len: usize,
    pub reason_sha256: String,
    pub subscription_key_sha256: Option<String>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub enum CloseKind {
    Frame,
    ProviderEvent,
}
impl<S> Driver<S> {
    pub(super) fn close_diagnostic(
        &self,
        kind: CloseKind,
        code: Option<u16>,
        reason: &str,
        at: i64,
    ) {
        let value = CloseDiagnostic {
            kind,
            generation: self.generation,
            auth_generation: self.auth_generation,
            instrument: self.instrument,
            observed_at_ms: at,
            code,
            reason_len: reason.len(),
            reason_sha256: crate::seed::digest(reason.as_bytes()),
            subscription_key_sha256: self.key.as_ref().map(|k| crate::seed::digest(k.as_bytes())),
        };
        let mut slot = self.slot.3.lock().unwrap_or_else(|e| e.into_inner());
        if slot.is_none() {
            *slot = Some(value);
        }
    }
}
