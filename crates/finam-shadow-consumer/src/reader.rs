//! Read-only canonical reader. Receipt keys are deliberately never requested.
//! Bounded pages bracketed by coherent identity/frontier/tail witnesses.
use crate::{
    adapter::{Binding, DayExport, Entry, VerifiedDay},
    contract::{session::Session, Slot},
    strict,
};
use broker_finam::ShadowInstrument;
use chrono::{Duration, NaiveDate};
use redis::{aio::MultiplexedConnection, FromRedisValue};
use serde::de::DeserializeOwned;
use std::time::Duration as Timeout;

#[derive(Debug, thiserror::Error)]
pub enum ReadError {
    #[error("REDIS_UNAVAILABLE")]
    Unavailable,
    #[error("SNAPSHOT_CHANGED")]
    Changed,
    #[error("WAIT_PLAN")]
    WaitingPlan,
    #[error("CANONICAL_BINDING:{0}")]
    Corrupt(&'static str),
    #[error("READER_SECURITY")]
    Security,
}
pub type Result<T> = std::result::Result<T, ReadError>;
fn error(e: redis::RedisError) -> ReadError {
    match e.code() {
        Some("NOPERM" | "NOAUTH" | "WRONGPASS") => ReadError::Security,
        Some("WRONGTYPE") => ReadError::Corrupt("key_type"),
        Some("LOADING" | "MASTERDOWN" | "TRYAGAIN" | "CLUSTERDOWN") => ReadError::Unavailable,
        _ if e.is_io_error() || e.is_timeout() => ReadError::Unavailable,
        _ => ReadError::Security,
    }
}
type Rows = Vec<(String, Vec<String>)>;
#[derive(PartialEq, Eq)]
struct Witness {
    descriptor: Option<String>,
    started: Option<String>,
    frontier: Option<String>,
    tail: Rows,
    sessions_tail: Rows,
}
pub struct Reader {
    url: String,
    binding: Binding,
    instrument: ShadowInstrument,
    lane: &'static str,
    connection: Option<MultiplexedConnection>,
    pub successful_connections: u64,
    #[cfg(test)]
    pub(crate) day_reads: Vec<NaiveDate>,
}
impl Reader {
    pub fn new(url: String, binding: Binding) -> anyhow::Result<Self> {
        Self::for_lane(url, binding, ShadowInstrument::Imoexf, "imoexf")
    }
    pub(crate) fn for_usdrubf(url: String, binding: Binding) -> anyhow::Result<Self> {
        Self::for_lane(url, binding, ShadowInstrument::Usdrubf, "usdrubf")
    }
    fn for_lane(
        url: String,
        binding: Binding,
        instrument: ShadowInstrument,
        lane: &'static str,
    ) -> anyhow::Result<Self> {
        binding.validate()?;
        let info = redis::Client::open(url.as_str())?
            .get_connection_info()
            .clone();
        anyhow::ensure!(
            matches!(info.addr,redis::ConnectionAddr::Tcp(ref host,_) if host=="127.0.0.1")
                && info.redis.db == 15,
            "reader must use approved loopback DB15"
        );
        Ok(Self {
            url,
            binding,
            instrument,
            lane,
            connection: None,
            successful_connections: 0,
            #[cfg(test)]
            day_reads: vec![],
        })
    }
    async fn connect(&mut self) -> Result<()> {
        if self.connection.is_none() {
            let client = redis::Client::open(self.url.as_str()).map_err(|_| ReadError::Security)?;
            let conn = tokio::time::timeout(
                Timeout::from_secs(3),
                client.get_multiplexed_async_connection(),
            )
            .await
            .map_err(|_| ReadError::Unavailable)?
            .map_err(error)?;
            self.connection = Some(conn);
            self.successful_connections += 1;
        }
        Ok(())
    }
    pub async fn connection_generation(&mut self) -> Result<u64> {
        self.connect().await?;
        Ok(self.successful_connections)
    }
    /// One bounded, read-only dataset/tail witness. No day or history scan.
    pub(crate) async fn canonical_generation(&mut self) -> Result<u64> {
        self.witness().await?;
        Ok(self.successful_connections)
    }
    async fn query<T: FromRedisValue>(&mut self, cmd: redis::Cmd) -> Result<T> {
        self.connect().await?;
        let result = tokio::time::timeout(
            Timeout::from_secs(3),
            cmd.query_async(self.connection.as_mut().unwrap()),
        )
        .await;
        match result {
            Ok(Ok(v)) => Ok(v),
            Ok(Err(e)) => {
                self.connection = None;
                Err(error(e))
            }
            Err(_) => {
                self.connection = None;
                Err(ReadError::Unavailable)
            }
        }
    }
    fn root(&self) -> String {
        format!("finam_md_v1:{}", self.binding.dataset)
    }
    async fn witness(&mut self) -> Result<Witness> {
        self.connect().await?;
        let root = self.root();
        let mut pipe = redis::pipe();
        pipe.atomic()
            .cmd("GET")
            .arg(format!("{root}:dataset"))
            .cmd("GET")
            .arg(format!("{root}:started"))
            .cmd("GET")
            .arg(format!("{root}:{}:m10-frontier", self.lane))
            .cmd("XREVRANGE")
            .arg(format!("{root}:{}:m10", self.lane))
            .arg("+")
            .arg("-")
            .arg("COUNT")
            .arg(1)
            .cmd("XREVRANGE")
            .arg(format!("{root}:{}:sessions", self.lane))
            .arg("+")
            .arg("-")
            .arg("COUNT")
            .arg(1);
        let result = tokio::time::timeout(
            Timeout::from_secs(3),
            pipe.query_async::<(Option<String>, Option<String>, Option<String>, Rows, Rows)>(
                self.connection.as_mut().unwrap(),
            ),
        )
        .await;
        let (descriptor, started, frontier, tail, sessions_tail) = match result {
            Ok(Ok(v)) => v,
            Ok(Err(e)) => {
                self.connection = None;
                return Err(error(e));
            }
            Err(_) => {
                self.connection = None;
                return Err(ReadError::Unavailable);
            }
        };
        if descriptor.as_ref().map_or(true, |d| {
            d.len() > 4096 || crate::digest(d.as_bytes()) != self.binding.descriptor_sha256
        }) || started.as_deref() != Some(&self.binding.nonce)
        {
            return Err(ReadError::Corrupt("identity"));
        }
        if frontier.as_ref().is_some_and(|s| s.len() > 4096) {
            return Err(ReadError::Corrupt("frontier_bound"));
        }
        for row in tail.iter().chain(sessions_tail.iter()) {
            entry(row.clone())?;
        }
        Ok(Witness {
            descriptor,
            started,
            frontier,
            tail,
            sessions_tail,
        })
    }
    async fn range(&mut self, suffix: &str, start: &str, end: &str, count: usize) -> Result<Rows> {
        let mut cmd = redis::cmd("XRANGE");
        cmd.arg(format!("{}:{}:{suffix}", self.root(), self.lane))
            .arg(start)
            .arg(end)
            .arg("COUNT")
            .arg(count);
        let rows: Rows = self.query(cmd).await?;
        if rows.len() > count {
            return Err(ReadError::Corrupt("range_count"));
        }
        for row in &rows {
            entry(row.clone())?;
        }
        Ok(rows)
    }
    pub async fn day(&mut self, day: NaiveDate) -> Result<DayExport> {
        #[cfg(test)]
        self.day_reads.push(day);
        let day_ms = (day.and_hms_opt(0, 0, 0).ok_or(ReadError::Corrupt("day"))?
            - Duration::hours(3))
        .and_utc()
        .timestamp_millis();
        let before = self.witness().await?;
        let sessions = self
            .range(
                "sessions",
                &format!("{day_ms}-0"),
                &format!("{day_ms}-1"),
                3,
            )
            .await?;
        let end = format!("{}-0", day_ms + 86400000 - 1);
        let mut next = format!("{day_ms}-0");
        let mut slots = vec![];
        let mut bytes = 0;
        loop {
            let page = self.range("m10", &next, &end, 8).await?;
            let n = page.len();
            for row in page {
                let e = entry(row)?;
                bytes += e.payload.len();
                if slots.len() >= 144 || bytes > 16 * 1024 * 1024 {
                    return Err(ReadError::Corrupt("day_bound"));
                }
                next = format!("({}", e.id);
                slots.push(e);
            }
            if n < 8 {
                break;
            }
        }
        let tail = before.tail.first().cloned().map(entry).transpose()?;
        // Validate an out-of-day latest tail against its OWN exact Plan, rather
        // than treating a matching hash as a sufficient provenance proof.
        if let Some(t) = &tail {
            let slot: Slot = parse(&t.payload)?;
            if slot.day_start_ms != day_ms {
                let plans = self
                    .range(
                        "sessions",
                        &format!("{}-0", slot.day_start_ms),
                        &format!("{}-0", slot.day_start_ms),
                        1,
                    )
                    .await?;
                let p = entry(
                    plans
                        .first()
                        .cloned()
                        .ok_or(ReadError::Corrupt("tail_plan_missing"))?,
                )?;
                let Session::Plan(p) = parse(&p.payload)? else {
                    return Err(ReadError::Corrupt("tail_plan"));
                };
                slot.validate(&p)
                    .map_err(|_| ReadError::Corrupt("tail_proof"))?;
            }
        }
        if self.witness().await? != before {
            return Err(ReadError::Changed);
        }
        if sessions.is_empty() {
            if !slots.is_empty() {
                return Err(ReadError::Corrupt("canonical_rows_without_plan"));
            }
            return Err(ReadError::WaitingPlan);
        }
        let raw = DayExport {
            descriptor_payload: before.descriptor.unwrap(),
            started: before.started.unwrap(),
            sessions: sessions.into_iter().map(entry).collect::<Result<_>>()?,
            slots,
            frontier: before.frontier,
            latest_m10_tail: tail,
        };
        VerifiedDay::validate_instrument(&self.binding, raw.clone(), self.instrument)
            .map_err(|_| ReadError::Corrupt("day_validation"))?;
        Ok(raw)
    }
}
fn parse<T: DeserializeOwned>(s: &str) -> Result<T> {
    let v = strict::parse(s).map_err(|_| ReadError::Corrupt("json"))?;
    serde_json::from_value(v).map_err(|_| ReadError::Corrupt("dto"))
}
fn entry((id, fields): (String, Vec<String>)) -> Result<Entry> {
    if fields.len() != 4 || id.len() > 64 {
        return Err(ReadError::Corrupt("stream_fields"));
    }
    let mut sha = None;
    let mut payload = None;
    for pair in fields.chunks_exact(2) {
        match pair[0].as_str() {
            "values_sha256" if sha.is_none() => sha = Some(pair[1].clone()),
            "payload" if payload.is_none() => payload = Some(pair[1].clone()),
            _ => return Err(ReadError::Corrupt("duplicate_unknown_field")),
        }
    }
    let e = Entry {
        id,
        values_sha256: sha.ok_or(ReadError::Corrupt("hash_field"))?,
        payload: payload.ok_or(ReadError::Corrupt("payload_field"))?,
    };
    if e.payload.len() > 262144 || e.values_sha256.len() != 64 {
        return Err(ReadError::Corrupt("entry_bound"));
    }
    Ok(e)
}
