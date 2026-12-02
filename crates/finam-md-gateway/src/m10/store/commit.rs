//! One atomic boundary: exact M1 inventory + M10 append + prefix checkpoint.
//! The M1 writer never waits for REST/semantic validation or takes this lock.
use super::*;
use crate::publication::Inventory;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Frontier {
    plan: String,
    count: usize,
    tail: String,
    chain: String,
}
#[derive(Clone)]
pub(super) struct VerifiedPrefix {
    plan: String,
    next: usize,
    chain: String,
    marker: Option<String>,
    tail: Option<(String, String, String)>,
}
fn empty_chain() -> String {
    digest(b"finam.md.m10-prefix.v1")
}
fn extend(chain: &str, t: &(String, String, String)) -> Result<String> {
    Ok(digest(
        &serde_json::to_vec(&(chain, &t.0, &t.1, digest(t.2.as_bytes())))
            .map_err(|_| Error::CanonicalIntegrity)?,
    ))
}
fn token(row: &redis::streams::StreamId) -> Result<(String, String, String)> {
    let (sha, payload) = Store::fields(row)?;
    Ok((row.id.clone(), sha, payload))
}
const COMMIT: &str = r#"
local function kind(k) return redis.call('TYPE',k).ok end
if (kind(KEYS[1])~='none' and kind(KEYS[1])~='stream') or
   (kind(KEYS[2])~='none' and kind(KEYS[2])~='stream') or
   (kind(KEYS[3])~='none' and kind(KEYS[3])~='string') then return {'CORRUPT'} end
local function fields(row)
 if #row[2]~=4 then return nil,nil end
 local sha=nil local payload=nil
 for i=1,#row[2],2 do
  if row[2][i]=='values_sha256' then sha=row[2][i+1]
  elseif row[2][i]=='payload' then payload=row[2][i+1]
  else return nil,nil end
 end
 return sha,payload
end
local old=redis.call('XRANGE',KEYS[1],ARGV[1],ARGV[1],'COUNT',1)
if #old>0 then
 local h,p=fields(old[1])
 if not h or not p then return {'CORRUPT'} end
 if h==ARGV[2] then return {'DUPLICATE'} else return {'REVISION'} end
end
local tail=redis.call('XREVRANGE',KEYS[1],'+','-','COUNT',1)
if #tail==0 then
 if ARGV[7]~='' then return {'PROJECTION_CHANGED'} end
else
 local h,p=fields(tail[1])
 if not h or not p then return {'CORRUPT'} end
 if tail[1][1]~=ARGV[7] or h~=ARGV[8] or p~=ARGV[9] then return {'PROJECTION_CHANGED'} end
end
local checkpoint=redis.call('GET',KEYS[3])
if (checkpoint or '')~=ARGV[6] then return {'PROJECTION_CHANGED'} end
local known=redis.call('XRANGE',KEYS[2],ARGV[4],ARGV[5],'COUNT',11)
local count=tonumber(ARGV[11])
if #known~=count then return {'INVENTORY_CHANGED'} end
for i=1,#known do
 local h,p=fields(known[i])
 if not h or not p then return {'CORRUPT'} end
 local at=12+(i-1)*3
 if known[i][1]~=ARGV[at] or h~=ARGV[at+1] or p~=ARGV[at+2] then return {'INVENTORY_CHANGED'} end
end
redis.call('SET',KEYS[3],ARGV[10])
redis.call('XADD',KEYS[1],ARGV[1],'values_sha256',ARGV[2],'payload',ARGV[3])
return {'APPENDED'}
"#;
impl Store {
    async fn prefix(&self, plan: &Plan) -> Result<VerifiedPrefix> {
        plan.validate()?;
        let fp = plan.fingerprint()?;
        let mut cache = self.cache.lock().await;
        if let Some(p) = &*cache {
            if p.plan == fp {
                return Ok(p.clone());
            }
        }
        let mut c = self.source.connection();
        let day_end = plan
            .day_start_ms
            .checked_add(86400000)
            .ok_or(Error::Range)?;
        let mut q = redis::pipe();
        q.atomic()
            .cmd("XRANGE")
            .arg(&self.slots)
            .arg(format!("{}-0", plan.day_start_ms))
            .arg(format!("{}-0", day_end - 1))
            .arg("COUNT")
            .arg(145)
            .cmd("XREVRANGE")
            .arg(&self.slots)
            .arg("+")
            .arg("-")
            .arg("COUNT")
            .arg(1)
            .cmd("GET")
            .arg(&self.frontier);
        let (rows, tail, marker): (
            redis::streams::StreamRangeReply,
            redis::streams::StreamRangeReply,
            Option<String>,
        ) = tokio::time::timeout(Duration::from_secs(3), q.query_async(&mut c))
            .await
            .map_err(|_| Error::RedisUnavailable)?
            .map_err(|e: redis::RedisError| {
                if e.code() == Some("WRONGTYPE") {
                    Error::CanonicalIntegrity
                } else {
                    Error::RedisUnavailable
                }
            })?;
        if rows.ids.len() > plan.labels.len() {
            return Err(Error::CanonicalIntegrity);
        }
        let mut chain = empty_chain();
        for (row, label) in rows.ids.iter().zip(&plan.labels) {
            let s = self.decode_slot(row)?;
            s.validate(plan)?;
            if s.open_ms != *label {
                return Err(Error::CanonicalIntegrity);
            }
            chain = extend(&chain, &token(row)?)?;
        }
        let tail = tail.ids.first().map(token).transpose()?;
        if let Some((_, _, payload)) = &tail {
            let s: Slot = serde_json::from_str(payload).map_err(|_| Error::CanonicalIntegrity)?;
            if s.day_start_ms > plan.day_start_ms {
                return Err(Error::CanonicalIntegrity);
            }
        }
        let next = rows.ids.len();
        match marker
            .as_ref()
            .map(|s| serde_json::from_str::<Frontier>(s))
            .transpose()
            .map_err(|_| Error::CanonicalIntegrity)?
        {
            Some(m) if m.plan == fp => {
                if m.count != next
                    || m.chain != chain
                    || tail.as_ref().map(|t| t.0.as_str()) != Some(m.tail.as_str())
                    || rows.ids.last().map(|r| r.id.as_str()) != Some(m.tail.as_str())
                {
                    return Err(Error::CanonicalIntegrity);
                }
            }
            Some(m) => {
                if next != 0 || tail.as_ref().map(|t| t.0.as_str()) != Some(m.tail.as_str()) {
                    return Err(Error::CanonicalIntegrity);
                }
                let tail: Slot =
                    serde_json::from_str(&tail.as_ref().ok_or(Error::CanonicalIntegrity)?.2)
                        .map_err(|_| Error::CanonicalIntegrity)?;
                if tail.day_start_ms >= plan.day_start_ms || tail.plan_sha256 != m.plan {
                    return Err(Error::CanonicalIntegrity);
                }
            }
            None => {
                if next != 0 || tail.is_some() {
                    return Err(Error::CanonicalIntegrity);
                }
            }
        }
        let p = VerifiedPrefix {
            plan: fp,
            next,
            chain,
            marker,
            tail,
        };
        *cache = Some(p.clone());
        Ok(p)
    }
    pub(crate) async fn next_index(&self, plan: &Plan) -> Result<usize> {
        Ok(self.prefix(plan).await?.next)
    }

    pub(crate) async fn commit_slot(
        &self,
        s: &Slot,
        plan: &Plan,
        inventory: Inventory,
    ) -> Result<Published> {
        self.source.validate_live().await?;
        let result = self.commit_inner(s, plan, inventory).await;
        if result.is_err() {
            *self.cache.lock().await = None;
        }
        result
    }
    async fn commit_inner(&self, s: &Slot, plan: &Plan, inventory: Inventory) -> Result<Published> {
        s.validate(plan)?;
        let prior = self.prefix(plan).await?;
        let index = plan
            .labels
            .iter()
            .position(|l| *l == s.open_ms)
            .ok_or(Error::CanonicalIntegrity)?;
        let id = format!("{}-0", s.open_ms);
        let sha = s.fingerprint()?;
        if index < prior.next {
            let rows = self.rows(&self.slots, &id, &id, false, 1).await?;
            let retained = self.decode_slot(rows.first().ok_or(Error::CanonicalIntegrity)?)?;
            retained.validate(plan)?;
            return if retained.fingerprint() == Ok(sha) {
                Ok(Published::ExactDuplicate)
            } else {
                Err(Error::CanonicalIntegrity)
            };
        }
        if index != prior.next || inventory.start != s.open_ms || inventory.end != s.close_ms {
            return Err(Error::CanonicalIntegrity);
        }
        s.compare_known(&inventory.rows)?;
        let payload = serde_json::to_string(s).map_err(|_| Error::CanonicalIntegrity)?;
        let current = (id.clone(), sha.clone(), payload.clone());
        let chain = extend(&prior.chain, &current)?;
        let marker = serde_json::to_string(&Frontier {
            plan: prior.plan.clone(),
            count: prior.next + 1,
            tail: id.clone(),
            chain: chain.clone(),
        })
        .map_err(|_| Error::CanonicalIntegrity)?;
        let tail = prior.tail.clone().unwrap_or_default();
        let mut args = vec![
            id.clone(),
            sha.clone(),
            payload.clone(),
            format!("{}-0", s.open_ms),
            format!("{}-0", s.close_ms - 1),
            prior.marker.clone().unwrap_or_default(),
            tail.0,
            tail.1,
            tail.2,
            marker.clone(),
            inventory.tokens.len().to_string(),
        ];
        for (id, hash, bytes) in inventory.tokens {
            args.extend([id, hash, bytes]);
        }
        let mut c = self.source.connection();
        let reply = self
            .source
            .invoke(
                COMMIT,
                &[
                    self.slots.clone(),
                    self.source.stream_key().to_owned(),
                    self.frontier.clone(),
                ],
                &args,
                crate::continuous::fence::Change {
                    tail: (self.slots.clone(), current.clone()),
                    frontier: Some((self.frontier.clone(), marker.clone())),
                    ranges: vec![(s.open_ms, s.close_ms)],
                },
            )
            .await?;
        let outcome = match reply.first().map(String::as_str) {
            Some("APPENDED") => Published::Appended,
            Some("DUPLICATE") => {
                *self.cache.lock().await = None;
                self.prefix(plan).await?;
                Published::ExactDuplicate
            }
            Some("INVENTORY_CHANGED") => return Err(Error::InventoryChanged),
            Some("PROJECTION_CHANGED") => return Err(Error::ProjectionChanged),
            _ => return Err(Error::CanonicalIntegrity),
        };
        let rows = self.rows(&self.slots, &id, &id, false, 1).await?;
        let row = rows.first().ok_or(Error::CanonicalIntegrity)?;
        let retained = self.decode_slot(row)?;
        retained.validate(plan)?;
        if retained.fingerprint() != Ok(sha) {
            return Err(Error::CanonicalIntegrity);
        }
        if outcome == Published::Appended {
            let actual: Option<String> = tokio::time::timeout(
                Duration::from_secs(3),
                redis::cmd("GET").arg(&self.frontier).query_async(&mut c),
            )
            .await
            .map_err(|_| Error::RedisUnavailable)?
            .map_err(|_| Error::RedisUnavailable)?;
            if actual.as_deref() != Some(marker.as_str()) {
                return Err(Error::ProjectionChanged);
            }
            if token(row)? != current {
                return Err(Error::CanonicalIntegrity);
            }
            *self.cache.lock().await = Some(VerifiedPrefix {
                plan: prior.plan,
                next: prior.next + 1,
                chain,
                marker: Some(marker),
                tail: Some(current),
            });
        }
        Ok(outcome)
    }
}
