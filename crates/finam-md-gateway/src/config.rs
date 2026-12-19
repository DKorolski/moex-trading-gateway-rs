use crate::{Error, Result};
use broker_finam::ShadowInstrument;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const RIH7_DATASET: &str = "continuous-rih7-v1";

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub schema_version: u32,
    pub run_id: String,
    pub account_id: String,
    pub secret_file: PathBuf,
    pub redis_url: String,
    pub instruments: Vec<ShadowInstrument>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_for_seconds: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continuous: Option<Continuous>,
    pub bootstrap_minutes: u32,
    /// Independent source projection only. Never attaches a model.
    #[serde(default)]
    pub m10: bool,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Continuous {
    pub mode: ContinuousMode,
    /// Opt in only after the ISSUANCE transport recovery slice is qualified.
    #[serde(default, skip_serializing_if = "is_false")]
    pub auth_opaque_connect_recovery: bool,
    pub state_dir: PathBuf,
    pub calendar_policy_file: PathBuf,
    pub retention: Retention,
    pub capacity: Capacity,
}
fn is_false(value: &bool) -> bool {
    !*value
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ContinuousMode {
    Continuous,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Retention {
    pub m1_days: u32,
    pub m10_days: u32,
    pub archive_days: u32,
}
/// Explicit engineering limits, not strategy parameters or automatic trim.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Capacity {
    pub redis_maxmemory_bytes: u64,
    pub min_free_disk_bytes: u64,
    pub archive_max_bytes: u64,
    pub max_m1_rows: usize,
    pub max_m10_rows: usize,
    pub max_session_rows: usize,
}
impl Config {
    pub fn parse(b: &[u8]) -> Result<Self> {
        if b.len() > 16384 {
            return Err(Error::Config);
        }
        let c: Self = serde_json::from_slice(b).map_err(|_| Error::Config)?;
        c.validate()?;
        Ok(c)
    }
    pub fn validate(&self) -> Result<()> {
        let safe = |s: &str| {
            !s.is_empty()
                && s.len() <= 80
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        };
        let info = redis::Client::open(self.redis_url.as_str())
            .map_err(|_| Error::Config)?
            .get_connection_info()
            .clone();
        let local = match info.addr {
            redis::ConnectionAddr::Tcp(ref h, _) => {
                matches!(h.as_str(), "127.0.0.1" | "localhost" | "::1")
            }
            _ => false,
        };
        let lifecycle = match (&self.continuous, self.run_for_seconds, self.schema_version) {
            (None, Some(seconds), 1) => (1..=86400).contains(&seconds),
            (Some(k), None, 2) => {
                k.state_dir.is_absolute()
                    && k.calendar_policy_file.is_absolute()
                    && !k
                        .state_dir
                        .components()
                        .any(|p| p == std::path::Component::ParentDir)
                    && k.retention.m1_days > 0
                    && k.retention.m1_days <= k.retention.m10_days
                    && k.retention.m10_days <= k.retention.archive_days
                    && k.retention.archive_days <= 365
                    && k.capacity.redis_maxmemory_bytes >= 16 * 1024 * 1024
                    && k.capacity.min_free_disk_bytes >= 1024 * 1024
                    && k.capacity.archive_max_bytes >= 1024 * 1024
                    && (1440..=2_000_000).contains(&k.capacity.max_m1_rows)
                    && (144..=100_000).contains(&k.capacity.max_m10_rows)
                    && (4..=2048).contains(&k.capacity.max_session_rows)
                    && self.m10
                    && info.redis.db == 15
            }
            _ => false,
        };
        let rih7 = self.instruments.contains(&ShadowInstrument::Rih7);
        if (self.run_id == RIH7_DATASET) != rih7
            || rih7
                && (self.instruments != [ShadowInstrument::Rih7]
                    || self.continuous.is_none()
                    || !matches!(info.addr, redis::ConnectionAddr::Tcp(_, port) if !matches!(port, 0 | 6379 | 6397)))
        {
            return Err(Error::Config);
        }
        if !lifecycle
            || !safe(&self.run_id)
            || !safe(&self.account_id)
            || !self.secret_file.is_absolute()
            || !local
            || !(1..=15).contains(&info.redis.db)
            || !(1..=1440).contains(&self.bootstrap_minutes)
            || self.instruments.is_empty()
            || self.instruments.len() > 3
            || self
                .instruments
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len()
                != self.instruments.len()
        {
            return Err(Error::Config);
        }
        Ok(())
    }
    pub fn prefix(&self) -> String {
        format!("finam_md_v1:{}", self.run_id)
    }
    /// Passwords, secret paths and deployment resource tunings never enter this
    /// dataset binding. State path prevents a second independent lock domain.
    pub(crate) fn dataset_binding(&self) -> Result<String> {
        let k = self.continuous.as_ref().ok_or(Error::Config)?;
        let client = redis::Client::open(self.redis_url.as_str()).map_err(|_| Error::Config)?;
        let info = client.get_connection_info();
        let port = match info.addr {
            redis::ConnectionAddr::Tcp(_, port) => port,
            _ => return Err(Error::Config),
        };
        Ok(crate::digest(
            &serde_json::to_vec(&serde_json::json!({
                "schema":"finam.md.dataset-binding.v1", "dataset":self.run_id,
                "account_sha256":crate::digest(self.account_id.as_bytes()),
                "port":port,"db":info.redis.db,"instruments":self.instruments,
                "state_dir":k.state_dir,"canonical":"m1-v2/m10-v2/session-v1/frontier-v1"
            }))
            .map_err(|_| Error::Config)?,
        ))
    }
}
/// Explicit protected private file, never environment discovery or symlink.
pub fn private_file(path: &Path) -> Result<Vec<u8>> {
    use std::io::Read;
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
    let uid = unsafe { libc::geteuid() };
    for p in path.ancestors() {
        let s = p.symlink_metadata().map_err(|_| Error::InputFile)?;
        if s.file_type().is_symlink()
            || s.permissions().mode() & 0o022 != 0
            || (s.uid() != 0 && s.uid() != uid)
        {
            return Err(Error::InputFile);
        }
    }
    let mut f = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .map_err(|_| Error::InputFile)?;
    let s = f.metadata().map_err(|_| Error::InputFile)?;
    if !s.is_file()
        || s.permissions().mode() & 0o777 != 0o600
        || s.uid() != uid
        || s.nlink() != 1
        || s.len() > 16384
    {
        return Err(Error::InputFile);
    }
    let mut b = Vec::new();
    (&mut f)
        .take(16385)
        .read_to_end(&mut b)
        .map_err(|_| Error::InputFile)?;
    let after = f.metadata().map_err(|_| Error::InputFile)?;
    let named = path.symlink_metadata().map_err(|_| Error::InputFile)?;
    if b.len() as u64 != s.len()
        || after.ino() != s.ino()
        || after.ctime() != s.ctime()
        || after.ctime_nsec() != s.ctime_nsec()
        || named.ino() != s.ino()
        || named.dev() != s.dev()
    {
        return Err(Error::InputFile);
    }
    Ok(b)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn value() -> serde_json::Value {
        serde_json::json!({"schema_version":1,"run_id":"fixture","account_id":"fixture-selected","secret_file":"/fixture/secret","redis_url":"redis://127.0.0.1:6379/15","instruments":["imoexf","usdrubf","riz6"],"run_for_seconds":60,"bootstrap_minutes":30})
    }
    #[test]
    fn configuration_has_no_model_or_session_start() {
        let c = Config::parse(&serde_json::to_vec(&value()).unwrap()).unwrap();
        assert_eq!(c.instruments.len(), 3);
        assert_eq!(c.prefix(), "finam_md_v1:fixture");
    }
    #[test]
    fn rih7_requires_its_own_continuous_dataset_and_redis() {
        use serde_json::json;
        let mut v = value();
        let parse = |v: &serde_json::Value| Config::parse(&serde_json::to_vec(v).unwrap());
        v["instruments"] = json!(["rih7"]);
        assert!(parse(&v).is_err());
        v["run_id"] = json!(RIH7_DATASET);
        assert!(parse(&v).is_err());
        v.as_object_mut().unwrap().remove("run_for_seconds");
        v["schema_version"] = json!(2);
        v["m10"] = json!(true);
        v["continuous"] = json!({
            "mode":"continuous", "state_dir":"/fixtures/state", "calendar_policy_file":"/fixtures/calendar",
            "retention":{"m1_days":7,"m10_days":32,"archive_days":90},
            "capacity":{"redis_maxmemory_bytes":16777216,"min_free_disk_bytes":1048576,
                "archive_max_bytes":1048576,"max_m1_rows":1440,"max_m10_rows":144,"max_session_rows":4}
        });
        for port in [6379, 6397] {
            v["redis_url"] = json!(format!("redis://127.0.0.1:{port}/15"));
            assert!(parse(&v).is_err());
        }
        v["redis_url"] = json!("redis://127.0.0.1:6498/15");
        let c = parse(&v).unwrap();
        assert_eq!(c.prefix(), "finam_md_v1:continuous-rih7-v1");
        for instruments in [json!(["riz6"]), json!(["rih7", "riz6"])] {
            v["instruments"] = instruments;
            assert!(parse(&v).is_err());
        }
        v["instruments"] = json!(["rih7"]);
        v["run_id"] = json!("continuous-v1");
        assert!(parse(&v).is_err());
    }
    #[test]
    fn closed_namespace_and_explicit_source() {
        for (k, v) in [
            ("redis_url", serde_json::json!("redis://127.0.0.1:6379/0")),
            ("redis_url", serde_json::json!("redis://example.org/15")),
            ("run_id", serde_json::json!("../p0")),
            ("run_for_seconds", serde_json::json!(0)),
            ("instruments", serde_json::json!(["imoexf", "imoexf"])),
            ("instruments", serde_json::json!([])),
            ("orders", serde_json::json!(true)),
        ] {
            let mut x = value();
            x[k] = v;
            assert!(
                Config::parse(&serde_json::to_vec(&x).unwrap()).is_err(),
                "{k}"
            );
        }
    }
}
