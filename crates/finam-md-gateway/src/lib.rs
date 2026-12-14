//! Independent MD-only M1/M10 source. No model, paper runtime, orders or deployment.
pub mod auth;
mod availability;
pub mod config;
pub mod continuous;
pub mod journal;
pub mod m10;
pub mod protocol;
pub mod publication;
mod recovery;
pub mod service;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Error {
    Config,
    InputFile,
    Clock,
    AuthUnavailable,
    /// External availability with no admissible response; never a data/security rejection.
    UpstreamUnavailable,
    AuthBinding,
    AuthLifetime,
    /// A shared auth quarantine reached its absolute budget without revalidation.
    AuthRecoveryExhausted,
    Connect,
    Read,
    Send,
    Closed,
    Heartbeat,
    SubscribeTimeout,
    Protocol,
    Backpressure,
    RedisUnavailable,
    CanonicalIntegrity,
    Numeric,
    Range,
    RecoveryExhausted,
    LogWrite,
    Stopped,
    Calendar,
    CalendarVeto,
    LifecycleHold,
    Capacity,
    InventoryChanged,
    ProjectionChanged,
    /// Unpublished candidate inputs diverged; never used for retained corruption.
    CandidateInputsChanged,
}
impl Error {
    pub fn retryable(self) -> bool {
        matches!(
            self,
            Self::AuthUnavailable
                | Self::UpstreamUnavailable
                | Self::Connect
                | Self::Read
                | Self::Send
                | Self::Closed
                | Self::Heartbeat
                | Self::SubscribeTimeout
                | Self::Backpressure
                | Self::RedisUnavailable
                | Self::InventoryChanged
                | Self::ProjectionChanged
                | Self::CandidateInputsChanged
        )
    }
}
pub type Result<T> = std::result::Result<T, Error>;
pub fn digest(b: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(b))
}
