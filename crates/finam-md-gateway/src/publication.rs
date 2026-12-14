//! Exact Redis ID/payload readback. An ambiguous reply never advances RAM state.
//! No trimming, DB0, consumer, model callback, wildcard ID or key deletion.
use crate::{digest, Error, Result};
use broker_core::event::Bar;
use broker_finam::ShadowInstrument;
use serde::{Deserialize, Serialize};
use std::time::Duration;
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub schema: String,
    pub instrument: ShadowInstrument,
    pub open_ms: i64,
    pub close_ms: i64,
    pub open: String,
    pub high: String,
    pub low: String,
    pub close: String,
    pub volume: String,
    pub source: Origin,
    pub received_at_ms: i64,
    pub finalized_at_ms: i64,
    pub candidate_at_ms: i64,
    pub connection_generation: u64,
}
/// Exact retained bytes, not only a values hash. No Deserialize/minting from config.
#[derive(Clone)]
pub(crate) struct Inventory {
    pub start: i64,
    pub end: i64,
    pub rows: Vec<Record>,
    pub tokens: Vec<(String, String, String)>,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    WsObserved,
    RestRecovery,
}
impl Record {
    pub fn from_bar(
        b: &Bar,
        i: ShadowInstrument,
        source: Origin,
        received: i64,
        finalized: i64,
        generation: u64,
    ) -> Result<Self> {
        crate::protocol::check(
            b,
            i,
            chrono::DateTime::from_timestamp_millis(received).ok_or(Error::Range)?,
        )?;
        if finalized < received || b.close_ts.timestamp_millis() > finalized.saturating_sub(1000) {
            return Err(Error::Range);
        }
        let value = |x: rust_decimal::Decimal| x.normalize().to_string();
        Ok(Self {
            schema: "finam.md.closed-m1.v2".into(),
            instrument: i,
            open_ms: b.open_ts.timestamp_millis(),
            close_ms: b.close_ts.timestamp_millis(),
            open: value(b.open),
            high: value(b.high),
            low: value(b.low),
            close: value(b.close),
            volume: value(b.volume),
            source,
            received_at_ms: received,
            finalized_at_ms: finalized,
            candidate_at_ms: chrono::Utc::now().timestamp_millis(),
            connection_generation: generation,
        })
    }
    pub fn values_hash(&self) -> Result<String> {
        Ok(digest(
            &serde_json::to_vec(&(
                self.instrument,
                self.open_ms,
                self.close_ms,
                &self.open,
                &self.high,
                &self.low,
                &self.close,
                &self.volume,
            ))
            .map_err(|_| Error::CanonicalIntegrity)?,
        ))
    }
    pub fn id(&self) -> String {
        format!("{}-0", self.open_ms)
    }
    pub(crate) fn validate(&self, i: ShadowInstrument) -> Result<()> {
        if self.schema != "finam.md.closed-m1.v2"
            || self.instrument != i
            || self.open_ms < 60000
            || self.open_ms % 60000 != 0
            || self.close_ms != self.open_ms.checked_add(60000).ok_or(Error::Range)?
            || self.close_ms > self.finalized_at_ms.saturating_sub(1000)
            || self.finalized_at_ms < self.received_at_ms
            || self.candidate_at_ms < self.finalized_at_ms
        {
            return Err(Error::CanonicalIntegrity);
        }
        let b = self.to_bar()?;
        crate::protocol::check(
            &b,
            i,
            chrono::DateTime::from_timestamp_millis(self.received_at_ms).ok_or(Error::Range)?,
        )?;
        Ok(())
    }
    pub(crate) fn to_bar(&self) -> Result<Bar> {
        let dec = |s: &String| {
            s.parse::<rust_decimal::Decimal>()
                .map_err(|_| Error::CanonicalIntegrity)
        };
        Ok(Bar {
            instrument: self.instrument.instrument(),
            source_kind: if self.source == Origin::WsObserved {
                broker_core::MarketDataSourceKind::LiveStream
            } else {
                broker_core::MarketDataSourceKind::HistoricalPoll
            },
            timeframe_sec: 60,
            open_ts: chrono::DateTime::from_timestamp_millis(self.open_ms).ok_or(Error::Range)?,
            close_ts: chrono::DateTime::from_timestamp_millis(self.close_ms).ok_or(Error::Range)?,
            open: dec(&self.open)?,
            high: dec(&self.high)?,
            low: dec(&self.low)?,
            close: dec(&self.close)?,
            volume: dec(&self.volume)?,
            is_final: true,
        })
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Published {
    Appended,
    ExactDuplicate,
    RevisionObserved,
}
pub struct PublishReceipt {
    pub outcome: Published,
    pub confirmed_at_ms: Option<i64>,
}
#[derive(Clone)]
pub struct Publisher {
    conn: redis::aio::ConnectionManager,
    stream: String,
    instrument: ShadowInstrument,
    runtime: Option<std::sync::Arc<crate::continuous::Runtime>>,
    auth_permit: Option<crate::auth::PublicationPermit>,
}
pub(crate) const APPEND: &str = r#"
local kind=redis.call('TYPE',KEYS[1]).ok
if kind~='none' and kind~='stream' then return {'CORRUPT'} end
local old=redis.call('XRANGE',KEYS[1],ARGV[1],ARGV[1],'COUNT',1)
if #old>0 then
 local h=nil
 for i=1,#old[1][2],2 do if old[1][2][i]=='values_sha256' then h=old[1][2][i+1] end end
 if not h then return {'CORRUPT'} end
 if h==ARGV[2] then return {'DUPLICATE'} else return {'REVISION'} end
end
local tail=redis.call('XREVRANGE',KEYS[1],'+','-','COUNT',1)
if #tail>0 then
 local tm,ts=string.match(tail[1][1],'^(%d+)%-(%d+)$')
 local nm,ns=string.match(ARGV[1],'^(%d+)%-(%d+)$')
 if tonumber(tm)>tonumber(nm) or (tonumber(tm)==tonumber(nm) and tonumber(ts)>=tonumber(ns)) then return {'REVISION'} end
end
redis.call('XADD',KEYS[1],ARGV[1],'values_sha256',ARGV[2],'payload',ARGV[3])
return {'APPENDED'}
"#;
impl Publisher {
    pub async fn connect(url: &str, prefix: &str, i: ShadowInstrument) -> Result<Self> {
        let client = redis::Client::open(url).map_err(|_| Error::Config)?;
        let conn = tokio::time::timeout(Duration::from_secs(3), client.get_connection_manager())
            .await
            .map_err(|_| Error::RedisUnavailable)?
            .map_err(|_| Error::RedisUnavailable)?;
        Ok(Self {
            conn,
            stream: format!("{prefix}:{}:m1", i.symbol().to_ascii_lowercase()),
            instrument: i,
            runtime: None,
            auth_permit: None,
        })
    }
    pub(crate) fn with_runtime(
        mut self,
        r: Option<std::sync::Arc<crate::continuous::Runtime>>,
    ) -> Self {
        self.runtime = r;
        self
    }
    pub(crate) fn set_auth_permit(&mut self, permit: Option<crate::auth::PublicationPermit>) {
        self.auth_permit = permit;
    }
    pub(crate) fn check_auth_permit(&self) -> Result<()> {
        self.auth_permit.as_ref().map_or(Ok(()), |p| p.check())
    }
    pub(crate) async fn validate_live(&self) -> Result<()> {
        if let Some(r) = &self.runtime {
            r.validate_live().await?;
        }
        Ok(())
    }
    pub(crate) async fn invoke(
        &self,
        body: &str,
        keys: &[String],
        args: &[String],
        change: crate::continuous::fence::Change,
    ) -> Result<Vec<String>> {
        let mut c = self.conn.clone();
        if let Some(r) = &self.runtime {
            return r
                .fenced_write(&mut c, body, keys, args, change, self.auth_permit.as_ref())
                .await;
        }
        let script = redis::Script::new(body);
        let mut q = script.prepare_invoke();
        for key in keys {
            q.key(key);
        }
        for arg in args {
            q.arg(arg);
        }
        tokio::time::timeout(Duration::from_secs(3), q.invoke_async(&mut c))
            .await
            .map_err(|_| Error::RedisUnavailable)?
            .map_err(|_| Error::RedisUnavailable)
    }
    async fn read(&self, start: &str, end: &str, reverse: bool) -> Result<Option<Record>> {
        let mut c = self.conn.clone();
        let mut q = redis::cmd(if reverse { "XREVRANGE" } else { "XRANGE" });
        q.arg(&self.stream).arg(start).arg(end).arg("COUNT").arg(1);
        let r: redis::streams::StreamRangeReply =
            tokio::time::timeout(Duration::from_secs(3), q.query_async(&mut c))
                .await
                .map_err(|_| Error::RedisUnavailable)?
                .map_err(|e: redis::RedisError| {
                    if e.code() == Some("WRONGTYPE") {
                        Error::CanonicalIntegrity
                    } else {
                        Error::RedisUnavailable
                    }
                })?;
        let Some(row) = r.ids.first() else {
            return Ok(None);
        };
        self.decode_row(row).map(Some)
    }
    fn decode_row(&self, row: &redis::streams::StreamId) -> Result<Record> {
        if row.map.len() != 2 {
            return Err(Error::CanonicalIntegrity);
        }
        let field = |n: &str| {
            redis::from_redis_value::<String>(row.map.get(n).ok_or(Error::CanonicalIntegrity)?)
                .map_err(|_| Error::CanonicalIntegrity)
        };
        let payload = field("payload")?;
        if payload.len() > 4096 {
            return Err(Error::CanonicalIntegrity);
        }
        let v: Record = serde_json::from_str(&payload).map_err(|_| Error::CanonicalIntegrity)?;
        v.validate(self.instrument)?;
        if row.id != v.id() || field("values_sha256")? != v.values_hash()? {
            return Err(Error::CanonicalIntegrity);
        }
        Ok(v)
    }
    pub(crate) fn connection(&self) -> redis::aio::ConnectionManager {
        self.conn.clone()
    }
    pub(crate) fn stream_key(&self) -> &str {
        &self.stream
    }
    pub(crate) async fn inventory(&self, start: i64, end: i64) -> Result<Inventory> {
        if start % 60000 != 0 || end - start != 600000 {
            return Err(Error::Range);
        }
        let mut c = self.conn.clone();
        let raw: redis::streams::StreamRangeReply = tokio::time::timeout(
            Duration::from_secs(3),
            redis::cmd("XRANGE")
                .arg(&self.stream)
                .arg(format!("{start}-0"))
                .arg(format!("{}-0", end - 1))
                .arg("COUNT")
                .arg(11)
                .query_async(&mut c),
        )
        .await
        .map_err(|_| Error::RedisUnavailable)?
        .map_err(|_| Error::RedisUnavailable)?;
        if raw.ids.len() > 10 {
            return Err(Error::CanonicalIntegrity);
        }
        let rows = raw
            .ids
            .iter()
            .map(|r| self.decode_row(r))
            .collect::<Result<Vec<_>>>()?;
        let tokens = raw
            .ids
            .iter()
            .map(|r| {
                let get = |k: &str| {
                    redis::from_redis_value::<String>(
                        r.map.get(k).ok_or(Error::CanonicalIntegrity)?,
                    )
                    .map_err(|_| Error::CanonicalIntegrity)
                };
                Ok((r.id.clone(), get("values_sha256")?, get("payload")?))
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Inventory {
            start,
            end,
            rows,
            tokens,
        })
    }
    pub(crate) async fn known_range(&self, start: i64, end: i64) -> Result<Vec<Record>> {
        if start % 60000 != 0 || end % 60000 != 0 || end <= start || end - start > 900000 {
            return Err(Error::Range);
        }
        let max = ((end - start) / 60000) as usize;
        let mut c = self.conn.clone();
        let r: redis::streams::StreamRangeReply = tokio::time::timeout(
            Duration::from_secs(3),
            redis::cmd("XRANGE")
                .arg(&self.stream)
                .arg(format!("{start}-0"))
                .arg(format!("{}-0", end - 1))
                .arg("COUNT")
                .arg(max + 1)
                .query_async(&mut c),
        )
        .await
        .map_err(|_| Error::RedisUnavailable)?
        .map_err(|e: redis::RedisError| {
            if e.code() == Some("WRONGTYPE") {
                Error::CanonicalIntegrity
            } else {
                Error::RedisUnavailable
            }
        })?;
        if r.ids.len() > max {
            return Err(Error::CanonicalIntegrity);
        }
        r.ids.iter().map(|row| self.decode_row(row)).collect()
    }
    pub async fn checkpoint(&self) -> Result<Option<Record>> {
        self.validate_live().await?;
        self.read("+", "-", true).await
    }
    /// Exclusive continuous reopen/maintenance only, never the hot M1 path.
    pub(crate) async fn audit_retained(
        &self,
        cap: usize,
    ) -> Result<(usize, Option<(String, String, String)>)> {
        let mut cursor = "-".to_owned();
        let mut count = 0usize;
        let mut tail = None;
        loop {
            let mut c = self.conn.clone();
            let page: redis::streams::StreamRangeReply = tokio::time::timeout(
                Duration::from_secs(3),
                redis::cmd("XRANGE")
                    .arg(&self.stream)
                    .arg(&cursor)
                    .arg("+")
                    .arg("COUNT")
                    .arg(16)
                    .query_async(&mut c),
            )
            .await
            .map_err(|_| Error::RedisUnavailable)?
            .map_err(|_| Error::CanonicalIntegrity)?;
            if page.ids.is_empty() {
                break;
            }
            for row in &page.ids {
                let record = self.decode_row(row)?;
                count += 1;
                if count > cap {
                    return Err(Error::Capacity);
                }
                let field = |name: &str| {
                    redis::from_redis_value::<String>(
                        row.map.get(name).ok_or(Error::CanonicalIntegrity)?,
                    )
                    .map_err(|_| Error::CanonicalIntegrity)
                };
                tail = Some((record.id(), field("values_sha256")?, field("payload")?));
            }
            cursor = format!("({}", page.ids.last().ok_or(Error::CanonicalIntegrity)?.id);
        }
        Ok((count, tail))
    }
    pub async fn publish(&self, record: &Record) -> Result<Published> {
        self.publish_confirmed(record).await.map(|r| r.outcome)
    }
    pub async fn publish_confirmed(&self, record: &Record) -> Result<PublishReceipt> {
        record.validate(self.instrument)?;
        let h = record.values_hash()?;
        let payload = serde_json::to_string(record).map_err(|_| Error::CanonicalIntegrity)?;
        let r = self
            .invoke(
                APPEND,
                std::slice::from_ref(&self.stream),
                &[record.id(), h.clone(), payload.clone()],
                crate::continuous::fence::Change {
                    tail: (self.stream.clone(), (record.id(), h.clone(), payload)),
                    frontier: None,
                    ranges: vec![(record.open_ms, record.close_ms)],
                },
            )
            .await?;
        let result = match r.first().map(String::as_str) {
            Some("APPENDED") => Published::Appended,
            Some("DUPLICATE") => Published::ExactDuplicate,
            Some("REVISION") => {
                return Ok(PublishReceipt {
                    outcome: Published::RevisionObserved,
                    confirmed_at_ms: None,
                })
            }
            _ => return Err(Error::CanonicalIntegrity),
        };
        let got = self
            .read(&record.id(), &record.id(), false)
            .await?
            .ok_or(Error::CanonicalIntegrity)?;
        if got.values_hash()? != h {
            return Err(Error::CanonicalIntegrity);
        }
        let confirmed = chrono::Utc::now().timestamp_millis();
        if confirmed < got.candidate_at_ms {
            return Err(Error::Clock);
        }
        Ok(PublishReceipt {
            outcome: result,
            confirmed_at_ms: Some(confirmed),
        })
    }
}
#[cfg(test)]
mod reply_loss;
#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use chrono::TimeZone;
    pub fn record() -> Record {
        let i = ShadowInstrument::Imoexf;
        let t = chrono::Utc.with_ymd_and_hms(2026, 11, 2, 4, 0, 0).unwrap();
        let b = Bar {
            instrument: i.instrument(),
            source_kind: broker_core::MarketDataSourceKind::LiveStream,
            timeframe_sec: 60,
            open_ts: t,
            close_ts: t + chrono::Duration::minutes(1),
            open: 2000.into(),
            high: 2001.into(),
            low: 1999.into(),
            close: 2000.into(),
            volume: 1.into(),
            is_final: true,
        };
        Record::from_bar(
            &b,
            i,
            Origin::WsObserved,
            t.timestamp_millis() + 50000,
            t.timestamp_millis() + 61000,
            1,
        )
        .unwrap()
    }
    #[test]
    fn identity_ignores_connection_and_receipt_but_not_prices() {
        let a = record();
        let mut b = a.clone();
        b.connection_generation = 7;
        b.received_at_ms += 1000;
        b.source = Origin::RestRecovery;
        assert_eq!(a.values_hash().unwrap(), b.values_hash().unwrap());
        b.close = "2000.5".into();
        assert_ne!(a.values_hash().unwrap(), b.values_hash().unwrap());
    }
    #[test]
    fn finality_guard_and_record_binding() {
        let r = record();
        assert!(r.validate(ShadowInstrument::Imoexf).is_ok());
        assert!(r.received_at_ms < r.close_ms);
        for case in 0..4 {
            let mut x = r.clone();
            match case {
                0 => x.close_ms += 1,
                1 => x.instrument = ShadowInstrument::Riz6,
                2 => x.finalized_at_ms = x.close_ms,
                _ => x.low = "0".into(),
            }
            assert!(x.validate(ShadowInstrument::Imoexf).is_err());
        }
    }
    /// Explicit opt-in, disposable loopback Redis supplied by the local harness.
    #[tokio::test]
    #[ignore = "needs FINAM_MD_TEST_REDIS_URL for a disposable Redis"]
    async fn real_redis_forgotten_receipt_duplicate_revision_and_corruption() {
        let url = std::env::var("FINAM_MD_TEST_REDIS_URL").unwrap();
        let prefix = format!(
            "finam_md_v1:fixture-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_millis()
        );
        let p = Publisher::connect(&url, &prefix, ShadowInstrument::Imoexf)
            .await
            .unwrap();
        assert!(p.checkpoint().await.unwrap().is_none());
        let r = record();
        assert_eq!(p.publish(&r).await.unwrap(), Published::Appended);
        // Forget ALL process state; repeat after a reply could have been lost.
        drop(p);
        let p = Publisher::connect(&url, &prefix, ShadowInstrument::Imoexf)
            .await
            .unwrap();
        assert_eq!(p.checkpoint().await.unwrap(), Some(r.clone()));
        assert_eq!(p.publish(&r).await.unwrap(), Published::ExactDuplicate);
        let mut revised = r.clone();
        revised.close = "2000.5".into();
        assert_eq!(
            p.publish(&revised).await.unwrap(),
            Published::RevisionObserved
        );
        assert_eq!(p.checkpoint().await.unwrap(), Some(r));
        let mut c = p.conn.clone();
        let len: i64 = redis::cmd("XLEN")
            .arg(&p.stream)
            .query_async(&mut c)
            .await
            .unwrap();
        assert_eq!(len, 1);
        let _: String = redis::cmd("XADD")
            .arg(&p.stream)
            .arg("*")
            .arg("payload")
            .arg("corrupt-fixture")
            .query_async(&mut c)
            .await
            .unwrap();
        assert_eq!(p.checkpoint().await.err(), Some(Error::CanonicalIntegrity));
    }

    #[tokio::test]
    #[ignore = "needs disposable Redis; invokes only this test executable's fixture child"]
    async fn os_process_kill_then_restart_reads_exact_redis_prefix() {
        use std::io::BufRead;
        let url = std::env::var("FINAM_MD_TEST_REDIS_URL").unwrap();
        let prefix = format!(
            "finam_md_v1:os-fixture-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_millis()
        );
        let mut expected = None;
        for pass in 0..2 {
            let mut child = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--ignored",
                    "--exact",
                    "publication::tests::fixture_publication_child",
                    "--nocapture",
                ])
                .env("FINAM_MD_TEST_REDIS_URL", &url)
                .env("FINAM_MD_FIXTURE_CHILD_PREFIX", &prefix)
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::null())
                .spawn()
                .unwrap();
            let stdout = child.stdout.take().unwrap();
            let (tx, rx) = std::sync::mpsc::channel();
            let reader = std::thread::spawn(move || {
                for line in std::io::BufReader::new(stdout).lines() {
                    let line = line.unwrap();
                    if line.starts_with("FIXTURE_PUBLISHED ") {
                        let _ = tx.send(line);
                        break;
                    }
                }
            });
            let line = rx.recv_timeout(Duration::from_secs(10));
            child.kill().unwrap();
            let status = child.wait().unwrap();
            reader.join().unwrap();
            assert!(!status.success());
            let line = line.expect("fixture child did not publish");
            let v: serde_json::Value =
                serde_json::from_str(line.strip_prefix("FIXTURE_PUBLISHED ").unwrap()).unwrap();
            assert_eq!(v["appended"], pass == 0);
            if pass == 0 {
                expected = Some(serde_json::from_value::<Record>(v["record"].clone()).unwrap());
            }
        }
        let p = Publisher::connect(&url, &prefix, ShadowInstrument::Imoexf)
            .await
            .unwrap();
        assert_eq!(p.checkpoint().await.unwrap(), expected);
        let mut c = p.conn.clone();
        let count: i64 = redis::cmd("XLEN")
            .arg(&p.stream)
            .query_async(&mut c)
            .await
            .unwrap();
        assert_eq!(count, 1);
    }

    #[tokio::test]
    #[ignore = "fixture subprocess helper, not an independent test gate"]
    async fn fixture_publication_child() {
        let Ok(prefix) = std::env::var("FINAM_MD_FIXTURE_CHILD_PREFIX") else {
            return;
        };
        assert!(prefix.starts_with("finam_md_v1:os-fixture-"));
        let url = std::env::var("FINAM_MD_TEST_REDIS_URL").unwrap();
        let p = Publisher::connect(&url, &prefix, ShadowInstrument::Imoexf)
            .await
            .unwrap();
        let r = record();
        let state = p.publish(&r).await.unwrap();
        let original = p.checkpoint().await.unwrap().unwrap();
        println!(
            "FIXTURE_PUBLISHED {}",
            serde_json::json!({"appended":state==Published::Appended,"record":original})
        );
        use std::io::Write;
        std::io::stdout().flush().unwrap();
        std::future::pending::<()>().await;
    }
}
