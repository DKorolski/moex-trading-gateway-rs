//! Explicit exceptional MOEX policy, not a weekday filter or a quiet timer.
use crate::{config::Config, Error, Result};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    PublicationVeto,
    Disconnect,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Window {
    pub from_ms: i64,
    pub to_ms: i64,
    pub action: Action,
    pub official_url: String,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    pub schema: String,
    pub dataset_id: String,
    pub revision: u64,
    pub valid_from_ms: i64,
    pub valid_until_ms: i64,
    pub windows: Vec<Window>,
}
impl Policy {
    pub fn load(c: &Config, now: i64) -> Result<Self> {
        let k = c.continuous.as_ref().ok_or(Error::Config)?;
        let raw = crate::config::private_file(&k.calendar_policy_file)?;
        let value =
            crate::protocol::strict::parse(std::str::from_utf8(&raw).map_err(|_| Error::Calendar)?)
                .map_err(|_| Error::Calendar)?;
        let p: Self = serde_json::from_value(value).map_err(|_| Error::Calendar)?;
        p.validate(&c.run_id, now)?;
        Ok(p)
    }
    pub fn validate(&self, dataset: &str, now: i64) -> Result<()> {
        if self.schema != "finam.md.continuous-calendar-veto.v1"
            || self.dataset_id != dataset
            || self.revision == 0
            || self.valid_from_ms > now
            || now >= self.valid_until_ms
            || self.valid_from_ms < 86400000
            || self.valid_until_ms - self.valid_from_ms > 366 * 86400000
            || self.windows.len() > 64
        {
            return Err(Error::Calendar);
        }
        for w in &self.windows {
            let url = reqwest_free_url(&w.official_url);
            if w.from_ms < 86400000
                || w.to_ms <= w.from_ms
                || w.to_ms - w.from_ms > 31 * 86400000
                || !url
            {
                return Err(Error::Calendar);
            }
        }
        Ok(())
    }
    pub fn disconnect(&self, now: i64) -> bool {
        self.windows
            .iter()
            .any(|w| w.action == Action::Disconnect && w.from_ms <= now && now < w.to_ms)
    }
    pub fn permits(&self, from: i64, to: i64) -> bool {
        from < to
            && !self
                .windows
                .iter()
                .any(|w| w.from_ms < to && from < w.to_ms)
    }
}
fn reqwest_free_url(s: &str) -> bool {
    ["https://www.moex.com/", "https://moex.com/"]
        .iter()
        .any(|p| s.starts_with(p))
        && s.len() <= 512
        && !s.bytes().any(|b| b.is_ascii_whitespace() || b < 32)
}
