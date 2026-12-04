//! Exact operator inputs, not credentials in argv/logs or inferred calendars.
use crate::{digest, journal::Identity};
use anyhow::{ensure, Result};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::{
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub schema: String,
    pub identity: Identity,
    pub redis_secret_file: PathBuf,
    pub state_file: PathBuf,
    pub first_model_day: NaiveDate,
    pub expected_sessions: Vec<NaiveDate>,
    pub calendar_sha256: String,
    pub poll_ms: u64,
    pub max_db_bytes: u64,
}
pub fn private(path: &Path, limit: u64) -> Result<Vec<u8>> {
    ensure!(path.is_absolute(), "absolute private input required");
    let m = std::fs::symlink_metadata(path)?;
    ensure!(
        m.is_file()
            && !m.file_type().is_symlink()
            && m.nlink() == 1
            && m.uid() == unsafe { libc::geteuid() }
            && m.mode() & 0o777 == 0o600
            && m.len() <= limit,
        "private owner600 input required"
    );
    Ok(std::fs::read(path)?)
}
impl Config {
    pub fn load(path: &Path) -> Result<Self> {
        let raw = private(path, 65536)?;
        let v = crate::strict::parse(std::str::from_utf8(&raw)?)
            .map_err(|_| anyhow::anyhow!("duplicate/malformed config"))?;
        let c: Self = serde_json::from_value(v)?;
        c.validate()?;
        Ok(c)
    }
    pub fn validate(&self) -> Result<()> {
        self.identity.binding.validate()?;
        ensure!(
            self.schema == "finam.imoexf.reference-consumer.v1"
                && self.redis_secret_file.is_absolute()
                && self.state_file.is_absolute(),
            "config scope/paths"
        );
        ensure!(
            (1000..=10000).contains(&self.poll_ms)
                && (16 * 1024 * 1024..=1024 * 1024 * 1024).contains(&self.max_db_bytes),
            "bounded polling/capacity"
        );
        ensure!(
            (3..=128).contains(&self.expected_sessions.len())
                && self.expected_sessions.windows(2).all(|w| w[0] < w[1])
                && self.expected_sessions.contains(&self.first_model_day),
            "approved session calendar required"
        );
        ensure!(
            digest(&serde_json::to_vec(&self.expected_sessions)?) == self.calendar_sha256,
            "calendar pin"
        );
        Ok(())
    }
    pub fn redis_url(&self) -> Result<String> {
        let raw = private(&self.redis_secret_file, 4096)?;
        let url = std::str::from_utf8(&raw)?.trim().to_owned();
        let info = redis::Client::open(url.as_str())?
            .get_connection_info()
            .clone();
        ensure!(
            info.redis
                .username
                .as_ref()
                .is_some_and(|u| !u.is_empty() && u != "default")
                && info.redis.password.as_ref().is_some_and(|p| !p.is_empty()),
            "dedicated read-only Redis identity required"
        );
        Ok(url)
    }
}
