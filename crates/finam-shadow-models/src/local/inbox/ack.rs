//! Durable ACK facts, not native admission. A pending/terminal fact is NEVER
//! a successful LIVE delivery. The caller owns the short native epoch fence.
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AckEpoch {
    pub generation: u64,
    pub revision: u64,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AckPoint {
    pub at_ms: i64,
    pub mono_ms: u64,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AckIntent {
    pub epoch: AckEpoch,
    pub started: AckPoint,
    pub deadline_ms: i64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AckStatus {
    Qualified,
    Late,
    ContinuityLost,
    Stopped,
    Clock,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AckOutcome {
    pub status: AckStatus,
    /// Actual ACK commit + exact readback completion, NOT its precommit guard.
    pub completed: AckPoint,
    pub observed_epoch: AckEpoch,
    pub continuity_proven: bool,
    pub stop_observed: bool,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AckRecord {
    pub intent: AckIntent,
    pub outcome: Option<AckOutcome>,
}
impl AckIntent {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.epoch.generation > 0
                && self.started.at_ms >= 0
                && self.deadline_ms > self.started.at_ms,
            "ACK intent epoch/window"
        );
        Ok(())
    }
}
impl AckOutcome {
    pub fn clocks_consistent(&self, intent: &AckIntent) -> bool {
        self.completed
            .mono_ms
            .checked_sub(intent.started.mono_ms)
            .is_some_and(|mono| {
                let wall = i128::from(self.completed.at_ms) - i128::from(intent.started.at_ms);
                wall >= 0 && (wall - i128::from(mono)).unsigned_abs() <= 100
            })
    }
    pub fn validate(&self, intent: &AckIntent) -> Result<()> {
        intent.validate()?;
        let clocks = self.clocks_consistent(intent);
        ensure!(
            match self.status {
                AckStatus::Qualified =>
                    clocks
                        && !self.stop_observed
                        && self.continuity_proven
                        && self.observed_epoch == intent.epoch
                        && self.completed.at_ms < intent.deadline_ms,
                AckStatus::Late => clocks && self.completed.at_ms >= intent.deadline_ms,
                AckStatus::ContinuityLost =>
                    !self.continuity_proven || self.observed_epoch != intent.epoch,
                AckStatus::Stopped => self.stop_observed,
                AckStatus::Clock => !clocks,
            },
            "ACK outcome/actual completion facts"
        );
        Ok(())
    }
}
impl AckRecord {
    pub fn validate(&self) -> Result<()> {
        self.intent.validate()?;
        if let Some(o) = &self.outcome {
            o.validate(&self.intent)?;
        }
        Ok(())
    }
    pub fn qualified(&self) -> bool {
        self.validate().is_ok()
            && self
                .outcome
                .as_ref()
                .is_some_and(|o| o.status == AckStatus::Qualified)
    }
}
