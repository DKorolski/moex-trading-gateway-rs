//! Additional read-only branch for the successor WP-B envelope. No automatic
//! branch downgrade, init, marker writes, ACK, spawn or substitute for main.
use super::{
    check_policy, data, disk::Disk, hash, maintenance, now, operations, veto, Attempt, Hold,
};
use crate::{config::Config, Error, Result};
use serde::Serialize;
use std::{collections::BTreeMap, time::Duration};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StartBranch {
    FreshInitialized,
    Resume,
}

#[derive(Debug, Serialize)]
pub struct StartReadiness {
    schema: &'static str,
    outcome: &'static str,
    dataset: String,
    branch: StartBranch,
    redis_run_id: String,
    gateway_started_by_helper: bool,
    orders: bool,
}

fn need(ok: bool) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(Error::LifecycleHold)
    }
}

fn exact_hex(s: &str, len: usize) -> bool {
    s.len() == len
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

async fn run_id(c: &Config, conn: &mut redis::aio::ConnectionManager) -> Result<String> {
    let redis::ConnectionAddr::Tcp(_, port) = redis::Client::open(c.redis_url.as_str())
        .map_err(|_| Error::Config)?
        .get_connection_info()
        .addr
    else {
        return Err(Error::Config);
    };
    let raw: String = redis::cmd("INFO")
        .arg("server")
        .query_async(conn)
        .await
        .map_err(|_| Error::RedisUnavailable)?;
    need(raw.len() <= 65536)?;
    let mut fields = BTreeMap::new();
    for (name, value) in raw.lines().filter_map(|line| line.split_once(':')) {
        need(fields.insert(name, value).is_none())?;
    }
    need(
        fields.get("tcp_port") == Some(&port.to_string().as_str())
            && fields.get("redis_mode") == Some(&"standalone"),
    )?;
    let id = fields.get("run_id").ok_or(Error::LifecycleHold)?;
    need(exact_hex(id, 40))?;
    Ok((*id).into())
}

async fn persistence(c: &Config, conn: &mut redis::aio::ConnectionManager) -> Result<()> {
    let info = data::info(c, conn).await?;
    for key in [
        "loading",
        "async_loading",
        "aof_rewrite_in_progress",
        "aof_pending_rewrite",
        "aof_rewrite_scheduled",
    ] {
        need(info.get(key).map(String::as_str) == Some("0"))?;
    }
    Ok(())
}

pub async fn check_start_readiness(c: &Config, branch: StartBranch) -> Result<StartReadiness> {
    let work = async {
        c.validate()?;
        need(c.continuous.is_some() && c.instruments.len() == 1)?;
        let guard = Disk::exclusive_reader(c)?;
        let policy = veto::Policy::load(c, now())?;
        check_policy(&guard, &policy)?;
        if policy.disconnect(now()) || !policy.permits(now(), now() + 1) {
            return Err(Error::CalendarVeto);
        }
        let policy_hash = hash(&policy)?;
        let descriptor = data::read_descriptor(c, &guard)?;
        need(exact_hex(&descriptor.nonce, 64))?;
        let initializing: data::Descriptor = guard.read("initializing.json")?;
        need(descriptor == initializing)?;
        let attempt = match branch {
            StartBranch::FreshInitialized => {
                // Real initialize leaves initializing.json as the matching
                // receipt. Any other state file signals a non-fresh operation.
                let mut seen = std::collections::BTreeSet::new();
                for entry in std::fs::read_dir(&guard.root).map_err(|_| Error::InputFile)? {
                    let name = entry
                        .map_err(|_| Error::InputFile)?
                        .file_name()
                        .into_string()
                        .map_err(|_| Error::InputFile)?;
                    need(matches!(
                        name.as_str(),
                        "writer.lock" | "dataset.json" | "initializing.json"
                    ))?;
                    seen.insert(name);
                }
                need(seen.len() == 3)?;
                None
            }
            StartBranch::Resume => {
                need(
                    !maintenance::blocked(&guard)?
                        && !operations::blocked(&guard)?
                        && !super::operator_pending(&guard)?
                        && !guard.exists("operator-pending.json")?
                        && !guard.exists("retention.json")?
                        && !guard.exists("maintenance.json")?,
                )?;
                let holds: BTreeMap<String, Hold> = if guard.exists("holds.json")? {
                    guard.read("holds.json")?
                } else {
                    BTreeMap::new()
                };
                let a: Attempt = guard.read("attempt.json")?;
                need(
                    holds.is_empty()
                        && a.schema == "finam.md.continuous-attempt.v1"
                        && a.phase == "terminal"
                        && a.orderly
                        && a.reason.is_none()
                        && a.holds_hash == hash(&holds)?
                        && exact_hex(&a.instance, 64),
                )?;
                if guard.exists("operator-approval.json")?
                    || guard.exists("operator-receipt.json")?
                {
                    let approval: serde_json::Value = guard.read("operator-approval.json")?;
                    let receipt: serde_json::Value = guard.read("operator-receipt.json")?;
                    need(
                        approval["schema"] == "finam.md.operator-approval.v1"
                            && approval["dataset"] == c.run_id
                            && receipt["schema"] == "finam.md.operator-receipt.v1"
                            && receipt["phase"] == "terminal"
                            && receipt["approval_sha256"]
                                == guard.raw_hash("operator-approval.json")?
                            && receipt["attempt_sha256"]
                                .as_str()
                                .is_some_and(|s| exact_hex(s, 64)),
                    )?;
                }
                Some(a)
            }
        };
        let mut conn = data::connection(c).await?;
        let first = run_id(c, &mut conn).await?;
        persistence(c, &mut conn).await?;
        let prefix = c.prefix();
        let key = |n: &str| format!("{prefix}:{n}");
        let raw_descriptor =
            serde_json::to_string(&descriptor).map_err(|_| Error::LifecycleHold)?;
        need(data::get(&mut conn, &key("dataset")).await?.as_deref() == Some(&raw_descriptor))?;
        let started = data::get(&mut conn, &key("started")).await?;
        let epoch = data::get(&mut conn, &key("write-epoch")).await?;
        need(
            data::get(&mut conn, &key("retention")).await?.is_none()
                && data::get(&mut conn, &key("retention-archive"))
                    .await?
                    .is_none(),
        )?;
        let lane = c.instruments[0].symbol().to_ascii_lowercase();
        if let Some(a) = attempt {
            let mut parts = a.epoch.as_deref().ok_or(Error::LifecycleHold)?.split(':');
            need(
                parts.next() == Some(&descriptor.nonce)
                    && parts.next() == Some(&a.instance)
                    && parts
                        .next()
                        .is_some_and(|s| s.parse::<u64>().is_ok_and(|v| v > 0))
                    && parts.next().is_none(),
            )?;
            need(started.as_deref() == Some(&descriptor.nonce) && epoch == a.epoch)?;
            // Exact terminal tails: no rewrite or unaccounted advance. Full
            // canonical/Plan audit still runs in the real main process.
            need(hash(&data::capture_points(c).await?)? == hash(&a.points)?)?;
        } else {
            need(
                started.is_none()
                    && epoch.as_deref() == Some(&format!("{}:init", descriptor.nonce)),
            )?;
            for suffix in ["m1", "m10", "sessions", "m10-frontier"] {
                let k = key(&format!("{lane}:{suffix}"));
                let kind: String = redis::cmd("TYPE")
                    .arg(k)
                    .query_async(&mut conn)
                    .await
                    .map_err(|_| Error::CanonicalIntegrity)?;
                need(kind == "none")?;
            }
        }
        need(
            data::get(&mut conn, &key("dataset")).await?.as_deref() == Some(&raw_descriptor)
                && data::get(&mut conn, &key("started")).await? == started
                && data::get(&mut conn, &key("write-epoch")).await? == epoch,
        )?;
        persistence(c, &mut conn).await?;
        need(first == run_id(c, &mut conn).await?)?;
        let policy_after = veto::Policy::load(c, now())?;
        check_policy(&guard, &policy_after)?;
        need(
            hash(&policy_after)? == policy_hash
                && !policy_after.disconnect(now())
                && policy_after.permits(now(), now() + 1),
        )?;
        Ok(StartReadiness {
            schema: "finam.md.start-readiness.v1",
            outcome: "PASS",
            dataset: c.run_id.clone(),
            branch,
            redis_run_id: first,
            gateway_started_by_helper: false,
            orders: false,
        })
    };
    tokio::time::timeout(Duration::from_secs(8), work)
        .await
        .map_err(|_| Error::RedisUnavailable)?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        continuous::{
            focused::row,
            instance_token,
            tests::{config, policy, prepare_redis, Directory},
            Runtime,
        },
        publication::Publisher,
    };
    use std::{collections::BTreeMap, os::unix::fs::PermissionsExt};

    async fn fixture(instrument: broker_finam::ShadowInstrument) -> (Directory, Config) {
        let parent = Directory::new();
        let mut c = config(&parent, std::env::var("FINAM_MD_TEST_REDIS_URL").unwrap());
        if instrument == broker_finam::ShadowInstrument::Rih7 {
            c.run_id = crate::config::RIH7_DATASET.into();
        }
        c.instruments = vec![instrument];
        let state = parent.0.join("state");
        std::fs::create_dir(&state).unwrap();
        std::fs::set_permissions(&state, std::fs::Permissions::from_mode(0o700)).unwrap();
        c.continuous.as_mut().unwrap().state_dir = state;
        policy(&c, serde_json::json!([]));
        prepare_redis(&c).await;
        data::initialize(&c).await.unwrap();
        (parent, c)
    }

    fn files(c: &Config) -> BTreeMap<String, Vec<u8>> {
        let dir = &c.continuous.as_ref().unwrap().state_dir;
        std::fs::read_dir(dir)
            .unwrap()
            .map(|file| {
                let f = file.unwrap();
                (
                    f.file_name().into_string().unwrap(),
                    std::fs::read(f.path()).unwrap(),
                )
            })
            .collect()
    }

    #[tokio::test]
    #[ignore = "requires disposable local Redis"]
    async fn rih7_wpb_init_real_start_and_resume_read_only() {
        let (_root, c) = fixture(broker_finam::ShadowInstrument::Rih7).await;
        let prefix = c.prefix();
        let mut conn = data::connection(&c).await.unwrap();
        let started_key = format!("{prefix}:started");
        let epoch_key = format!("{prefix}:write-epoch");
        let initial = files(&c);
        let e = data::get(&mut conn, &epoch_key).await.unwrap();
        assert!(data::get(&mut conn, &started_key).await.unwrap().is_none());
        assert_eq!(
            check_start_readiness(&c, StartBranch::FreshInitialized)
                .await
                .unwrap()
                .branch,
            StartBranch::FreshInitialized
        );
        assert!(check_start_readiness(&c, StartBranch::Resume)
            .await
            .is_err());
        assert_eq!(files(&c), initial);
        assert_eq!(data::get(&mut conn, &epoch_key).await.unwrap(), e);
        assert!(data::get(&mut conn, &started_key).await.unwrap().is_none());
        let r = Runtime::open(&c, instance_token(&c).unwrap())
            .await
            .unwrap();
        assert!(data::get(&mut conn, &started_key).await.unwrap().is_some());
        assert_eq!(
            check_start_readiness(&c, StartBranch::Resume).await.err(),
            Some(Error::LifecycleHold)
        );
        let p = Publisher::connect(&c.redis_url, &prefix, c.instruments[0])
            .await
            .unwrap()
            .with_runtime(Some(r.clone()));
        let expected = row(c.instruments[0], now() - 120000);
        p.publish(&expected).await.unwrap();
        drop(p);
        r.finish(true, false).await.unwrap();
        drop(r);
        let finished = files(&c);
        let final_epoch = data::get(&mut conn, &epoch_key).await.unwrap();
        assert!(check_start_readiness(&c, StartBranch::FreshInitialized)
            .await
            .is_err());
        assert_eq!(
            check_start_readiness(&c, StartBranch::Resume)
                .await
                .unwrap()
                .branch,
            StartBranch::Resume
        );
        assert_eq!(files(&c), finished);
        assert_eq!(data::get(&mut conn, &epoch_key).await.unwrap(), final_epoch);
        let r = Runtime::open(&c, instance_token(&c).unwrap())
            .await
            .unwrap();
        let p = Publisher::connect(&c.redis_url, &prefix, c.instruments[0])
            .await
            .unwrap()
            .with_runtime(Some(r.clone()));
        assert_eq!(p.checkpoint().await.unwrap(), Some(expected));
        for key in [
            "finam_md_v1:continuous-v1:riz6:m1",
            &format!("{prefix}:riz6:m1"),
        ] {
            let exists: bool = redis::cmd("EXISTS")
                .arg(key)
                .query_async(&mut conn)
                .await
                .unwrap();
            assert!(!exists);
        }
        drop(p);
        r.finish(true, false).await.unwrap();
    }

    #[tokio::test]
    #[ignore = "requires disposable local Redis"]
    async fn wpb_fresh_refuses_foreign_epoch_started_and_nonempty_expected_keys() {
        for field in [
            "dataset",
            "write-epoch",
            "started",
            "retention",
            "retention-archive",
            "riz6:m1",
            "riz6:m10",
            "riz6:sessions",
            "riz6:m10-frontier",
        ] {
            let (_root, c) = fixture(broker_finam::ShadowInstrument::Riz6).await;
            let mut conn = data::connection(&c).await.unwrap();
            let k = format!("{}:{field}", c.prefix());
            if field == "started" {
                let d = data::read_descriptor(&c, &Disk::reader(&c).unwrap()).unwrap();
                let _: () = redis::cmd("SET")
                    .arg(&k)
                    .arg(d.nonce)
                    .query_async(&mut conn)
                    .await
                    .unwrap();
            } else if field.starts_with("riz6:") && !field.ends_with("frontier") {
                let _: String = redis::cmd("XADD")
                    .arg(&k)
                    .arg("*")
                    .arg("fixture")
                    .arg("unadmitted")
                    .query_async(&mut conn)
                    .await
                    .unwrap();
            } else {
                let _: () = redis::cmd("SET")
                    .arg(&k)
                    .arg("foreign")
                    .query_async(&mut conn)
                    .await
                    .unwrap();
            }
            let before = files(&c);
            assert_eq!(
                check_start_readiness(&c, StartBranch::FreshInitialized)
                    .await
                    .err(),
                Some(Error::LifecycleHold),
                "{field}"
            );
            assert_eq!(files(&c), before, "{field}");
        }
    }

    #[tokio::test]
    #[ignore = "requires disposable local Redis"]
    async fn wpb_fresh_refuses_prior_attempt_lost_receipt_and_pending_even_if_redis_unchanged() {
        for file in [
            "attempt.json",
            "holds.json",
            "operator-pending.json",
            "initializing.json",
        ] {
            let (_root, c) = fixture(broker_finam::ShadowInstrument::Riz6).await;
            let p = c.continuous.as_ref().unwrap().state_dir.join(file);
            if file == "initializing.json" {
                std::fs::remove_file(p).unwrap();
            } else {
                let d = Disk::lock(&c, false).unwrap();
                d.write(file, &serde_json::json!({}), true).unwrap();
            }
            assert!(
                check_start_readiness(&c, StartBranch::FreshInitialized)
                    .await
                    .is_err(),
                "{file}"
            );
        }
    }

    #[tokio::test]
    #[ignore = "requires disposable local Redis"]
    async fn wpb_resume_refuses_started_mismatch_epoch_mismatch_and_changed_terminal_tail() {
        for field in ["started", "write-epoch", "riz6:m1"] {
            let (_root, c) = fixture(broker_finam::ShadowInstrument::Riz6).await;
            let r = Runtime::open(&c, instance_token(&c).unwrap())
                .await
                .unwrap();
            r.finish(true, false).await.unwrap();
            drop(r);
            let k = format!("{}:{field}", c.prefix());
            let mut conn = data::connection(&c).await.unwrap();
            if field == "riz6:m1" {
                let _: String = redis::cmd("XADD")
                    .arg(k)
                    .arg("*")
                    .arg("values_sha256")
                    .arg("drift")
                    .arg("payload")
                    .arg("drift")
                    .query_async(&mut conn)
                    .await
                    .unwrap();
            } else {
                let _: () = redis::cmd("SET")
                    .arg(k)
                    .arg("foreign")
                    .query_async(&mut conn)
                    .await
                    .unwrap();
            }
            assert!(
                check_start_readiness(&c, StartBranch::Resume)
                    .await
                    .is_err(),
                "{field}"
            );
            assert!(
                check_start_readiness(&c, StartBranch::FreshInitialized)
                    .await
                    .is_err(),
                "{field}"
            );
        }
    }
}
