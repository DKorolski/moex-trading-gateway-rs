use crate::{Error, Result};
use broker_finam::ShadowInstrument;
use serde::Deserialize;
use std::path::{Path, PathBuf};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub schema_version: u32,
    pub run_id: String,
    pub account_id: String,
    pub secret_file: PathBuf,
    pub redis_url: String,
    pub instruments: Vec<ShadowInstrument>,
    pub run_for_seconds: u64,
    pub bootstrap_minutes: u32,
    /// Independent source projection only. Never attaches a model.
    #[serde(default)]
    pub m10: bool,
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
        if self.schema_version != 1
            || !safe(&self.run_id)
            || !safe(&self.account_id)
            || !self.secret_file.is_absolute()
            || !local
            || !(1..=15).contains(&info.redis.db)
            || !(1..=86400).contains(&self.run_for_seconds)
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
