//! Continuous-only atomic identity/known-tail gate. Original canonical Lua stays literal.
//! A metadata epoch also invalidates delayed requests before an ambiguous readback
//! is declared resolved. No canonical row, hash or CAS is repaired by this gate.
use super::{data, Runtime};
use crate::{config::Config, Error, Result};
use serde::Serialize;
use std::{collections::BTreeMap, time::Duration};
#[cfg(test)]
#[derive(Default)]
pub(crate) struct TestBarrier {
    pub active: std::sync::atomic::AtomicBool,
    pub entered: tokio::sync::Notify,
    pub release: tokio::sync::Notify,
    pub wire: std::sync::Mutex<Option<WireFixture>>,
}
#[cfg(test)]
pub(crate) type WireFixture = (String, Vec<String>, Vec<String>);

#[derive(Clone, Serialize)]
pub(super) struct Witness {
    strings: BTreeMap<String, Option<String>>,
    tails: BTreeMap<String, Option<data::Token>>,
}
pub(super) struct State {
    known: Witness,
    pending: Option<Witness>,
    serial: u64,
    epoch_key: String,
    epochs: std::collections::BTreeSet<String>,
}
/// Result of advancing the Redis epoch against the exact canonical witnesses.
/// A prior match does not assert whether Redis executed an exact duplicate that
/// left all canonical witnesses unchanged. It proves old work is now fenced.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Reconciled {
    NoPending,
    MatchedPrior,
    MatchedPending,
}

pub(crate) struct Change {
    pub tail: (String, data::Token),
    pub frontier: Option<(String, String)>,
    pub ranges: Vec<(i64, i64)>,
}
const MATCH: &str = r#"
local g=cjson.decode(ARGV[#ARGV])
local function absent(v) return v==cjson.null end
local function match(w)
 for k,v in pairs(w.strings) do
  local kind=redis.call('TYPE',k).ok
  if kind~='none' and kind~='string' then return false end
  local actual=redis.call('GET',k)
  if k==g.epoch_key and g.epochs then
   local allowed=false for _,epoch in ipairs(g.epochs) do if actual==epoch then allowed=true end end
   if not allowed then return false end
  elseif absent(v) then if actual then return false end
  elseif actual~=v then return false end
 end
 for k,v in pairs(w.tails) do
  local kind=redis.call('TYPE',k).ok
  if kind~='none' and kind~='stream' then return false end
  local rows=redis.call('XREVRANGE',k,'+','-','COUNT',1)
  if absent(v) then if #rows~=0 then return false end
  else
   if #rows~=1 or rows[1][1]~=v[1] or #rows[1][2]~=4 then return false end
   local h=nil local p=nil
   for n=1,#rows[1][2],2 do
    if rows[1][2][n]=='values_sha256' then h=rows[1][2][n+1]
    elseif rows[1][2][n]=='payload' then p=rows[1][2][n+1]
    else return false end
   end
   if h~=v[2] or p~=v[3] then return false end
  end
 end
 return true
end
"#;
impl State {
    pub(super) fn new(
        c: &Config,
        d: &data::Descriptor,
        points: &BTreeMap<String, data::Point>,
        epoch: String,
        floor: Option<String>,
        archive: Option<String>,
        frontiers: BTreeMap<String, Option<String>>,
    ) -> Result<Self> {
        let mut strings = BTreeMap::from([
            (
                format!("{}:dataset", c.prefix()),
                Some(serde_json::to_string(d).map_err(|_| Error::LifecycleHold)?),
            ),
            (format!("{}:started", c.prefix()), Some(d.nonce.clone())),
            (format!("{}:retention", c.prefix()), floor),
            (format!("{}:retention-archive", c.prefix()), archive),
        ]);
        let epoch_key = format!("{}:write-epoch", c.prefix());
        strings.insert(epoch_key.clone(), Some(epoch.clone()));
        let mut tails = BTreeMap::new();
        for (lane, p) in points {
            for (suffix, token) in [("m1", &p.m1), ("m10", &p.m10), ("sessions", &p.sessions)] {
                tails.insert(format!("{}:{lane}:{suffix}", c.prefix()), token.clone());
            }
            let key = format!("{}:{lane}:m10-frontier", c.prefix());
            strings.insert(
                key.clone(),
                frontiers.get(&key).cloned().ok_or(Error::LifecycleHold)?,
            );
        }
        Ok(Self {
            known: Witness { strings, tails },
            pending: None,
            serial: 0,
            epoch_key,
            epochs: std::collections::BTreeSet::from([epoch]),
        })
    }
    fn next_epoch(&mut self, r: &Runtime) -> Result<String> {
        self.serial = self.serial.checked_add(1).ok_or(Error::Range)?;
        Ok(format!(
            "{}:{}:{}",
            r.descriptor.nonce, r.instance, self.serial
        ))
    }
    async fn validate(
        &mut self,
        r: &Runtime,
        conn: &mut redis::aio::ConnectionManager,
    ) -> Result<Reconciled> {
        let next = self.next_epoch(r)?;
        // Record the possible read-barrier effect BEFORE awaiting Redis. STOP or
        // lost response may cancel the future after SET but before Rust observes it.
        self.epochs.insert(next.clone());
        if self.epochs.len() > 2048 {
            return Err(Error::Capacity);
        }
        let meta = serde_json::to_string(
            &serde_json::json!({"before":self.known,"after":self.pending,
            "epoch_key":self.epoch_key,"next_epoch":next,"epochs":self.epochs}),
        )
        .map_err(|_| Error::LifecycleHold)?;
        let code=format!("{MATCH}\nlocal chosen=nil\nif match(g.before) then chosen='BEFORE' elseif g.after~=cjson.null and match(g.after) then chosen='AFTER' else return {{'LIFECYCLE_HOLD'}} end\nredis.call('SET',g.epoch_key,g.next_epoch);return {{chosen}}");
        let script = redis::Script::new(&code);
        let result: Vec<String> =
            tokio::time::timeout(Duration::from_secs(3), script.arg(&meta).invoke_async(conn))
                .await
                .map_err(|_| Error::RedisUnavailable)?
                .map_err(|_| Error::RedisUnavailable)?;
        #[cfg(test)]
        if r.after_read_barrier
            .active
            .swap(false, std::sync::atomic::Ordering::SeqCst)
        {
            *r.after_read_barrier.wire.lock().unwrap() = Some((code, Vec::new(), vec![meta]));
            r.after_read_barrier.entered.notify_one();
            r.after_read_barrier.release.notified().await;
        }
        let reconciled = match result.first().map(String::as_str) {
            Some("BEFORE") if self.pending.is_some() => Reconciled::MatchedPrior,
            Some("BEFORE") => Reconciled::NoPending,
            Some("AFTER") => {
                self.known = self.pending.clone().ok_or(Error::LifecycleHold)?;
                Reconciled::MatchedPending
            }
            _ => {
                r.broken_identity
                    .store(true, std::sync::atomic::Ordering::SeqCst);
                return Err(Error::LifecycleHold);
            }
        };
        self.known
            .strings
            .insert(self.epoch_key.clone(), Some(next));
        self.pending = None;
        self.epochs = std::collections::BTreeSet::from([self.epoch()?]);
        Ok(reconciled)
    }
    pub(super) fn epoch(&self) -> Result<String> {
        self.known
            .strings
            .get(&self.epoch_key)
            .cloned()
            .flatten()
            .ok_or(Error::LifecycleHold)
    }
}
fn id(s: &str) -> Result<(u64, u64)> {
    let (a, b) = s.split_once('-').ok_or(Error::CanonicalIntegrity)?;
    Ok((
        a.parse().map_err(|_| Error::CanonicalIntegrity)?,
        b.parse().map_err(|_| Error::CanonicalIntegrity)?,
    ))
}
impl Runtime {
    pub(crate) async fn validate_live(&self) -> Result<()> {
        self.reconcile_pending().await.map(|_| ())
    }
    pub(crate) async fn reconcile_pending(&self) -> Result<Reconciled> {
        let mut state = self.write_state.lock().await;
        self.validate_locked(&mut state).await
    }
    async fn validate_locked(&self, state: &mut State) -> Result<Reconciled> {
        if self
            .broken_identity
            .load(std::sync::atomic::Ordering::SeqCst)
        {
            return Err(Error::LifecycleHold);
        }
        let mut conn = data::connection(&self.config).await?;
        state.validate(self, &mut conn).await
    }
    pub(crate) async fn fenced_write(
        &self,
        conn: &mut redis::aio::ConnectionManager,
        body: &str,
        keys: &[String],
        args: &[String],
        change: Change,
        permit: Option<&crate::auth::PublicationPermit>,
    ) -> Result<Vec<String>> {
        let check_auth = || match permit {
            Some(p) => p.check_for(self),
            None if self
                .config
                .continuous
                .as_ref()
                .is_some_and(|c| c.auth_opaque_connect_recovery) =>
            {
                Err(Error::LifecycleHold)
            }
            None => Ok(()),
        };
        check_auth()?;
        let mut state = self.write_state.lock().await;
        self.validate_locked(&mut state).await?;
        check_auth()?;
        // Serializes effective policy acceptance with all commit admissions.
        // A file replacement is a proposal until this gate/monitor accepts it.
        let policy = self.accept_live_policy()?;
        if policy.disconnect(super::now())
            || change.ranges.iter().any(|(a, b)| !policy.permits(*a, *b))
        {
            return Err(Error::CalendarVeto);
        }
        let mut after = state.known.clone();
        let (stream, token) = change.tail;
        let previous = after.tails.get(&stream).ok_or(Error::LifecycleHold)?;
        if previous
            .as_ref()
            .map(|p| id(&p.0))
            .transpose()?
            .map_or(true, |old| id(&token.0).is_ok_and(|new| new > old))
        {
            after.tails.insert(stream, Some(token));
            if let Some((key, value)) = change.frontier {
                if !after.strings.contains_key(&key) {
                    return Err(Error::LifecycleHold);
                }
                after.strings.insert(key, Some(value));
            }
        }
        let next = state.next_epoch(self)?;
        after
            .strings
            .insert(state.epoch_key.clone(), Some(next.clone()));
        state.pending = Some(after.clone()); // precedes command submission; survives cancellation
        state.epochs.insert(next.clone());
        let meta=serde_json::to_string(&serde_json::json!({"before":state.known,"after":after,
            "epoch_key":state.epoch_key,"next_epoch":next,"valid_from_ms":policy.valid_from_ms,"valid_until_ms":policy.valid_until_ms,
            "windows":policy.windows,"ranges":change.ranges})).map_err(|_|Error::LifecycleHold)?;
        if meta.len() > 1024 * 1024 {
            return Err(Error::Capacity);
        }
        let code = format!(
            r#"{MATCH}
if not match(g.before) then return {{'LIFECYCLE_HOLD'}} end
local t=redis.call('TIME');local now=tonumber(t[1])*1000+math.floor(tonumber(t[2])/1000)
if now<g.valid_from_ms or now>=g.valid_until_ms then return {{'CALENDAR_VETO'}} end
for _,range in ipairs(g.ranges) do for _,w in ipairs(g.windows) do
 if w.from_ms<range[2] and range[1]<w.to_ms then return {{'CALENDAR_VETO'}} end
end end
local function original()
{body}
end
local result=original()
if result[1]=='APPENDED' or result[1]=='DUPLICATE' or result[1]=='REVISION' then
 redis.call('SET',g.epoch_key,g.next_epoch)
end
return result
"#
        );
        let script = redis::Script::new(&code);
        let mut q = redis::cmd("EVALSHA");
        q.arg(script.get_hash()).arg(keys.len());
        for k in keys {
            q.arg(k);
        }
        for a in args {
            q.arg(a);
        }
        q.arg(&meta);
        #[cfg(test)]
        if self
            .before_write
            .active
            .swap(false, std::sync::atomic::Ordering::SeqCst)
        {
            let mut wire_args = args.to_vec();
            wire_args.push(meta);
            *self.before_write.wire.lock().unwrap() =
                Some((code.clone(), keys.to_vec(), wire_args));
            self.before_write.entered.notify_one();
            self.before_write.release.notified().await;
        }
        // Do not use ScriptInvocation::invoke_async for a mutating command:
        // on NOSCRIPT it would load and resubmit without renewed admission.
        // No other error (including timeout/reply loss) permits resubmission.
        let reply: Vec<String> = tokio::time::timeout(Duration::from_secs(3), async {
            check_auth()?;
            match q.query_async(conn).await {
                Ok(reply) => Ok(reply),
                Err(e) if e.kind() == redis::ErrorKind::NoScriptError => {
                    // NOSCRIPT proves the first submission did not execute.
                    check_auth()?;
                    let loaded: String = redis::cmd("SCRIPT")
                        .arg("LOAD")
                        .arg(&code)
                        .query_async(conn)
                        .await
                        .map_err(|_| Error::RedisUnavailable)?;
                    if loaded != script.get_hash() {
                        return Err(Error::LifecycleHold);
                    }
                    #[cfg(test)]
                    if self
                        .after_write_script_load
                        .active
                        .swap(false, std::sync::atomic::Ordering::SeqCst)
                    {
                        self.after_write_script_load.entered.notify_one();
                        self.after_write_script_load.release.notified().await;
                    }
                    // New submission under the same write lock and deadline.
                    check_auth()?;
                    q.query_async(conn)
                        .await
                        .map_err(|_| Error::RedisUnavailable)
                }
                Err(_) => Err(Error::RedisUnavailable),
            }
        })
        .await
        .map_err(|_| Error::RedisUnavailable)??;
        #[cfg(test)]
        if self
            .after_write
            .active
            .swap(false, std::sync::atomic::Ordering::SeqCst)
        {
            self.after_write.entered.notify_one();
            self.after_write.release.notified().await;
        }
        if reply.first().map(String::as_str) == Some("LIFECYCLE_HOLD") {
            self.broken_identity
                .store(true, std::sync::atomic::Ordering::SeqCst);
            return Err(Error::LifecycleHold);
        }
        if reply.first().map(String::as_str) == Some("CALENDAR_VETO") {
            state.pending = None;
            return Err(Error::CalendarVeto);
        }
        state.validate(self, conn).await?;
        Ok(reply)
    }
    pub(super) async fn terminal_witness(&self) -> Result<(BTreeMap<String, data::Point>, String)> {
        let mut state = self.write_state.lock().await;
        self.validate_locked(&mut state).await?;
        let captured = data::capture_points(&self.config).await?;
        for (lane, p) in &captured {
            for (suffix, token) in [("m1", &p.m1), ("m10", &p.m10), ("sessions", &p.sessions)] {
                if state
                    .known
                    .tails
                    .get(&format!("{}:{lane}:{suffix}", self.config.prefix()))
                    != Some(token)
                {
                    return Err(Error::LifecycleHold);
                }
            }
        }
        self.validate_locked(&mut state).await?;
        Ok((captured, state.epoch()?))
    }
}
