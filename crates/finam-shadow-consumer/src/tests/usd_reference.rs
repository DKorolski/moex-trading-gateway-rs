//! Runs against a caller-owned disposable loopback Redis; no FINAM or real state.
use super::*;
use crate::standalone::{
    usd_runtime::{Checkpoint, Poll, Selection, UsdrubfReader},
    UsdrubfDay,
};
use redis::aio::MultiplexedConnection;
use serde_json::Value;

fn four_day_calendar() -> crate::standalone::usd_runtime::service::Calendar {
    let raw = serde_json::to_vec(
        &json!({"schema":"finam.usdrubf.reference-calendar.v1","profile":"weekday_only",
        "valid_from_ms":1,"valid_until_ms":9999999999999_i64,
        "sessions":["2026-11-27","2026-11-30","2026-12-01","2026-12-02"]}),
    )
    .unwrap();
    crate::standalone::usd_runtime::service::Calendar::parse(&raw, &digest(&raw)).unwrap()
}

fn descriptor(s: &Selection) -> String {
    json!({"schema":"finam.md.dataset.v1","dataset":s.dataset.dataset,"binding":s.dataset.binding_sha256,
        "nonce":s.dataset.nonce}).to_string()
}

fn moved_wire(s: &Selection, day: NaiveDate, count: usize, eod: bool) -> DayExport {
    let mut raw = usd(day, count, eod, None);
    raw.descriptor_payload = descriptor(s);
    raw
}

fn setup() -> Selection {
    Selection {
        dataset: binding().0,
        day: date("2026-12-01"),
        previous_eligible: [date("2026-11-27"), date("2026-11-30")],
        calendar_sha256: "d".repeat(64),
    }
}

fn usd(day: NaiveDate, count: usize, eod: bool, empty: Option<usize>) -> DayExport {
    export_lane(ShadowInstrument::Usdrubf, day, count, eod, empty, None)
}

fn trade_day(s: &Selection, n: usize, eod: bool, empty: Option<usize>) -> VerifiedDay {
    VerifiedDay::validate_instrument(
        &s.dataset,
        trade_wire(s, n, eod, empty),
        ShadowInstrument::Usdrubf,
    )
    .unwrap()
}

fn trade_wire(s: &Selection, n: usize, eod: bool, empty: Option<usize>) -> DayExport {
    let mut prices = vec!["104"; 102];
    prices[26] = "104.25";
    prices[27] = "104.5";
    prices[101] = "104.75";
    export_lane(
        ShadowInstrument::Usdrubf,
        s.day,
        n,
        eod,
        empty,
        Some(&prices),
    )
}

#[test]
#[ignore = "synthetic payload for exact local Linux fixture only"]
fn usd_release_fixture_export() {
    use std::io::Write;
    let s = setup();
    let out = std::env::var_os("FINAM_USD_RELEASE_FIXTURE_OUT").expect("owned fixture output");
    let anchors = s.previous_eligible.map(|d| usd(d, 102, true, None));
    let fixture = json!({"synthetic":true,"binding":s.dataset,"day":s.day,"eligible_days":
        [s.previous_eligible[0],s.previous_eligible[1],s.day],"anchors":anchors,
        "pending_prefix":trade_wire(&s,26,false,None),"full_day":trade_wire(&s,102,true,None),
        "finance_api":false,"live_credit":false,"orders":false});
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(out)
        .unwrap();
    f.write_all(&serde_json::to_vec(&fixture).unwrap()).unwrap();
    f.sync_all().unwrap();
}

async fn admin() -> MultiplexedConnection {
    let url = std::env::var("FINAM_USD_TEST_REDIS_URL").expect("owned disposable Redis required");
    let client = redis::Client::open(url).unwrap();
    let info = client.get_connection_info();
    assert!(
        matches!(info.addr,redis::ConnectionAddr::Tcp(ref address,port) if address=="127.0.0.1" && port>1024 && port!=6379 && port!=6397)
    );
    assert_eq!(info.redis.db, 15);
    client.get_multiplexed_async_connection().await.unwrap()
}

async fn seed(admin: &mut MultiplexedConnection, s: &Selection, raw: &DayExport) {
    let root = format!("finam_md_v1:{}", s.dataset.dataset);
    let mut pipe = redis::pipe();
    pipe.atomic()
        .cmd("SET")
        .arg(format!("{root}:dataset"))
        .arg(&raw.descriptor_payload)
        .ignore()
        .cmd("SET")
        .arg(format!("{root}:started"))
        .arg(&raw.started)
        .ignore();
    for (suffix, entries) in [("m10", &raw.slots), ("sessions", &raw.sessions)] {
        let key = format!("{root}:usdrubf:{suffix}");
        for row in entries {
            let existing: Vec<(String, Vec<String>)> = redis::cmd("XRANGE")
                .arg(&key)
                .arg(&row.id)
                .arg(&row.id)
                .query_async(admin)
                .await
                .unwrap();
            if existing.is_empty() {
                pipe.cmd("XADD")
                    .arg(&key)
                    .arg(&row.id)
                    .arg("values_sha256")
                    .arg(&row.values_sha256)
                    .arg("payload")
                    .arg(&row.payload)
                    .ignore();
            }
        }
    }
    if let Some(frontier) = &raw.frontier {
        pipe.cmd("SET")
            .arg(format!("{root}:usdrubf:m10-frontier"))
            .arg(frontier)
            .ignore();
    }
    pipe.query_async::<()>(admin).await.unwrap();
}

#[tokio::test]
#[ignore = "requires an owned disposable Redis"]
async fn incremental_reader_checkpoint_restart_sparse_and_eod() {
    let mut admin = admin().await;
    let s = setup();
    let root = format!("finam_md_v1:{}", s.dataset.dataset);
    let path = Directory::new();
    let mut j = Checkpoint::open(&path.state(), s.clone(), true).unwrap();
    assert!(Checkpoint::open(&path.state(), s.clone(), false).is_err());
    let password = "usd-fixture-local-not-secret";
    let acl = [
        format!("~{root}:dataset"),
        format!("~{root}:started"),
        format!("~{root}:usdrubf:m10"),
        format!("~{root}:usdrubf:sessions"),
        format!("~{root}:usdrubf:m10-frontier"),
    ];
    let _: () = redis::cmd("ACL")
        .arg("SETUSER")
        .arg("usd_fixture_reader")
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
        .arg(&acl)
        .query_async(&mut admin)
        .await
        .unwrap();
    let url = std::env::var("FINAM_USD_TEST_REDIS_URL").unwrap();
    let info = redis::Client::open(url).unwrap();
    let redis::ConnectionAddr::Tcp(_, port) = info.get_connection_info().addr else {
        unreachable!()
    };
    let url = format!("redis://usd_fixture_reader:{password}@127.0.0.1:{port}/15");
    let mut readonly = redis::Client::open(url.as_str())
        .unwrap()
        .get_multiplexed_async_connection()
        .await
        .unwrap();
    for (command, key) in [
        ("DEL", format!("{root}:usdrubf:m10")),
        ("GET", format!("{root}:imoexf:m10-frontier")),
    ] {
        let denied = redis::cmd(command)
            .arg(key)
            .query_async::<()>(&mut readonly)
            .await
            .unwrap_err();
        assert_eq!(denied.code(), Some("NOPERM"));
    }
    for day in s.previous_eligible {
        seed(&mut admin, &s, &usd(day, 102, true, None)).await;
    }
    let mut r = UsdrubfReader::new(url.clone(), s.clone()).unwrap();
    assert_eq!(r.poll(&mut j).await.unwrap(), Poll::WaitPlan);
    seed(&mut admin, &s, &usd(s.day, 3, false, None)).await;
    assert_eq!(
        r.poll(&mut j).await.unwrap(),
        Poll::Observed {
            advanced: 3,
            cursor: 3,
            sealed: false
        }
    );
    assert_eq!(j.state().unwrap()["regular_slots_accounted"], 2);
    let before = j.state().unwrap().clone();
    drop(j);
    let mut j = Checkpoint::open(&path.state(), s.clone(), false).unwrap();
    let mut r = UsdrubfReader::new(url.clone(), s.clone()).unwrap();
    assert_eq!(
        r.poll(&mut j).await.unwrap(),
        Poll::Observed {
            advanced: 0,
            cursor: 3,
            sealed: false
        }
    );
    assert_eq!(j.state(), Some(&before));
    seed(&mut admin, &s, &usd(s.day, 102, false, None)).await;
    assert_eq!(
        r.poll(&mut j).await.unwrap(),
        Poll::Observed {
            advanced: 99,
            cursor: 102,
            sealed: false
        }
    );
    let before = j.state().unwrap().clone();
    let eod = usd(s.day, 102, true, None);
    seed(&mut admin, &s, &eod).await;
    assert_eq!(
        r.poll(&mut j).await.unwrap(),
        Poll::Observed {
            advanced: 0,
            cursor: 102,
            sealed: true
        }
    );
    assert_eq!(j.state(), Some(&before));
    assert_eq!(before["order_emission_allowed"], false);
    assert_eq!(before["live_credit"], false);
    let raw = serde_json::to_vec(
        &json!({"schema":"finam.usdrubf.reference-calendar.v1","profile":"weekday_only",
        "valid_from_ms":1,"valid_until_ms":9999999999999_i64,
        "sessions":["2026-11-27","2026-11-30","2026-12-01","2026-12-02"]}),
    )
    .unwrap();
    let calendar =
        || crate::standalone::usd_runtime::service::Calendar::parse(&raw, &digest(&raw)).unwrap();
    let first = calendar().selection(&s.dataset, s.day).unwrap();
    let next_day = date("2026-12-02");
    let path2 = Directory::new();
    let mut chained =
        Checkpoint::open_for_calendar(&path2.state(), first.clone(), true, &calendar()).unwrap();
    let mut chain_reader = UsdrubfReader::new(url.clone(), first.clone()).unwrap();
    assert_eq!(
        chain_reader.poll(&mut chained).await.unwrap(),
        Poll::Observed {
            advanced: 102,
            cursor: 102,
            sealed: true
        }
    );
    let sealed = chained.state().unwrap().clone();
    let transition = crate::standalone::usd_runtime::service::transition_fixture;
    let (waiting, chained) = transition(calendar(), url.clone(), chained, next_day)
        .await
        .unwrap();
    assert_eq!(waiting, Poll::WaitPlan);
    assert_eq!(chained.state(), Some(&sealed));
    seed(&mut admin, &s, &usd(next_day, 3, false, None)).await;
    let (progress, chained) = transition(calendar(), url.clone(), chained, next_day)
        .await
        .unwrap();
    assert_eq!(
        progress,
        Poll::Observed {
            advanced: 3,
            cursor: 3,
            sealed: false
        }
    );
    let new_state = chained.state().unwrap().clone();
    drop(chained);
    let conn = rusqlite::Connection::open(path2.state()).unwrap();
    let archived: Vec<u8> = conn
        .query_row("SELECT value FROM history", [], |r| r.get(0))
        .unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&archived).unwrap()["state"],
        sealed
    );
    drop(conn);
    let mut chained =
        Checkpoint::open_for_calendar(&path2.state(), first.clone(), false, &calendar()).unwrap();
    let next = calendar().selection(&s.dataset, next_day).unwrap();
    let mut chain_reader = UsdrubfReader::new(url.clone(), next.clone()).unwrap();
    assert_eq!(
        chain_reader.poll(&mut chained).await.unwrap(),
        Poll::Observed {
            advanced: 0,
            cursor: 3,
            sealed: false
        }
    );
    assert_eq!(chained.state(), Some(&new_state));
    let _: () = redis::cmd("XDEL")
        .arg(format!("{root}:usdrubf:sessions"))
        .arg(&eod.sessions[1].id)
        .query_async::<i64>(&mut admin)
        .await
        .map(|c| assert_eq!(c, 1))
        .unwrap();
    let dropped = r.poll(&mut j).await.unwrap();
    assert!(matches!(dropped, Poll::Hold(_)));
    assert_eq!(j.state(), Some(&before));
    drop(j);
    let mut closed = Checkpoint::open(&path.state(), s.clone(), false).unwrap();
    assert_eq!(r.poll(&mut closed).await.unwrap(), dropped);
    assert_eq!(closed.state(), Some(&before));
    let disconnected: i64 = redis::cmd("CLIENT")
        .arg("KILL")
        .arg("USER")
        .arg("usd_fixture_reader")
        .query_async(&mut admin)
        .await
        .unwrap();
    assert!(disconnected >= 1);
    let mut loss = chain_reader.poll(&mut chained).await.unwrap();
    if loss == Poll::WaitRedis {
        loss = chain_reader.poll(&mut chained).await.unwrap();
    }
    assert!(matches!(loss, Poll::Hold(_)));
    assert_eq!(chained.state(), Some(&new_state));
    drop(chained);
    let mut chained =
        Checkpoint::open_for_calendar(&path2.state(), first, false, &calendar()).unwrap();
    assert_eq!(chain_reader.poll(&mut chained).await.unwrap(), loss);

    // Separate checkpoint against a new disposable snapshot of the same wire
    // generation: replace only test rows before poll, never repair production.
    let _: i64 = redis::cmd("XDEL")
        .arg(format!("{root}:usdrubf:m10"))
        .arg(eod.slots.iter().map(|e| e.id.clone()).collect::<Vec<_>>())
        .query_async(&mut admin)
        .await
        .unwrap();
    // Redis will not accept older IDs in an emptied stream: recreate just the
    // disposable instrument key, then prove no virtual bar at a real empty.
    let _: i64 = redis::cmd("DEL")
        .arg(format!("{root}:usdrubf:m10"))
        .query_async(&mut admin)
        .await
        .unwrap();
    for day in s.previous_eligible {
        seed(&mut admin, &s, &usd(day, 102, true, None)).await;
    }
    seed(&mut admin, &s, &usd(s.day, 4, false, Some(2))).await;
    let new_path = Directory::new();
    let mut j2 = Checkpoint::open(&new_path.state(), s.clone(), true).unwrap();
    let mut r2 = UsdrubfReader::new(url, s.clone()).unwrap();
    assert_eq!(
        r2.poll(&mut j2).await.unwrap(),
        Poll::WaitModelPolicy {
            advanced: 2,
            cursor: 2
        }
    );
    assert_eq!(j2.state().unwrap()["regular_slots_accounted"], 1);
    let same = j2.state().unwrap().clone();
    assert_eq!(
        r2.poll(&mut j2).await.unwrap(),
        Poll::WaitModelPolicy {
            advanced: 0,
            cursor: 2
        }
    );
    assert_eq!(j2.state(), Some(&same));
}

#[tokio::test]
#[ignore = "requires an owned disposable Redis"]
async fn usd_same_runtime_wait_transition_checks_dropped_warmup_and_idle_reconnect() {
    use crate::standalone::usd_runtime::{service::Runtime, HoldReason};
    let mut admin = admin().await;
    for (name, loss, transition) in [
        ("ok", false, true),
        ("lost-transition", true, true),
        ("lost-idle", true, false),
    ] {
        let mut s = setup();
        s.dataset.dataset = format!("usd-p2-{name}");
        s.dataset.descriptor_sha256 = digest(descriptor(&s).as_bytes());
        let cal = four_day_calendar();
        let first = cal.selection(&s.dataset, s.day).unwrap();
        let next = date("2026-12-02");
        let root = format!("finam_md_v1:{}", s.dataset.dataset);
        let user = format!("usd-fixture-{name}");
        let password = "own-fixture-no-secret";
        let keys = [
            "dataset",
            "started",
            "usdrubf:m10",
            "usdrubf:sessions",
            "usdrubf:m10-frontier",
        ];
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
            .arg(&keys.map(|s| format!("~{root}:{s}")))
            .query_async(&mut admin)
            .await
            .unwrap();
        let info = redis::Client::open(std::env::var("FINAM_USD_TEST_REDIS_URL").unwrap()).unwrap();
        let redis::ConnectionAddr::Tcp(_, port) = info.get_connection_info().addr else {
            unreachable!()
        };
        let url = format!("redis://{user}:{password}@127.0.0.1:{port}/15");
        let oldest = moved_wire(&s, s.previous_eligible[0], 102, true);
        for raw in [
            &oldest,
            &moved_wire(&s, s.previous_eligible[1], 102, true),
            &moved_wire(&s, s.day, 102, true),
        ] {
            seed(&mut admin, &s, raw).await;
        }
        let dir = Directory::new();
        let j = Checkpoint::open_for_calendar(&dir.state(), first.clone(), true, &cal).unwrap();
        let mut r = Runtime::new(cal, url.clone(), j).unwrap();
        assert_eq!(
            r.poll(s.day).await.unwrap(),
            Poll::Observed {
                advanced: 102,
                cursor: 102,
                sealed: true
            }
        );
        assert_eq!(r.poll(s.day).await.unwrap(), Poll::WaitSession);
        let sealed = r.journal.state().unwrap().clone();
        if loss {
            let n: i64 = redis::cmd("XDEL")
                .arg(format!("{root}:usdrubf:sessions"))
                .arg(&oldest.sessions[1].id)
                .query_async(&mut admin)
                .await
                .unwrap();
            assert_eq!(n, 1);
        }
        let result = if transition {
            seed(&mut admin, &s, &moved_wire(&s, next, 3, false)).await;
            r.poll(next).await.unwrap()
        } else {
            let n: i64 = redis::cmd("CLIENT")
                .arg("KILL")
                .arg("USER")
                .arg(&user)
                .query_async(&mut admin)
                .await
                .unwrap();
            assert!(n > 0);
            let mut observed = r.poll(s.day).await.unwrap();
            if observed == Poll::WaitRedis {
                observed = r.poll(s.day).await.unwrap();
            }
            observed
        };
        if loss {
            assert!(
                matches!(&result,Poll::Hold(h) if h.reason==HoldReason::CanonicalAuthority),
                "{name}: {result:?}"
            );
            assert_eq!(r.journal.state(), Some(&sealed));
            drop(r);
            let db = rusqlite::Connection::open(dir.state()).unwrap();
            assert_eq!(
                db.query_row("SELECT count(*) FROM history", [], |r| r.get::<_, usize>(0))
                    .unwrap(),
                0
            );
            drop(db);
            let cal = four_day_calendar();
            let j = Checkpoint::open_for_calendar(&dir.state(), first, false, &cal).unwrap();
            let mut reopened = Runtime::new(cal, url, j).unwrap();
            assert_eq!(reopened.poll(next).await.unwrap(), result);
            assert_eq!(reopened.journal.state(), Some(&sealed));
        } else {
            assert_eq!(
                result,
                Poll::Observed {
                    advanced: 3,
                    cursor: 3,
                    sealed: false
                }
            );
            assert_eq!(r.journal.state().unwrap()["day"], "2026-12-02");
        }
    }
}

#[tokio::test]
async fn usd_tampered_sealed_marks_or_state_refuse_reopen_and_latch_after_restore() {
    use crate::standalone::usd_runtime::{Hold, HoldReason};
    for edit in ["marks", "state"] {
        let s = setup();
        let cal = four_day_calendar();
        let first = cal.selection(&s.dataset, s.day).unwrap();
        let next = cal.selection(&s.dataset, date("2026-12-02")).unwrap();
        let [old, new] = first
            .previous_eligible
            .map(|d| UsdrubfDay::from_sealed(&s.dataset, usd(d, 102, true, None)).unwrap());
        let priced = export_lane(
            ShadowInstrument::Usdrubf,
            s.day,
            102,
            true,
            None,
            Some(&vec!["104"; 102]),
        );
        let last = UsdrubfDay::from_sealed(&s.dataset, priced.clone()).unwrap();
        let current =
            VerifiedDay::validate_instrument(&s.dataset, priced, ShadowInstrument::Usdrubf)
                .unwrap();
        let following = VerifiedDay::validate_instrument(
            &s.dataset,
            usd(next.day, 3, false, None),
            ShadowInstrument::Usdrubf,
        )
        .unwrap();
        let dir = Directory::new();
        let path = dir.state();
        let mut j = Checkpoint::open_for_calendar(&path, first.clone(), true, &cal).unwrap();
        assert_eq!(
            j.admit(&first, &current, &old, &new).unwrap(),
            Poll::Observed {
                advanced: 102,
                cursor: 102,
                sealed: true
            }
        );
        let old_model = j.state().unwrap().clone();
        assert_eq!(old_model["model"]["trades"].as_array().unwrap().len(), 1);
        j.admit(&next, &following, &new, &last).unwrap();
        let new_model = j.state().unwrap().clone();
        drop(j);
        let j = Checkpoint::open_for_calendar(&path, first.clone(), false, &cal).unwrap();
        assert_eq!(j.state(), Some(&new_model));
        drop(j);

        let db = rusqlite::Connection::open(&path).unwrap();
        let raw: Vec<u8> = db
            .query_row("SELECT value FROM history", [], |r| r.get(0))
            .unwrap();
        let mut bad: Value = serde_json::from_slice(&raw).unwrap();
        if edit == "marks" {
            bad["marks"].as_array_mut().unwrap().pop();
        } else {
            bad["state"]["model"]["trades"]
                .as_array_mut()
                .unwrap()
                .clear();
        }
        db.execute(
            "UPDATE history SET value=?1",
            [serde_json::to_vec(&bad).unwrap()],
        )
        .unwrap();
        assert_eq!(
            db.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0))
                .unwrap(),
            "ok"
        );
        drop(db);
        let err = Checkpoint::open_for_calendar(&path, first.clone(), false, &cal)
            .err()
            .unwrap();
        assert!(err
            .to_string()
            .contains("checkpoint bytes differ from commit witness"));
        let marker: Hold =
            serde_json::from_slice(&std::fs::read(path.with_extension("usd-hold.json")).unwrap())
                .unwrap();
        assert_eq!(marker.reason, HoldReason::LocalCheckpoint);
        let db = rusqlite::Connection::open(&path).unwrap();
        let held: String = db
            .query_row("SELECT hold FROM checkpoint WHERE id=1", [], |r| r.get(0))
            .unwrap();
        assert_eq!(serde_json::from_str::<Hold>(&held).unwrap(), marker);
        db.execute("UPDATE history SET value=?1", [raw]).unwrap();
        drop(db);
        let mut j = Checkpoint::open_for_calendar(&path, first, false, &cal).unwrap();
        let mut r =
            UsdrubfReader::new("redis://reference:fixture@127.0.0.1:1/15".into(), next).unwrap();
        assert_eq!(r.poll(&mut j).await.unwrap(), Poll::Hold(marker));
        assert_eq!(j.state(), Some(&new_model));
    }
}

#[test]
fn frozen_incremental_matches_batch_for_identical_input() {
    use finam_shadow_models::{reference::Input, usdrubf, usdrubf_reference::Session};
    let s = setup();
    let [old, new] = s
        .previous_eligible
        .map(|d| UsdrubfDay::from_sealed(&s.dataset, usd(d, 102, true, None)).unwrap());
    let today = UsdrubfDay::from_sealed(&s.dataset, usd(s.day, 102, true, None)).unwrap();
    let mut batch = usdrubf::Engine::new(crate::standalone::usd_profile());
    let wire = VerifiedDay::validate_instrument(
        &s.dataset,
        usd(s.day, 102, true, None),
        ShadowInstrument::Usdrubf,
    )
    .unwrap();
    let all = [old.bars(), new.bars(), today.bars()].concat();
    let mut states = Vec::new();
    batch
        .replay(&all, |stage, e, b| {
            if stage == "bar_end" && b.ts_local.date() == s.day {
                states.push(serde_json::to_value(e)?);
            }
            Ok(())
        })
        .unwrap();
    let mut frozen = Session::new(s.day, old.bars(), new.bars()).unwrap();
    for (index, expected) in states.iter().enumerate() {
        let Input::Bar { bar } = wire.model_input(index + 1).unwrap() else {
            panic!("fixture price")
        };
        let got = frozen.observe(bar).unwrap();
        assert_eq!(&got["model"], expected);
    }
    assert_eq!(states.len(), 101);
    assert!(frozen.complete());
}

#[test]
fn virtual_pending_fill_restart_and_exact_empty_do_not_retime_or_duplicate() {
    let s = setup();
    let [old, new] = s
        .previous_eligible
        .map(|d| UsdrubfDay::from_sealed(&s.dataset, usd(d, 102, true, None)).unwrap());
    let day = |n, eod, empty| trade_day(&s, n, eod, empty);
    let dir = Directory::new();
    let mut j = Checkpoint::open(&dir.state(), s.clone(), true).unwrap();
    let prefix = day(26, false, None);
    j.admit(&s, &prefix, &old, &new).unwrap();
    let before = j.state().unwrap().clone();
    assert_eq!(
        before["model"]["pending"]["Entry"]["action"],
        "2026-12-01T11:10:00"
    );
    assert!(before["model"]["position"].is_null());
    drop(j);
    let mut j = Checkpoint::open(&dir.state(), s.clone(), false).unwrap();
    let exact = day(28, false, None);
    assert_eq!(
        j.admit(&s, &exact, &old, &new).unwrap(),
        Poll::Observed {
            advanced: 2,
            cursor: 28,
            sealed: false
        }
    );
    let filled = j.state().unwrap().clone();
    assert_eq!(filled["model"]["position"]["price"], 104.25);
    assert_eq!(
        filled["model"]["events"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["role"] == "entry")
            .count(),
        1
    );
    drop(j);
    let mut j = Checkpoint::open(&dir.state(), s.clone(), false).unwrap();
    assert_eq!(
        j.admit(&s, &exact, &old, &new).unwrap(),
        Poll::Observed {
            advanced: 0,
            cursor: 28,
            sealed: false
        }
    );
    assert_eq!(j.state(), Some(&filled));
    let full = day(102, true, None);
    j.admit(&s, &full, &old, &new).unwrap();
    let final_state = j.state().unwrap().clone();
    assert_eq!(final_state["model"]["trades"].as_array().unwrap().len(), 1);
    assert_eq!(final_state["model"]["trades"][0]["entry_price"], 104.25);
    drop(j);
    let mut j = Checkpoint::open(&dir.state(), s.clone(), false).unwrap();
    j.admit(&s, &full, &old, &new).unwrap();
    assert_eq!(j.state(), Some(&final_state));

    let alternate = Directory::new();
    let mut empty = Checkpoint::open(&alternate.state(), s.clone(), true).unwrap();
    empty.admit(&s, &prefix, &old, &new).unwrap();
    let sparse = day(28, false, Some(26));
    assert_eq!(
        empty.admit(&s, &sparse, &old, &new).unwrap(),
        Poll::WaitModelPolicy {
            advanced: 0,
            cursor: 26
        }
    );
    assert_eq!(empty.state(), Some(&before));
    drop(empty);
    let mut empty = Checkpoint::open(&alternate.state(), s.clone(), false).unwrap();
    assert_eq!(
        empty.admit(&s, &sparse, &old, &new).unwrap(),
        Poll::WaitModelPolicy {
            advanced: 0,
            cursor: 26
        }
    );
    assert_eq!(empty.state(), Some(&before));
    assert!(empty.admit(&s, &exact, &old, &new).is_err());
    assert_eq!(empty.state(), Some(&before));
}

#[test]
#[ignore = "test-harness child only; parent proves signal and storage boundaries"]
fn usd_trade_commit_sigkill_child() {
    let file = std::env::var_os("USD_TEST_CRASH_CHECKPOINT").expect("parent-owned test DB");
    let stage = match std::env::var("USD_TEST_CRASH_POINT").unwrap().as_str() {
        "before_commit" => "before_commit",
        "after_commit" => "after_commit",
        _ => panic!("test fault point"),
    };
    let s = setup();
    let [old, new] = s
        .previous_eligible
        .map(|d| UsdrubfDay::from_sealed(&s.dataset, usd(d, 102, true, None)).unwrap());
    let mut j = Checkpoint::open(std::path::Path::new(&file), s.clone(), false).unwrap();
    j.crash_at = Some(stage);
    let _ = j
        .admit(&s, &trade_day(&s, 27, false, None), &old, &new)
        .unwrap();
    panic!("expected actual child SIGKILL");
}

#[test]
fn usd_trade_crash_before_commit_and_lost_reply_after_commit() {
    use std::{os::unix::process::ExitStatusExt, process::Command};
    for (stage, advanced) in [("before_commit", 1), ("after_commit", 0)] {
        let s = setup();
        let [old, new] = s
            .previous_eligible
            .map(|d| UsdrubfDay::from_sealed(&s.dataset, usd(d, 102, true, None)).unwrap());
        let dir = Directory::new();
        let mut j = Checkpoint::open(&dir.state(), s.clone(), true).unwrap();
        j.admit(&s, &trade_day(&s, 26, false, None), &old, &new)
            .unwrap();
        assert!(j.state().unwrap()["model"]["pending"]["Entry"].is_object());
        drop(j);
        let out = Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "tests::usd_reference_tests::usd_trade_commit_sigkill_child",
            ])
            .env("USD_TEST_CRASH_CHECKPOINT", dir.state())
            .env("USD_TEST_CRASH_POINT", stage)
            .output()
            .unwrap();
        assert_eq!(
            out.status.signal(),
            Some(libc::SIGKILL),
            "{stage}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let mut recovered = Checkpoint::open(&dir.state(), s.clone(), false).unwrap();
        assert_eq!(
            recovered.state().unwrap()["model"]["position"].is_null(),
            advanced == 1
        );
        assert_eq!(
            recovered
                .admit(&s, &trade_day(&s, 27, false, None), &old, &new)
                .unwrap(),
            Poll::Observed {
                advanced,
                cursor: 27,
                sealed: false
            }
        );
        let s = recovered.state().unwrap();
        assert_eq!(s["model"]["position"]["price"], 104.25);
        assert_eq!(
            s["model"]["events"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|e| e["role"] == "entry")
                .count(),
            1
        );
    }
}
