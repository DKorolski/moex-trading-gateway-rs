//! Opt-in auxiliary receipts. Never changes a canonical payload, CAS or frontier.
//! Existing runtime validation still advances its normal fencing epoch.
use super::*;
use crate::continuous::Runtime;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Provenance {
    ObservedPublication,
    RecoveredContextOnly,
    HistoricalCatchup,
}
pub(crate) fn eligible_provenance(
    requested: Provenance,
    open_ms: i64,
    live_from: Option<i64>,
) -> Provenance {
    if requested == Provenance::ObservedPublication
        && !live_from.is_some_and(|from| open_ms >= from)
    {
        Provenance::HistoricalCatchup
    } else {
        requested
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Receipt {
    pub schema: String,
    pub dataset: String,
    pub binding: String,
    pub nonce: String,
    pub instrument: ShadowInstrument,
    pub timeframe_seconds: u16,
    pub canonical_stream: String,
    pub canonical_id: String,
    pub values_sha256: String,
    pub payload_sha256: String,
    pub plan_sha256: String,
    pub plan_index: usize,
    pub open_ms: i64,
    pub close_ms: i64,
    pub confirmed_empty: bool,
    pub terminal_slot: bool,
    pub instance: String,
    pub provenance: Provenance,
    // Old immutable receipts without a cutover remain readable, but NOT_LIVE.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub producer_live_from_open_ms: Option<i64>,
    pub canonical_post_readback_at_ms: i64,
    pub receipt_prepared_at_ms: i64,
}
impl Receipt {
    fn same_identity(&self, other: &Self) -> bool {
        self.dataset == other.dataset
            && self.binding == other.binding
            && self.nonce == other.nonce
            && self.instrument == other.instrument
            && self.timeframe_seconds == other.timeframe_seconds
            && self.canonical_stream == other.canonical_stream
            && self.canonical_id == other.canonical_id
            && self.values_sha256 == other.values_sha256
            && self.payload_sha256 == other.payload_sha256
            && self.plan_sha256 == other.plan_sha256
            && self.plan_index == other.plan_index
            && self.open_ms == other.open_ms
            && self.close_ms == other.close_ms
            && self.confirmed_empty == other.confirmed_empty
            && self.terminal_slot == other.terminal_slot
    }
    fn valid_time(&self, now: i64) -> bool {
        self.schema == "finam.md.m10-publication-receipt.v1"
            && self.timeframe_seconds == 600
            && self.close_ms > self.open_ms
            && self.canonical_post_readback_at_ms >= self.close_ms
            && self.receipt_prepared_at_ms >= self.canonical_post_readback_at_ms
            && self.receipt_prepared_at_ms <= now
            && self.producer_live_from_open_ms.map_or(true, |from| {
                from % 600000 == 0
                    && (self.provenance != Provenance::ObservedPublication || self.open_ms >= from)
            })
    }
}

/// This timestamp is observed AFTER receipt append acknowledgement and exact lookup.
/// It is deliberately NOT a timestamp claimed by its own persisted body.
#[derive(Debug, Serialize)]
pub(crate) struct Acknowledged {
    pub receipt: Receipt,
    pub receipt_id: String,
    pub receipt_sha256: String,
    pub persistence_acknowledged_at_ms: i64,
    pub reused_existing: bool,
}
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Failure {
    Unavailable,
    Conflict,
    Canonical(Error),
}
impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        match error {
            Error::RedisUnavailable | Error::Capacity => Self::Unavailable,
            other => Self::Canonical(other),
        }
    }
}
type ReceiptResult<T> = std::result::Result<T, Failure>;
pub(crate) fn classify_reply(result: &[String]) -> ReceiptResult<()> {
    match result.first().map(String::as_str) {
        Some("FENCE") => Err(Failure::Canonical(Error::LifecycleHold)),
        Some("SOURCE_CORRUPT") => Err(Failure::Canonical(Error::CanonicalIntegrity)),
        Some("VETO") => Err(Failure::Canonical(Error::CalendarVeto)),
        Some("STALE_EPOCH" | "CAPACITY" | "WITNESS_CHANGED") => Err(Failure::Unavailable),
        Some("APPENDED" | "EXISTING") => Ok(()),
        _ => Err(Failure::Conflict),
    }
}

/// Arrival IDs are Redis '*', independent of canonical order. The identity index
/// resolves old recovery after a newer receipt. Counts catch partial/index loss.
const RECEIPT: &str = r#"
local g=cjson.decode(ARGV[#ARGV])
local function kind(k) return redis.call('TYPE',k).ok end
if kind(KEYS[4])~='string' or redis.call('GET',KEYS[4])~=g.marker or
   kind(KEYS[5])~='string' or redis.call('GET',KEYS[5])~=g.nonce or
   kind(KEYS[6])~='string' then return {'FENCE'} end
local epoch=redis.call('GET',KEYS[6])
if string.sub(epoch,1,#g.epoch_prefix)~=g.epoch_prefix then return {'FENCE'} end
if epoch~=g.epoch then return {'STALE_EPOCH'} end
local tm=redis.call('TIME');local now=tonumber(tm[1])*1000+math.floor(tonumber(tm[2])/1000)
if now<g.valid_from_ms or now>=g.valid_until_ms then return {'VETO'} end
for _,w in ipairs(g.windows) do if w.from_ms<g.to_ms and g.from_ms<w.to_ms then return {'VETO'} end end
local function exact(key,id,h,p)
 if kind(key)~='stream' then return false end
 local rows=redis.call('XRANGE',key,id,id,'COUNT',1)
 if #rows~=1 or #rows[1][2]~=4 then return false end
 local sha=nil local payload=nil
 for i=1,4,2 do
  if rows[1][2][i]=='values_sha256' then sha=rows[1][2][i+1]
  elseif rows[1][2][i]=='payload' then payload=rows[1][2][i+1] else return false end
 end
 return sha==h and payload==p
end
if not exact(KEYS[1],ARGV[1],ARGV[2],ARGV[3]) or
   not exact(KEYS[2],ARGV[4],ARGV[5],ARGV[6]) then return {'SOURCE_CORRUPT'} end
if kind(KEYS[3])~='string' or redis.call('GET',KEYS[3])~=ARGV[7] then return {'WITNESS_CHANGED'} end
local count=0 local tail=''
local a=kind(KEYS[7]) local b=kind(KEYS[8]) local c=kind(KEYS[9])
if not(a=='none' and b=='none' and c=='none') then
 if a~='stream' or b~='hash' or c~='string' then return {'CONFLICT'} end
 local state=cjson.decode(redis.call('GET',KEYS[9]))
 count=state.count;tail=state.tail
 if type(count)~='number' or count<1 or redis.call('HLEN',KEYS[8])~=count or redis.call('XLEN',KEYS[7])~=count then return {'CONFLICT'} end
 local rows=redis.call('XREVRANGE',KEYS[7],'+','-','COUNT',1)
 if #rows~=1 or rows[1][1]~=tail then return {'CONFLICT'} end
 local old=redis.call('HGET',KEYS[8],ARGV[1])
 if old then
  local idx=cjson.decode(old)
  local record=redis.call('XRANGE',KEYS[7],idx.id,idx.id,'COUNT',1)
  if #record~=1 or #record[1][2]~=4 then return {'CONFLICT'} end
  local h=nil local p=nil
  for i=1,4,2 do
   if record[1][2][i]=='values_sha256' then h=record[1][2][i+1]
   elseif record[1][2][i]=='payload' then p=record[1][2][i+1] else return {'CONFLICT'} end
  end
  if h~=idx.sha or not p then return {'CONFLICT'} end
  return {'EXISTING',idx.id,h,p}
 end
end
if ARGV[8]=='LOOKUP' then return {'MISSING'} end
if count>=tonumber(ARGV[11]) then return {'CAPACITY'} end
local id=redis.call('XADD',KEYS[7],'*','values_sha256',ARGV[9],'payload',ARGV[10])
redis.call('HSET',KEYS[8],ARGV[1],cjson.encode({id=id,sha=ARGV[9]}))
redis.call('SET',KEYS[9],cjson.encode({count=count+1,tail=id}))
return {'APPENDED',id,ARGV[9],ARGV[10]}
"#;

impl Store {
    #[cfg(test)]
    pub(crate) async fn fixture_discard_receipt_reply(
        &self,
        plan: &Plan,
        label: i64,
        runtime: &Runtime,
        cap: usize,
    ) -> ReceiptResult<Acknowledged> {
        self.publication_receipt_inner(
            plan,
            label,
            runtime,
            Provenance::ObservedPublication,
            cap,
            true,
        )
        .await
    }
    pub(crate) async fn publication_receipt(
        &self,
        plan: &Plan,
        label: i64,
        runtime: &Runtime,
        provenance: Provenance,
        cap: usize,
    ) -> ReceiptResult<Acknowledged> {
        self.publication_receipt_inner(plan, label, runtime, provenance, cap, false)
            .await
    }

    async fn publication_receipt_inner(
        &self,
        plan: &Plan,
        label: i64,
        runtime: &Runtime,
        provenance: Provenance,
        cap: usize,
        discard_reply: bool,
    ) -> ReceiptResult<Acknowledged> {
        self.source.validate_live().await?;
        plan.validate()?;
        // Recovery may target an interior slot after later arrivals. Do not
        // authorize it from the actor's cached prefix: rehash retained Plan
        // inventory/frontier so coherent interior tampering remains fatal.
        *self.cache.lock().await = None;
        let index = plan
            .labels
            .iter()
            .position(|v| *v == label)
            .ok_or(Failure::Canonical(Error::CanonicalIntegrity))?;
        if index >= self.next_index(plan).await? {
            return Err(Failure::Unavailable);
        }
        let id = format!("{label}-0");
        let rows = self.rows(&self.slots, &id, &id, false, 1).await?;
        let row = rows
            .first()
            .ok_or(Failure::Canonical(Error::CanonicalIntegrity))?;
        let slot = self.decode_slot(row)?;
        slot.validate(plan)?;
        let (values, payload) = Self::fields(row)?;
        let pid = format!("{}-0", plan.day_start_ms);
        let plans = self.rows(&self.sessions, &pid, &pid, false, 1).await?;
        let pr = plans
            .first()
            .ok_or(Failure::Canonical(Error::CanonicalIntegrity))?;
        match self.decode_session(pr).await? {
            Session::Plan(p) if p == *plan => {}
            _ => return Err(Failure::Canonical(Error::CanonicalIntegrity)),
        }
        let (psha, ppayload) = Self::fields(pr)?;
        let mut conn = self.source.connection();
        let frontier: String = tokio::time::timeout(
            Duration::from_secs(3),
            redis::cmd("GET").arg(&self.frontier).query_async(&mut conn),
        )
        .await
        .map_err(|_| Failure::Unavailable)?
        .map_err(|_| Failure::Unavailable)?;
        let at = chrono::Utc::now().timestamp_millis();
        if at < slot.checked_at_ms {
            return Err(Failure::Canonical(Error::Clock));
        }
        let (dataset, binding, nonce, instance) = runtime.receipt_identity();
        let live_from = runtime.receipt_live_from(self.instrument)?;
        let receipt = Receipt {
            schema: "finam.md.m10-publication-receipt.v1".into(),
            dataset,
            binding,
            nonce,
            instrument: self.instrument,
            timeframe_seconds: 600,
            canonical_stream: self.slots.clone(),
            canonical_id: id.clone(),
            values_sha256: values.clone(),
            payload_sha256: digest(payload.as_bytes()),
            plan_sha256: plan.fingerprint()?,
            plan_index: index,
            open_ms: slot.open_ms,
            close_ms: slot.close_ms,
            confirmed_empty: slot.bar.is_none(),
            terminal_slot: index + 1 == plan.labels.len(),
            instance,
            provenance: eligible_provenance(provenance, slot.open_ms, live_from),
            producer_live_from_open_ms: live_from,
            canonical_post_readback_at_ms: at,
            receipt_prepared_at_ms: chrono::Utc::now().timestamp_millis(),
        };
        let raw = serde_json::to_string(&receipt).map_err(|_| Failure::Conflict)?;
        if raw.len() > 4096 || !receipt.valid_time(chrono::Utc::now().timestamp_millis()) {
            return Err(Failure::Conflict);
        }
        let base = self.slots.trim_end_matches(":m10");
        let prefix = base.rsplit_once(':').ok_or(Failure::Conflict)?.0;
        let keys = vec![
            self.slots.clone(),
            self.sessions.clone(),
            self.frontier.clone(),
            format!("{prefix}:dataset"),
            format!("{prefix}:started"),
            format!("{prefix}:write-epoch"),
            format!("{base}:m10-receipts"),
            format!("{base}:m10-receipt-index"),
            format!("{base}:m10-receipt-state"),
        ];
        let mut args = vec![
            id,
            values,
            payload,
            pid,
            psha,
            ppayload,
            frontier,
            "APPEND".into(),
            digest(raw.as_bytes()),
            raw,
            cap.to_string(),
        ];
        let result = runtime
            .receipt_command(
                &mut conn,
                RECEIPT,
                &keys,
                &args,
                (slot.open_ms, slot.close_ms),
            )
            .await?;
        if discard_reply {
            return Err(Failure::Unavailable);
        }
        classify_reply(&result)?;
        // Resolve by identity and reread the exact durable row/index/state. No
        // receipt acknowledgement timestamp is taken before this succeeds.
        args[7] = "LOOKUP".into();
        let looked = runtime
            .receipt_command(
                &mut conn,
                RECEIPT,
                &keys,
                &args,
                (slot.open_ms, slot.close_ms),
            )
            .await?;
        classify_reply(&looked)?;
        if looked.len() != 4 || looked[0] != "EXISTING" || looked[1..] != result[1..] {
            return Err(Failure::Conflict);
        }
        let retained: Receipt = serde_json::from_str(&looked[3]).map_err(|_| Failure::Conflict)?;
        if !retained.same_identity(&receipt)
            || digest(looked[3].as_bytes()) != looked[2]
            || !retained.valid_time(chrono::Utc::now().timestamp_millis())
        {
            return Err(Failure::Conflict);
        }
        Ok(Acknowledged {
            receipt: retained,
            receipt_id: looked[1].clone(),
            receipt_sha256: looked[2].clone(),
            persistence_acknowledged_at_ms: chrono::Utc::now().timestamp_millis(),
            reused_existing: result[0] == "EXISTING",
        })
    }
}

/// A bounded best-effort pass over already-published CURRENT Plan slots. Missing
/// evidence remains NOT_LIVE; no unbounded retry queue or maintenance operation.
#[derive(Default)]
pub(crate) struct RecoveryCursor {
    plan: String,
    next: usize,
}
impl RecoveryCursor {
    pub(crate) async fn one(
        &mut self,
        store: &Store,
        plan: &Plan,
        published: usize,
        journal: &crate::journal::Journal,
        cap: usize,
    ) -> Result<()> {
        let fingerprint = plan.fingerprint()?;
        if self.plan != fingerprint {
            self.plan = fingerprint;
            self.next = 0;
        }
        if self.next < published {
            let label = *plan
                .labels
                .get(self.next)
                .ok_or(Error::CanonicalIntegrity)?;
            store
                .record_receipt(plan, label, journal, Provenance::RecoveredContextOnly, cap)
                .await?;
            self.next += 1;
        }
        Ok(())
    }
}
impl Store {
    pub(crate) async fn record_receipt(
        &self,
        plan: &Plan,
        label: i64,
        j: &crate::journal::Journal,
        provenance: Provenance,
        cap: usize,
    ) -> Result<()> {
        use crate::journal::{Details, Event, ReceiptEvidenceFailure};
        let runtime = j.runtime().ok_or(Error::Config)?;
        // Receipt work cannot indefinitely occupy the existing shared fence or
        // delay STOP/healthy source lines. No change to the 600s recovery policy.
        let result = tokio::time::timeout(
            Duration::from_millis(250),
            self.publication_receipt(plan, label, runtime, provenance, cap),
        )
        .await;
        match result {
            Ok(Ok(ack)) => j.emit_bounded(
                Event::ReceiptPersisted,
                0,
                Details {
                    timeframe_seconds: Some(600),
                    last_open_ms: Some(label),
                    confirmed_at_ms: Some(ack.receipt.canonical_post_readback_at_ms),
                    receipt_id: Some(ack.receipt_id),
                    receipt_sha256: Some(ack.receipt_sha256),
                    receipt_acknowledged_at_ms: Some(ack.persistence_acknowledged_at_ms),
                    ..Default::default()
                },
            ),
            Ok(Err(Failure::Canonical(error))) => Err(error),
            other => j.emit_bounded(
                Event::ReceiptUnavailable,
                0,
                Details {
                    timeframe_seconds: Some(600),
                    last_open_ms: Some(label),
                    receipt_failure: Some(if matches!(other, Ok(Err(Failure::Conflict))) {
                        ReceiptEvidenceFailure::Conflict
                    } else {
                        ReceiptEvidenceFailure::Unavailable
                    }),
                    ..Default::default()
                },
            ),
        }
    }
}
