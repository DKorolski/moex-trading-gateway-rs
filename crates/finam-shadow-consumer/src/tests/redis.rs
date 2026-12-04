//! Owned disposable Redis only; never FINAM or the operating gateway.
use super::*;
use crate::{
    config::Config,
    reader::{ReadError, Reader},
    runtime,
};
use redis::{aio::MultiplexedConnection, AsyncCommands};
use std::sync::atomic::AtomicUsize;

struct Fixture {
    admin: MultiplexedConnection,
    binding: Binding,
    descriptor: String,
    reader_url: String,
    user: String,
}
impl Fixture {
    async fn new() -> Self {
        let url = std::env::var("FINAM_CONSUMER_TEST_REDIS_URL")
            .expect("owned disposable Redis URL required");
        let client = redis::Client::open(url.as_str()).unwrap();
        let info = client.get_connection_info().clone();
        assert!(
            matches!(info.addr,redis::ConnectionAddr::Tcp(ref host,port) if host=="127.0.0.1"&&port!=6397)
        );
        assert_eq!(info.redis.db, 15);
        let mut admin = client.get_multiplexed_async_connection().await.unwrap();
        static N: AtomicUsize = AtomicUsize::new(0);
        let dataset = format!(
            "consumer-fixture-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        );
        let descriptor=json!({"schema":"finam.md.dataset.v1","dataset":dataset,"binding":"a".repeat(64),"nonce":"b".repeat(64)}).to_string();
        let binding = Binding {
            dataset: dataset.clone(),
            binding_sha256: "a".repeat(64),
            nonce: "b".repeat(64),
            descriptor_sha256: digest(descriptor.as_bytes()),
        };
        let user = format!("reader_{dataset}");
        let password = "dummy-fixture-reader-not-a-real-credential";
        let root = format!("finam_md_v1:{dataset}");
        let _: () = redis::cmd("ACL")
            .arg("SETUSER")
            .arg(&user)
            .arg("reset")
            .arg("on")
            .arg(format!(">{password}"))
            .arg("-@all")
            .arg("+ping")
            .arg("+select")
            .arg("+get")
            .arg("+xrange")
            .arg("+xrevrange")
            .arg("+multi")
            .arg("+exec")
            .arg(format!("~{root}:dataset"))
            .arg(format!("~{root}:started"))
            .arg(format!("~{root}:imoexf:m10-frontier"))
            .arg(format!("~{root}:imoexf:m10"))
            .arg(format!("~{root}:imoexf:sessions"))
            .query_async(&mut admin)
            .await
            .unwrap();
        let redis::ConnectionAddr::Tcp(_, port) = info.addr else {
            unreachable!()
        };
        let reader_url = format!("redis://{user}:{password}@127.0.0.1:{port}/15");
        Self {
            admin,
            binding,
            descriptor,
            reader_url,
            user,
        }
    }
    fn root(&self) -> String {
        format!("finam_md_v1:{}", self.binding.dataset)
    }
    fn rebind(&self, mut raw: DayExport) -> DayExport {
        raw.descriptor_payload = self.descriptor.clone();
        raw.started = self.binding.nonce.clone();
        raw
    }
    async fn seed(&mut self, raw: DayExport) {
        let root = self.root();
        let mut pipe = redis::pipe();
        pipe.atomic()
            .cmd("SET")
            .arg(format!("{root}:dataset"))
            .arg(&self.descriptor)
            .ignore()
            .cmd("SET")
            .arg(format!("{root}:started"))
            .arg(&self.binding.nonce)
            .ignore();
        for (suffix, rows) in [("sessions", raw.sessions), ("m10", raw.slots)] {
            for e in rows {
                let exists: Vec<(String, Vec<String>)> = redis::cmd("XRANGE")
                    .arg(format!("{root}:imoexf:{suffix}"))
                    .arg(&e.id)
                    .arg(&e.id)
                    .query_async(&mut self.admin)
                    .await
                    .unwrap();
                if exists.is_empty() {
                    pipe.cmd("XADD")
                        .arg(format!("{root}:imoexf:{suffix}"))
                        .arg(&e.id)
                        .arg("values_sha256")
                        .arg(e.values_sha256)
                        .arg("payload")
                        .arg(e.payload)
                        .ignore();
                }
            }
        }
        if let Some(f) = raw.frontier {
            pipe.cmd("SET")
                .arg(format!("{root}:imoexf:m10-frontier"))
                .arg(f)
                .ignore();
        }
        let _: () = pipe.query_async(&mut self.admin).await.unwrap();
    }
    fn config(&self, dir: &Directory) -> Config {
        let days = expected();
        Config {
            schema: "finam.imoexf.reference-consumer.v1".into(),
            identity: Identity {
                binding: self.binding.clone(),
                ..identity(Profile::WeekdayOnly)
            },
            redis_secret_file: dir.0.join("redis.url"),
            state_file: dir.state(),
            first_model_day: target(),
            calendar_sha256: digest(&serde_json::to_vec(&days).unwrap()),
            expected_sessions: days,
            poll_ms: 1000,
            max_db_bytes: 64 * 1024 * 1024,
        }
    }
    async fn cleanup(mut self) {
        let root = self.root();
        for key in [
            "dataset",
            "started",
            "imoexf:sessions",
            "imoexf:m10",
            "imoexf:m10-frontier",
        ] {
            let _: usize = self.admin.del(format!("{root}:{key}")).await.unwrap();
        }
        let _: usize = redis::cmd("ACL")
            .arg("DELUSER")
            .arg(self.user)
            .query_async(&mut self.admin)
            .await
            .unwrap();
    }
    /// Fault injection only in this owned fixture. Keep other days and restore
    /// both streams atomically, permitting a *valid* conflicting old snapshot.
    async fn replace_day(&mut self, day: NaiveDate, replacement: DayExport) {
        let root = self.root();
        let start = ms(day, 0, 0);
        let end = start + 86400000;
        let mut pipe = redis::pipe();
        pipe.atomic();
        for (suffix, new) in [
            ("sessions", replacement.sessions),
            ("m10", replacement.slots),
        ] {
            let key = format!("{root}:imoexf:{suffix}");
            let rows: Vec<(String, Vec<String>)> = redis::cmd("XRANGE")
                .arg(&key)
                .arg("-")
                .arg("+")
                .query_async(&mut self.admin)
                .await
                .unwrap();
            let mut entries: Vec<Entry> = rows
                .into_iter()
                .filter_map(|(id, f)| {
                    let t: i64 = id.split('-').next().unwrap().parse().unwrap();
                    if start <= t && t < end {
                        None
                    } else {
                        let fields: std::collections::BTreeMap<_, _> = f
                            .chunks_exact(2)
                            .map(|p| (p[0].clone(), p[1].clone()))
                            .collect();
                        Some(Entry {
                            id,
                            values_sha256: fields["values_sha256"].clone(),
                            payload: fields["payload"].clone(),
                        })
                    }
                })
                .collect();
            entries.extend(new);
            entries.sort_by_key(|e| {
                let mut p = e.id.split('-');
                (
                    p.next().unwrap().parse::<i64>().unwrap(),
                    p.next().unwrap().parse::<i64>().unwrap(),
                )
            });
            pipe.cmd("DEL").arg(&key).ignore();
            for e in entries {
                pipe.cmd("XADD")
                    .arg(&key)
                    .arg(e.id)
                    .arg("values_sha256")
                    .arg(e.values_sha256)
                    .arg("payload")
                    .arg(e.payload)
                    .ignore();
            }
        }
        let _: () = pipe.query_async(&mut self.admin).await.unwrap();
    }
}

#[tokio::test]
#[ignore = "owned disposable Redis only"]
async fn redis_cached_wait_session_cannot_rebind_warmup_at_transition() {
    cached_wait_session_transition(1).await;
}

#[tokio::test]
#[ignore = "owned disposable Redis only"]
async fn redis_cached_wait_session_cannot_hide_known_eod_loss() {
    cached_wait_session_transition(2).await;
}

#[tokio::test]
#[ignore = "owned disposable Redis only"]
async fn redis_cached_wait_session_unchanged_transition_and_same_day_cache() {
    cached_wait_session_transition(0).await;
}

fn committed_rows(dir: &Directory) -> Vec<Vec<rusqlite::types::Value>> {
    let db = rusqlite::Connection::open_with_flags(
        dir.state(),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let mut rows = vec![];
    for sql in [
        "SELECT * FROM sessions ORDER BY day",
        "SELECT * FROM inputs ORDER BY day,slot_index",
    ] {
        let mut q = db.prepare(sql).unwrap();
        let n = q.column_count();
        rows.extend(
            q.query_map([], |r| (0..n).map(|i| r.get(i)).collect())
                .unwrap()
                .map(Result::unwrap),
        );
    }
    rows
}

async fn cached_wait_session_transition(fault: u8) {
    let mut f = Fixture::new().await;
    for d in [date("2026-11-27"), date("2026-11-30"), target()] {
        f.seed(export(d, 102, true, None)).await;
    }
    let dir = Directory::new();
    let mut c = f.config(&dir);
    let next = target() + Duration::days(1);
    c.expected_sessions.push(next);
    c.calendar_sha256 = digest(&serde_json::to_vec(&c.expected_sessions).unwrap());
    let mut journal = Journal::create(&dir.state(), c.identity.clone()).unwrap();
    journal.start().unwrap();
    let mut reader = Reader::new(f.reader_url.clone(), f.binding.clone()).unwrap();
    runtime::tick(&c, &mut reader, &mut journal, target())
        .await
        .unwrap();
    assert_eq!(journal.latest_day().unwrap(), Some((target(), true)));
    let wait = runtime::tick(&c, &mut reader, &mut journal, target())
        .await
        .unwrap();
    assert_eq!(wait["readiness"], "WAIT_SESSION");
    let connection = reader.connection_generation().await.unwrap();
    assert!(!journal.authority_check_due(connection));
    let before = committed_rows(&dir);
    match fault {
        1 => {
            let d = date("2026-11-30");
            assert!(
                !journal.contains_day(d).unwrap(),
                "warmup has no own session row"
            );
            f.replace_day(
                d,
                export_prices(d, 102, true, None, Some(&vec!["100.5"; 102])),
            )
            .await;
        }
        2 => {
            let _: usize = redis::cmd("XDEL")
                .arg(format!("{}:imoexf:sessions", f.root()))
                .arg(format!("{}-1", ms(target(), 0, 0)))
                .query_async(&mut f.admin)
                .await
                .unwrap();
        }
        _ => {}
    }
    f.seed(export(next, 2, false, None)).await;
    let result = runtime::tick(&c, &mut reader, &mut journal, next).await;
    assert_eq!(reader.connection_generation().await.unwrap(), connection);
    if fault == 0 {
        assert_eq!(result.unwrap()["committed"], 2);
        let n = reader.day_reads.len();
        assert_eq!(
            runtime::tick(&c, &mut reader, &mut journal, next)
                .await
                .unwrap()["committed"],
            0
        );
        assert_eq!(
            &reader.day_reads[n..],
            &[next],
            "ordinary same-day poll stays bounded"
        );
        drop(journal);
        assert!(Journal::open(&dir.state(), c.identity).is_ok());
    } else {
        assert!(result.is_err());
        assert_eq!(
            committed_rows(&dir),
            before,
            "checkpoint, state, marks and dedup unchanged"
        );
        assert!(!journal.contains_day(next).unwrap());
        drop(journal);
        assert!(
            Journal::open(&dir.state(), c.identity).is_err(),
            "durable local HOLD"
        );
    }
    f.cleanup().await;
}

#[tokio::test]
#[ignore = "owned disposable Redis only"]
async fn redis_restart_rejects_changed_missing_context_and_eod_before_model_resume() {
    for fault in 0..4 {
        let mut f = Fixture::new().await;
        for d in [date("2026-11-27"), date("2026-11-30")] {
            f.seed(export(d, 102, true, None)).await;
        }
        f.seed(export(target(), 3, false, None)).await;
        let dir = Directory::new();
        let c = f.config(&dir);
        let mut journal = Journal::create(&dir.state(), c.identity.clone()).unwrap();
        journal.start().unwrap();
        let mut reader = Reader::new(f.reader_url.clone(), f.binding.clone()).unwrap();
        runtime::tick(&c, &mut reader, &mut journal, target())
            .await
            .unwrap();
        let before = journal.session_state(target()).unwrap();
        drop(journal);
        let previous = date("2026-11-30");
        let session_key = format!("{}:imoexf:sessions", f.root());
        match fault {
            0 => {
                let _: usize = redis::cmd("XDEL")
                    .arg(&session_key)
                    .arg(format!("{}-0", ms(previous, 0, 0)))
                    .arg(format!("{}-1", ms(previous, 0, 0)))
                    .query_async(&mut f.admin)
                    .await
                    .unwrap();
            }
            1 => {
                let _: usize = redis::cmd("XDEL")
                    .arg(&session_key)
                    .arg(format!("{}-1", ms(previous, 0, 0)))
                    .query_async(&mut f.admin)
                    .await
                    .unwrap();
            }
            2 => {
                let prices = vec!["100.5"; 102];
                f.replace_day(
                    previous,
                    export_prices(previous, 102, true, None, Some(&prices)),
                )
                .await;
            }
            _ => {
                let mut replacement = export(previous, 102, true, None);
                replacement.slots.clear();
                f.replace_day(previous, replacement).await;
            }
        }
        std::fs::write(&c.redis_secret_file, &f.reader_url).unwrap();
        std::fs::set_permissions(&c.redis_secret_file, std::fs::Permissions::from_mode(0o600))
            .unwrap();
        let (_stop, rx) = tokio::sync::watch::channel(false);
        assert!(
            tokio::time::timeout(
                std::time::Duration::from_secs(10),
                runtime::run(c.clone(), rx)
            )
            .await
            .unwrap()
            .is_err(),
            "fault={fault}"
        );
        assert!(Journal::open(&dir.state(), c.identity.clone()).is_err());
        let db = rusqlite::Connection::open_with_flags(
            dir.state(),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        let state: String = db
            .query_row(
                "SELECT state FROM sessions WHERE day=?1",
                [target().to_string()],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&state).unwrap(),
            before
        );
        drop(db);
        f.cleanup().await;
    }
}

#[tokio::test]
#[ignore = "owned disposable Redis only"]
async fn redis_known_sealed_eod_loss_is_not_wait_session_and_checks_are_bounded() {
    let mut f = Fixture::new().await;
    for d in [date("2026-11-27"), date("2026-11-30")] {
        f.seed(export(d, 102, true, None)).await;
    }
    f.seed(export(target(), 3, false, None)).await;
    let dir = Directory::new();
    let c = f.config(&dir);
    let mut journal = Journal::create(&dir.state(), c.identity.clone()).unwrap();
    journal.start().unwrap();
    let mut reader = Reader::new(f.reader_url.clone(), f.binding.clone()).unwrap();
    runtime::tick(&c, &mut reader, &mut journal, target())
        .await
        .unwrap();
    let n = reader.day_reads.len();
    runtime::tick(&c, &mut reader, &mut journal, target())
        .await
        .unwrap();
    assert_eq!(
        &reader.day_reads[n..],
        &[target()],
        "no full-history or dependency replay on each poll"
    );
    f.seed(export(target(), 102, true, None)).await;
    runtime::tick(&c, &mut reader, &mut journal, target())
        .await
        .unwrap();
    let _: usize = redis::cmd("XDEL")
        .arg(format!("{}:imoexf:sessions", f.root()))
        .arg(format!("{}-1", ms(target(), 0, 0)))
        .query_async(&mut f.admin)
        .await
        .unwrap();
    assert!(runtime::tick(&c, &mut reader, &mut journal, target())
        .await
        .is_err());
    drop(journal);
    assert!(Journal::open(&dir.state(), c.identity).is_err());
    f.cleanup().await;
}

#[tokio::test]
#[ignore = "owned disposable Redis only"]
async fn redis_rows_without_plan_are_corruption_but_missing_future_plan_waits() {
    let mut f = Fixture::new().await;
    f.seed(export(target(), 3, false, None)).await;
    let mut reader = Reader::new(f.reader_url.clone(), f.binding.clone()).unwrap();
    assert!(matches!(
        reader.day(target() + Duration::days(1)).await,
        Err(ReadError::WaitingPlan)
    ));
    let _: usize = redis::cmd("XDEL")
        .arg(format!("{}:imoexf:sessions", f.root()))
        .arg(format!("{}-0", ms(target(), 0, 0)))
        .query_async(&mut f.admin)
        .await
        .unwrap();
    assert!(matches!(
        reader.day(target()).await,
        Err(ReadError::Corrupt("canonical_rows_without_plan"))
    ));
    f.cleanup().await;
}

#[tokio::test]
#[ignore = "owned disposable Redis only; original immutable captured wire, no broker"]
async fn redis_exact_gateway_wire_matches_independent_m1_control_projection() {
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("../../fixtures/captured-wire-r1/wire.json")).unwrap();
    let provenance: serde_json::Value = serde_json::from_str(include_str!(
        "../../fixtures/captured-wire-r1/PROVENANCE.json"
    ))
    .unwrap();
    assert_eq!(
        digest(include_bytes!("../../fixtures/captured-wire-r1/wire.json")),
        provenance["fixture_sha256"]
    );
    for case in fixture["cases"].as_array().unwrap() {
        let mut f = Fixture::new().await;
        let decode = |key: &str| -> Vec<Entry> {
            case[key]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| Entry {
                    id: v[0].as_str().unwrap().into(),
                    values_sha256: v[1]["values_sha256"].as_str().unwrap().into(),
                    payload: v[1]["payload"].as_str().unwrap().into(),
                })
                .collect()
        };
        let slots = decode("slots");
        f.seed(DayExport {
            descriptor_payload: f.descriptor.clone(),
            started: f.binding.nonce.clone(),
            sessions: decode("sessions"),
            latest_m10_tail: slots.last().cloned(),
            slots,
            frontier: Some(case["frontier"].as_str().unwrap().into()),
        })
        .await;
        let day = crate::adapter::local(case["target_day_start_ms"].as_i64().unwrap())
            .unwrap()
            .date();
        let mut reader = Reader::new(f.reader_url.clone(), f.binding.clone()).unwrap();
        let raw = reader.day(day).await.unwrap();
        let expected = case["expected"]["rows"].as_array().unwrap();
        assert_eq!(raw.slots.len(), expected.len());
        let projected = VerifiedDay::validate(&f.binding, raw.clone()).unwrap();
        assert_eq!(
            projected.is_sealed(),
            case["expected"]["sealed"].as_bool().unwrap()
        );
        let mut regular = 0;
        for (i, row) in expected.iter().enumerate() {
            assert_eq!(raw.slots[i].id, row["id"]);
            let original = case["slots"]
                .as_array()
                .unwrap()
                .iter()
                .find(|v| v[0] == row["id"])
                .unwrap();
            assert_eq!(raw.slots[i].payload, original[1]["payload"]);
            assert_eq!(
                serde_json::to_value(projected.model_input(i).unwrap()).unwrap(),
                row["input"]
            );
            assert_eq!(
                serde_json::to_value(projected.role(i, Profile::WeekdayOnly).unwrap()).unwrap(),
                row["role"]
            );
            if row["role"] == "regular" {
                regular += 1;
            }
        }
        if expected.len() == 102 {
            assert_eq!(regular, 101);
            assert_eq!(expected[0]["role"], "preopen_context");
            assert_eq!(expected.last().unwrap()["terminal"], true);
        }
        f.cleanup().await;
    }
}

#[tokio::test]
#[ignore = "owned disposable Redis only"]
async fn redis_readonly_reader_receipts_disabled_runtime_catchup_and_dedup() {
    let mut f = Fixture::new().await;
    for d in [date("2026-11-27"), date("2026-11-30"), target()] {
        f.seed(export(d, 102, true, None)).await;
    }
    let dir = Directory::new();
    let c = f.config(&dir);
    let mut journal = Journal::create(&dir.state(), c.identity.clone()).unwrap();
    journal.start().unwrap();
    let mut reader = Reader::new(f.reader_url.clone(), f.binding.clone()).unwrap();
    let v = runtime::tick(&c, &mut reader, &mut journal, target())
        .await
        .unwrap();
    assert_eq!(v["committed"], 102);
    assert_eq!(v["model_slots"], 101);
    assert_eq!(v["live_credit"], false);
    assert_eq!(
        runtime::tick(&c, &mut reader, &mut journal, target())
            .await
            .unwrap()["readiness"],
        "WAIT_SESSION"
    );
    drop(journal);
    let mut journal = Journal::open(&dir.state(), c.identity.clone()).unwrap();
    assert_eq!(journal.start().unwrap(), 2);
    assert_eq!(
        runtime::tick(&c, &mut reader, &mut journal, target())
            .await
            .unwrap()["readiness"],
        "WAIT_SESSION"
    );
    let mut ro = redis::Client::open(f.reader_url.as_str())
        .unwrap()
        .get_multiplexed_async_connection()
        .await
        .unwrap();
    let key = format!("{}:dataset", f.root());
    let stream = format!("{}:imoexf:m10", f.root());
    for (op, args) in [
        ("SET", vec![key.as_str(), "must-not-write"]),
        ("DEL", vec![key.as_str()]),
        ("XADD", vec![stream.as_str(), "*", "x", "y"]),
        ("XTRIM", vec![stream.as_str(), "MAXLEN", "0"]),
        ("EVAL", vec!["return 1", "0"]),
        ("CONFIG", vec!["GET", "*"]),
        ("FLUSHDB", vec![]),
    ] {
        let mut command = redis::cmd(op);
        command.arg(args);
        let denied: redis::RedisResult<redis::Value> = command.query_async(&mut ro).await;
        assert_eq!(
            denied.unwrap_err().code(),
            Some("NOPERM"),
            "real ACL denial required: {op}"
        );
    }
    let denied: redis::RedisResult<String> = redis::cmd("GET")
        .arg("not-this-binding:secret")
        .query_async(&mut ro)
        .await;
    assert_eq!(denied.unwrap_err().code(), Some("NOPERM"));
    f.cleanup().await;
}

#[tokio::test]
#[ignore = "owned disposable Redis only"]
async fn redis_transport_loss_waits_then_reconnects_without_terminal_latch() {
    let mut f = Fixture::new().await;
    for d in [date("2026-11-27"), date("2026-11-30"), target()] {
        f.seed(export(d, 102, true, None)).await;
    }
    let dir = Directory::new();
    let c = f.config(&dir);
    let mut journal = Journal::create(&dir.state(), c.identity.clone()).unwrap();
    journal.start().unwrap();
    let mut reader = Reader::new(f.reader_url.clone(), f.binding.clone()).unwrap();
    reader.day(target()).await.unwrap();
    let _: usize = redis::cmd("CLIENT")
        .arg("KILL")
        .arg("USER")
        .arg(&f.user)
        .query_async(&mut f.admin)
        .await
        .unwrap();
    let mut recovered = false;
    for _ in 0..5 {
        match runtime::tick(&c, &mut reader, &mut journal, target()).await {
            Ok(_) => {
                recovered = true;
                break;
            }
            Err(e) => assert!(matches!(
                e.downcast_ref::<ReadError>(),
                Some(ReadError::Unavailable)
            )),
        }
    }
    assert!(recovered);
    assert!(reader.successful_connections >= 2);
    drop(journal);
    assert!(Journal::open(&dir.state(), c.identity).is_ok());
    f.cleanup().await;
}

#[tokio::test]
#[ignore = "owned disposable Redis only"]
async fn redis_foreign_marker_and_lost_known_frontier_are_corruption_not_wait() {
    let mut f = Fixture::new().await;
    f.seed(export(target(), 3, false, None)).await;
    let mut reader = Reader::new(f.reader_url.clone(), f.binding.clone()).unwrap();
    reader.day(target()).await.unwrap();
    let _: usize = f
        .admin
        .del(format!("{}:imoexf:m10-frontier", f.root()))
        .await
        .unwrap();
    assert!(matches!(
        reader.day(target()).await,
        Err(ReadError::Corrupt(_))
    ));
    let _: () = f
        .admin
        .set(format!("{}:dataset", f.root()), "foreign")
        .await
        .unwrap();
    assert!(matches!(
        reader.day(target()).await,
        Err(ReadError::Corrupt(_))
    ));
    f.cleanup().await;
}

#[tokio::test]
#[ignore = "owned disposable Redis only"]
async fn redis_runtime_stop_cancels_waiting_transport_without_corrupting_checkpoint() {
    let f = Fixture::new().await;
    let dir = Directory::new();
    let c = f.config(&dir);
    // Temporarily unavailable owned loopback endpoint, not production Redis.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let secret = format!("redis://dummy:dummy@127.0.0.1:{port}/15");
    std::fs::write(&c.redis_secret_file, secret).unwrap();
    std::fs::set_permissions(&c.redis_secret_file, std::fs::Permissions::from_mode(0o600)).unwrap();
    drop(Journal::create(&dir.state(), c.identity.clone()).unwrap());
    let (stop, rx) = tokio::sync::watch::channel(false);
    let handle = tokio::spawn(runtime::run(c.clone(), rx));
    tokio::time::sleep(std::time::Duration::from_millis(30)).await;
    stop.send(true).unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(1), handle)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(Journal::open(&dir.state(), c.identity).is_ok());
    f.cleanup().await;
}

#[tokio::test]
#[ignore = "owned disposable Redis only"]
async fn redis_real_reader_to_model_parity_and_conflicting_duplicate_rejected() {
    let mut f = Fixture::new().await;
    for d in [date("2026-11-27"), date("2026-11-30")] {
        f.seed(export(d, 102, true, None)).await;
    }
    let prices: Vec<_> = (0..102)
        .map(|i| {
            if i < 12 {
                "100.5"
            } else if i < 25 {
                "99.5"
            } else {
                "100"
            }
        })
        .collect();
    let raw = export_prices(target(), 102, true, None, Some(&prices));
    f.seed(raw.clone()).await;
    let mut reader = Reader::new(f.reader_url.clone(), f.binding.clone()).unwrap();
    let actual = reader.day(target()).await.unwrap();
    assert_eq!(actual.slots, raw.slots);
    let dir = Directory::new();
    let c = f.config(&dir);
    let mut journal = Journal::create(&dir.state(), c.identity.clone()).unwrap();
    journal.start().unwrap();
    runtime::tick(&c, &mut reader, &mut journal, target())
        .await
        .unwrap();
    let independent = super::legacy_numerical_oracle(&raw);
    let result = journal.session_state(target()).unwrap();
    assert_eq!(result["model"], independent);
    assert!(!result["model"]["trades"].as_array().unwrap().is_empty());
    let mut dependencies = vec![];
    for d in [date("2026-11-27"), date("2026-11-30")] {
        dependencies.push(VerifiedDay::validate(&f.binding, reader.day(d).await.unwrap()).unwrap());
    }
    assert_eq!(
        journal
            .consume_export(f.rebind(raw), &expected(), &dependencies)
            .unwrap()
            .committed,
        0
    );
    f.cleanup().await;
}

#[tokio::test]
#[ignore = "owned disposable Redis only"]
async fn redis_concurrent_publication_yields_consistent_day_or_retry_never_false_hold() {
    let mut f = Fixture::new().await;
    f.seed(export(target(), 2, false, None)).await;
    let mut reader = Reader::new(f.reader_url.clone(), f.binding.clone()).unwrap();
    let ((), ()) = tokio::join!(
        async {
            for n in 3..=15 {
                f.seed(export(target(), n, false, None)).await;
                tokio::task::yield_now().await;
            }
        },
        async {
            for _ in 0..30 {
                match reader.day(target()).await {
                    Ok(v) => {
                        assert!((2..=15).contains(&v.slots.len()));
                    }
                    Err(ReadError::Changed) => {}
                    Err(e) => panic!("legal append became terminal: {e}"),
                }
            }
        }
    );
    assert_eq!(reader.day(target()).await.unwrap().slots.len(), 15);
    f.cleanup().await;
}

#[tokio::test]
#[ignore = "owned disposable Redis and candidate CLI binary only"]
async fn redis_real_consumer_process_sigterm_restart_keeps_model_trades_exact() {
    use std::os::unix::process::ExitStatusExt;
    let binary =
        std::env::var("FINAM_CONSUMER_TEST_BINARY").expect("candidate CLI binary required");
    let mut f = Fixture::new().await;
    for d in [date("2026-11-27"), date("2026-11-30")] {
        f.seed(export(d, 102, true, None)).await;
    }
    let prices: Vec<_> = (0..102)
        .map(|i| {
            if i < 12 {
                "100.5"
            } else if i < 25 {
                "99.5"
            } else {
                "100"
            }
        })
        .collect();
    f.seed(export_prices(target(), 102, true, None, Some(&prices)))
        .await;
    let dir = Directory::new();
    let c = f.config(&dir);
    let cfg = dir.0.join("config.json");
    std::fs::write(&cfg, serde_json::to_vec(&c).unwrap()).unwrap();
    std::fs::set_permissions(&cfg, std::fs::Permissions::from_mode(0o600)).unwrap();
    std::fs::write(&c.redis_secret_file, &f.reader_url).unwrap();
    std::fs::set_permissions(&c.redis_secret_file, std::fs::Permissions::from_mode(0o600)).unwrap();
    drop(Journal::create(&dir.state(), c.identity.clone()).unwrap());
    let mut final_state = None;
    for generation in 1..=2 {
        let mut child = std::process::Command::new(&binary)
            .arg("run")
            .arg(&cfg)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        loop {
            assert!(
                child.try_wait().unwrap().is_none(),
                "consumer died before STOP"
            );
            assert!(std::time::Instant::now() < deadline);
            let db = rusqlite::Connection::open_with_flags(
                dir.state(),
                rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
            )
            .unwrap();
            let sealed: usize = db
                .query_row("SELECT COUNT(*) FROM sessions WHERE sealed=1", [], |r| {
                    r.get(0)
                })
                .unwrap();
            let starts: usize = db
                .query_row("SELECT COUNT(*) FROM starts", [], |r| r.get(0))
                .unwrap();
            if sealed == 1 && starts == generation {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        assert_eq!(unsafe { libc::kill(child.id() as i32, libc::SIGTERM) }, 0);
        for _ in 0..200 {
            if child.try_wait().unwrap().is_some() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        if child.try_wait().unwrap().is_none() {
            child.kill().unwrap();
            panic!("consumer did not stop");
        }
        let exit = child.wait().unwrap();
        assert!(exit.success());
        assert_eq!(exit.signal(), None);
        let journal = Journal::open(&dir.state(), c.identity.clone()).unwrap();
        let state = journal.session_state(target()).unwrap();
        if let Some(old) = &final_state {
            assert_eq!(&state, old);
        } else {
            assert!(!state["model"]["trades"].as_array().unwrap().is_empty());
            final_state = Some(state);
        }
    }
    f.cleanup().await;
}
