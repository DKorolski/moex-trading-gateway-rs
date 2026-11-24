//! Local crash/replay storage tests. Not an observed FINAM session.
use super::*;
use crate::local::inbox::{Frontiers, Inbox};

fn checkpoints(t: &Temp, symbol: &str) -> Vec<(String, u64, Vec<u8>, String)> {
    let conn =
        rusqlite::Connection::open_with_flags(t.db(), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap();
    let mut stmt = conn
        .prepare(
            "SELECT id,source_sequence,checkpoint,state FROM arms WHERE instrument=?1 ORDER BY id",
        )
        .unwrap();
    stmt.query_map([symbol], |r| {
        Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
    })
    .unwrap()
    .collect::<rusqlite::Result<_>>()
    .unwrap()
}

fn deliver(inbox: &mut Inbox, journal: &mut Journal, c: &Candle) {
    let r = inbox
        .deliver_checked(journal, &c.instrument, |_| Ok(()))
        .unwrap()
        .unwrap();
    assert_eq!(r.input_sha256, c.sha256().unwrap());
    assert_eq!(r.result_ids.len(), 2);
}
#[test]
fn immutable_manifest_pin_matches_create_apply_reopen_and_readonly_inspection() {
    let t = Temp::new();
    let m = manifest();
    let expected = m.sha256().unwrap();
    let path = t.0.join("inbox.sqlite");
    let mut inbox = Inbox::create(&path, m.clone()).unwrap();
    let mut journal = Journal::create(&t.db(), m.clone()).unwrap();
    assert_eq!(journal.manifest_sha256().unwrap(), expected);
    let c = event(&m, 2, 0);
    inbox.append_declared(c.clone()).unwrap();
    deliver(&mut inbox, &mut journal, &c);
    let second = event(&m, 2, 1);
    inbox.append_declared(second.clone()).unwrap();
    deliver(&mut inbox, &mut journal, &second);
    let batch = journal
        .committed_inputs("RIZ6", &[c.source_sequence, second.source_sequence])
        .unwrap();
    assert_eq!(batch[0].as_ref().unwrap().candle, c);
    assert_eq!(batch[1].as_ref().unwrap().candle, second);
    assert_eq!(journal.manifest_sha256().unwrap(), expected);
    drop(inbox);
    drop(journal);
    let before = std::fs::read(&path).unwrap();
    let model_before = std::fs::read(t.db()).unwrap();
    assert_eq!(
        Inbox::inspect(&path, m.clone()).unwrap()["manifest_sha256"],
        expected
    );
    assert_eq!(
        Journal::inspect(&t.db(), m.clone()).unwrap()["manifest_sha256"],
        expected
    );
    assert_eq!(
        Journal::open(&t.db(), m.clone())
            .unwrap()
            .manifest_sha256()
            .unwrap(),
        expected
    );
    let mut foreign = m;
    foreign.generation.push_str("-foreign");
    assert!(Inbox::open(&path, foreign.clone()).is_err());
    assert!(Journal::open(&t.db(), foreign).is_err());
    assert_eq!(std::fs::read(path).unwrap(), before);
    assert_eq!(std::fs::read(t.db()).unwrap(), model_before);
}
fn eight(t: &Temp) -> (Manifest, Inbox, Journal) {
    let m = manifest();
    let mut inbox = Inbox::create(&t.0.join("inbox.sqlite"), m.clone()).unwrap();
    let mut journal = Journal::create(&t.db(), m.clone()).unwrap();
    for slot in 0..8 {
        for symbol in 0..3 {
            let c = event(&m, symbol, slot);
            inbox.append_declared(c.clone()).unwrap();
            deliver(&mut inbox, &mut journal, &c);
        }
    }
    (m, inbox, journal)
}
#[test]
fn source_frontier_advances_without_consumer_and_survives_reopen() {
    let t = Temp::new();
    let m = manifest();
    let c = event(&m, 2, 0);
    let initial = c.source_sequence - 1;
    let mut inbox = Inbox::create(&t.0.join("inbox.sqlite"), m.clone()).unwrap();
    assert_eq!(inbox.append_declared(c.clone()).unwrap(), c);
    assert_eq!(
        inbox.frontiers("RIZ6").unwrap(),
        Frontiers {
            ingested: initial + 1,
            consumed: initial
        }
    );
    // Response lost after commit/readback. Retrying is exact lookup only.
    drop(inbox);
    let mut inbox = Inbox::open(&t.0.join("inbox.sqlite"), m.clone()).unwrap();
    assert_eq!(inbox.append_declared(c.clone()).unwrap(), c);
    let mut journal = Journal::create(&t.db(), m).unwrap();
    deliver(&mut inbox, &mut journal, &c);
    assert_eq!(
        inbox.frontiers("RIZ6").unwrap(),
        Frontiers {
            ingested: initial + 1,
            consumed: initial + 1
        }
    );
    assert!(inbox
        .deliver_checked(&mut journal, "RIZ6", |_| Ok(()))
        .unwrap()
        .is_none());
    assert_eq!(journal.export().unwrap()["revision"], 1);
}
#[test]
fn immutable_source_never_rewrites_prices_or_original_receipt_clocks() {
    let t = Temp::new();
    let m = manifest();
    let c = event(&m, 2, 0);
    let mut inbox = Inbox::create(&t.0.join("inbox.sqlite"), m.clone()).unwrap();
    inbox.append_declared(c.clone()).unwrap();
    let mut changed = c.clone();
    changed.data.close = "100.2".into();
    changed.data.high = "100.2".into();
    assert!(inbox.append_declared(changed).is_err());
    let mut changed = c.clone();
    changed.received_ms += 1;
    changed.durable_ms += 1;
    changed.source_processed_ms += 1;
    assert!(inbox.append_declared(changed).is_err());
    assert!(inbox.append_declared(event(&m, 2, 2)).is_err());
    assert_eq!(inbox.read("RIZ6", c.source_sequence).unwrap(), Some(c));
}
#[test]
fn sql_result_readback_must_precede_cursor_and_failed_guard_keeps_ahead_prefix() {
    for fail_at in [1, 2, 3] {
        let t = Temp::new();
        let m = manifest();
        let c = event(&m, 2, 0);
        let mut inbox = Inbox::create(&t.0.join("inbox.sqlite"), m.clone()).unwrap();
        let mut journal = Journal::create(&t.db(), m.clone()).unwrap();
        inbox.append_declared(c.clone()).unwrap();
        let mut n = 0;
        assert!(inbox
            .deliver_checked(&mut journal, "RIZ6", |_| {
                n += 1;
                anyhow::ensure!(n != fail_at, "synthetic admission/STOP deadline");
                Ok(())
            })
            .is_err());
        assert_eq!(
            inbox.frontiers("RIZ6").unwrap().consumed,
            c.source_sequence - 1
        );
        let before = journal.export().unwrap();
        assert_eq!(before["revision"], if fail_at == 1 { 0 } else { 1 });
        drop(inbox);
        drop(journal);
        let mut inbox = Inbox::open(&t.0.join("inbox.sqlite"), m.clone()).unwrap();
        let mut journal = Journal::open(&t.db(), m).unwrap();
        deliver(&mut inbox, &mut journal, &c);
        assert_eq!(journal.export().unwrap()["revision"], 1);
        if fail_at != 1 {
            assert_eq!(journal.export().unwrap(), before);
        }
    }
}
#[test]
fn ri_pause_preserves_eight_inputs_and_all_model_state_while_usd_and_imoexf_advance() {
    let t = Temp::new();
    let (m, mut inbox, mut journal) = eight(&t);
    let before = journal.export().unwrap();
    let saved_checkpoints = checkpoints(&t, "RIZ6");
    let ri_before: Vec<_> = before["states"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["arm"].as_str().unwrap().starts_with("RIZ6/"))
        .cloned()
        .collect();
    assert_eq!(ri_before.len(), 2);
    let ri_cursor = inbox.frontiers("RIZ6").unwrap();
    // No RI model callback during recovery. Producer is free to retain a
    // later historical input even if this consumer's live deadline expires.
    let ri = event(&m, 2, 8);
    inbox.append_declared(ri.clone()).unwrap();
    assert!(inbox
        .deliver_checked(&mut journal, "RIZ6", |_| anyhow::bail!(
            "INCOMPLETE model deadline"
        ))
        .is_err());
    for symbol in 0..2 {
        let c = event(&m, symbol, 8);
        inbox.append_declared(c.clone()).unwrap();
        deliver(&mut inbox, &mut journal, &c);
    }
    let after = journal.export().unwrap();
    let ri_after: Vec<_> = after["states"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["arm"].as_str().unwrap().starts_with("RIZ6/"))
        .cloned()
        .collect();
    assert_eq!(ri_after, ri_before);
    assert_eq!(checkpoints(&t, "RIZ6"), saved_checkpoints);
    assert_eq!(
        inbox.frontiers("RIZ6").unwrap().consumed,
        ri_cursor.consumed
    );
    assert_eq!(
        inbox.frontiers("RIZ6").unwrap().ingested,
        ri_cursor.ingested + 1
    );
    assert_eq!(after["revision"], 26);
    // Reopen validates source prefix, independent cursor, checkpoints and
    // existing positions/pending as stored, without applying the ninth RI.
    drop(inbox);
    drop(journal);
    let inbox = Inbox::open(&t.0.join("inbox.sqlite"), m.clone()).unwrap();
    let journal = Journal::open(&t.db(), m).unwrap();
    assert_eq!(journal.export().unwrap(), after);
    assert_eq!(checkpoints(&t, "RIZ6"), saved_checkpoints);
    assert_eq!(inbox.read("RIZ6", ri.source_sequence).unwrap(), Some(ri));
}
#[test]
fn database_and_manifest_conflicts_are_detected_not_repaired() {
    for sql in [
        "UPDATE canonical SET sha=printf('%064d',0)",
        "UPDATE canonical SET previous=printf('%064d',0)",
        "UPDATE frontiers SET ingested=ingested+1 WHERE instrument='RIZ6'",
        "DELETE FROM deliveries WHERE instrument='RIZ6'",
        "UPDATE frontiers SET consumed=consumed-1 WHERE instrument='RIZ6'",
    ] {
        let t = Temp::new();
        let m = manifest();
        let c = event(&m, 2, 0);
        let mut inbox = Inbox::create(&t.0.join("inbox.sqlite"), m.clone()).unwrap();
        let mut journal = Journal::create(&t.db(), m.clone()).unwrap();
        inbox.append_declared(c.clone()).unwrap();
        deliver(&mut inbox, &mut journal, &c);
        drop(inbox);
        rusqlite::Connection::open(t.0.join("inbox.sqlite"))
            .unwrap()
            .execute_batch(sql)
            .unwrap();
        assert!(Inbox::open(&t.0.join("inbox.sqlite"), m).is_err(), "{sql}");
    }
    let t = Temp::new();
    let m = manifest();
    let inbox = Inbox::create(&t.0.join("inbox.sqlite"), m.clone()).unwrap();
    drop(inbox);
    let mut other = m;
    other.generation.push_str("-other");
    assert!(Inbox::open(&t.0.join("inbox.sqlite"), other).is_err());
}
#[test]
fn wrong_model_generation_or_conflicting_ahead_result_cannot_be_acknowledged() {
    let t = Temp::new();
    let m = manifest();
    let c = event(&m, 2, 0);
    let mut inbox = Inbox::create(&t.0.join("inbox.sqlite"), m.clone()).unwrap();
    inbox.append_declared(c.clone()).unwrap();
    let mut other = m.clone();
    other.generation.push_str("-other");
    let mut j = Journal::create(&t.db(), other).unwrap();
    assert!(inbox.deliver_checked(&mut j, "RIZ6", |_| Ok(())).is_err());
    let mut j = Journal::create(&t.0.join("correct.sqlite"), m).unwrap();
    let mut changed = c.clone();
    changed.data.close = "100.2".into();
    changed.data.high = "100.2".into();
    j.apply(changed).unwrap();
    assert!(inbox.deliver_checked(&mut j, "RIZ6", |_| Ok(())).is_err());
    assert_eq!(
        inbox.frontiers("RIZ6").unwrap().consumed,
        c.source_sequence - 1
    );
}
#[test]
fn cursor_cannot_outlive_its_model_result() {
    let t = Temp::new();
    let (m, mut inbox, _) = eight(&t);
    let mut empty = Journal::create(&t.0.join("empty.sqlite"), m).unwrap();
    assert!(inbox
        .deliver_checked(&mut empty, "RIZ6", |_| Ok(()))
        .is_err());
}
#[test]
fn split_claim_releases_ingress_and_repeated_ack_is_readback_only() {
    let t = Temp::new();
    let m = manifest();
    let mut inbox = Inbox::create(&t.0.join("inbox.sqlite"), m.clone()).unwrap();
    let mut journal = Journal::create(&t.db(), m.clone()).unwrap();
    let a = event(&m, 2, 0);
    inbox.append_declared(a.clone()).unwrap();
    let pending = inbox.prepare_delivery(&journal, "RIZ6").unwrap().unwrap();
    let duplicate = inbox.prepare_delivery(&journal, "RIZ6").unwrap().unwrap();
    // No &mut Inbox borrow / SQL transaction survives the claim. Another
    // instrument can append while numerical work is still outstanding.
    let b = event(&m, 1, 0);
    inbox.append_declared(b.clone()).unwrap();
    assert_eq!(inbox.read("USDRUBF", b.source_sequence).unwrap(), Some(b));
    let applied = pending.apply(&mut journal).unwrap();
    let repeated = duplicate.apply(&mut journal).unwrap();
    let before = journal.export().unwrap();
    let receipt = inbox.acknowledge(&journal, applied, |_| Ok(())).unwrap();
    assert_eq!(
        inbox.acknowledge(&journal, repeated, |_| Ok(())).unwrap(),
        receipt
    );
    assert_eq!(journal.export().unwrap(), before);
    assert_eq!(before["revision"], 1);
}
fn ack_intent(c: &Candle) -> crate::local::inbox::AckIntent {
    use crate::local::inbox::*;
    AckIntent {
        epoch: AckEpoch {
            generation: 1,
            revision: 0,
        },
        started: AckPoint {
            at_ms: c.end_ms + 1100,
            mono_ms: 100,
        },
        deadline_ms: c.end_ms + 1901,
    }
}
#[test]
fn ack_outbox_is_atomic_with_cursor_survives_reopen_and_cannot_be_upgraded_from_late() {
    use crate::local::inbox::*;
    let t = Temp::new();
    let m = manifest();
    let path = t.0.join("inbox.sqlite");
    let mut inbox = Inbox::create(&path, m.clone()).unwrap();
    let mut journal = Journal::create(&t.db(), m.clone()).unwrap();
    let c = event(&m, 2, 0);
    inbox.append_declared(c.clone()).unwrap();
    let applied = inbox
        .prepare_delivery(&journal, "RIZ6")
        .unwrap()
        .unwrap()
        .apply(&mut journal)
        .unwrap();
    let before = journal.export().unwrap();
    inbox
        .acknowledge_observed(
            &journal,
            applied,
            |_| Ok(ack_intent(&c)),
            |phase| {
                let read = rusqlite::Connection::open_with_flags(
                    &path,
                    rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
                )
                .unwrap();
                let count = read
                    .query_row("SELECT COUNT(*) FROM ack_outbox", [], |r| {
                        r.get::<_, u64>(0)
                    })
                    .unwrap();
                assert_eq!(
                    count,
                    if phase == AckPhase::BeforeCommit {
                        0
                    } else {
                        1
                    }
                );
            },
        )
        .unwrap();
    drop(inbox);
    let mut inbox = Inbox::open(&path, m.clone()).unwrap();
    let pending = inbox
        .ack_record("RIZ6", c.source_sequence)
        .unwrap()
        .unwrap();
    assert!(pending.outcome.is_none() && !pending.qualified());
    assert_eq!(inbox.frontiers("RIZ6").unwrap().consumed, c.source_sequence);
    assert!(inbox.prepare_delivery(&journal, "RIZ6").unwrap().is_none());
    assert_eq!(
        journal.export().unwrap(),
        before,
        "no repeated model effect"
    );
    let outcome = AckOutcome {
        status: AckStatus::Late,
        completed: AckPoint {
            at_ms: c.end_ms + 2001,
            mono_ms: 1001,
        },
        observed_epoch: pending.intent.epoch.clone(),
        continuity_proven: true,
        stop_observed: false,
    };
    let terminal = inbox
        .complete_ack("RIZ6", c.source_sequence, outcome.clone())
        .unwrap();
    assert!(!terminal.qualified());
    assert_eq!(
        inbox
            .complete_ack("RIZ6", c.source_sequence, outcome)
            .unwrap(),
        terminal
    );
    let mut upgrade = terminal.outcome.clone().unwrap();
    upgrade.status = AckStatus::Qualified;
    upgrade.completed.at_ms = c.end_ms + 1200;
    upgrade.completed.mono_ms = 200;
    assert!(inbox
        .complete_ack("RIZ6", c.source_sequence, upgrade)
        .is_err());
    let inspected = Inbox::inspect(&path, m).unwrap();
    let row = inspected["lanes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["instrument"] == "RIZ6")
        .unwrap();
    assert_eq!(row["records"][0]["ack"]["outcome"]["status"], "Late");
}
#[cfg(unix)]
#[test]
fn ack_crash_child() {
    use crate::local::inbox::*;
    let Some(path) = std::env::var_os("FINAM_INBOX_ACK_CRASH_DIR") else {
        return;
    };
    let path = PathBuf::from(path);
    let m = manifest();
    let mut inbox = Inbox::open(&path.join("inbox.sqlite"), m.clone()).unwrap();
    let mut journal = Journal::open(&path.join("session.sqlite"), m.clone()).unwrap();
    let c = event(&m, 2, 0);
    let applied = inbox
        .prepare_delivery(&journal, "RIZ6")
        .unwrap()
        .unwrap()
        .apply(&mut journal)
        .unwrap();
    inbox
        .acknowledge_observed(
            &journal,
            applied,
            |_| Ok(ack_intent(&c)),
            |phase| {
                if phase == AckPhase::AfterCommit {
                    std::fs::write(path.join("ack-durable"), b"cursor-and-intent-committed")
                        .unwrap();
                    std::fs::File::open(path.join("ack-durable"))
                        .unwrap()
                        .sync_all()
                        .unwrap();
                    std::fs::File::create(path.join("ack-ready-to-kill")).unwrap();
                    std::thread::sleep(std::time::Duration::from_secs(30));
                    panic!("parent must SIGKILL after ACK commit before outcome");
                }
            },
        )
        .unwrap();
}
#[cfg(unix)]
#[test]
fn sigkill_after_ack_commit_keeps_pending_outbox_not_a_phantom_live_success() {
    use std::{
        process::{Command, Stdio},
        time::{Duration, Instant},
    };
    let t = Temp::new();
    let m = manifest();
    let path = t.0.join("inbox.sqlite");
    let mut inbox = Inbox::create(&path, m.clone()).unwrap();
    let journal = Journal::create(&t.db(), m.clone()).unwrap();
    let c = event(&m, 2, 0);
    inbox.append_declared(c.clone()).unwrap();
    drop(inbox);
    drop(journal);
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "local_tests::inbox::ack_crash_child"])
        .env("FINAM_INBOX_ACK_CRASH_DIR", &t.0)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let limit = Instant::now() + Duration::from_secs(15);
    while !t.0.join("ack-ready-to-kill").exists() {
        if Instant::now() > limit || child.try_wait().unwrap().is_some() {
            let _ = child.kill();
            let _ = child.wait();
            panic!("ACK child did not reach commit frontier");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    child.kill().unwrap();
    let status = child.wait().unwrap();
    use std::os::unix::process::ExitStatusExt;
    assert_eq!(status.signal(), Some(9));
    let inbox = Inbox::open(&path, m.clone()).unwrap();
    let journal = Journal::open(&t.db(), m).unwrap();
    let ack = inbox
        .ack_record("RIZ6", c.source_sequence)
        .unwrap()
        .unwrap();
    assert!(ack.outcome.is_none() && !ack.qualified());
    assert_eq!(inbox.frontiers("RIZ6").unwrap().consumed, c.source_sequence);
    assert!(inbox.prepare_delivery(&journal, "RIZ6").unwrap().is_none());
    assert_eq!(journal.export().unwrap()["revision"], 1);
}
#[test]
fn foreign_inbox_claim_and_model_staging_failure_do_not_grant_ack() {
    let t = Temp::new();
    let m = manifest();
    let mut a = Inbox::create(&t.0.join("a.sqlite"), m.clone()).unwrap();
    let mut b = Inbox::create(&t.0.join("b.sqlite"), m.clone()).unwrap();
    let mut journal = Journal::create(&t.db(), m.clone()).unwrap();
    let c = event(&m, 2, 0);
    a.append_declared(c.clone()).unwrap();
    b.append_declared(c.clone()).unwrap();
    let applied = a
        .prepare_delivery(&journal, "RIZ6")
        .unwrap()
        .unwrap()
        .apply(&mut journal)
        .unwrap();
    assert!(b.acknowledge(&journal, applied, |_| Ok(())).is_err());
    assert_eq!(b.frontiers("RIZ6").unwrap().consumed, c.source_sequence - 1);
    let good = event(&m, 1, 0);
    let mut malformed = good.clone();
    malformed.data.close = "999".into();
    let before = journal.export().unwrap();
    let error = journal.apply(malformed).unwrap_err();
    assert!(error.is::<crate::local::ModelStepFailure>());
    assert_eq!(journal.export().unwrap(), before);
    journal.apply(good).unwrap();
}

#[cfg(unix)]
#[test]
fn crash_child() {
    let Some(path) = std::env::var_os("FINAM_INBOX_CRASH_TEST_DIR") else {
        return;
    };
    let path = PathBuf::from(path);
    let m = manifest();
    let mut journal = Journal::open(&path.join("session.sqlite"), m.clone()).unwrap();
    let c = event(&m, 2, 8);
    journal.apply(c).unwrap();
    // Exact requested crash frontier: committed models, no inbox ACK yet.
    use std::io::Write;
    let mut marker = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path.join("sql-durable"))
        .unwrap();
    marker
        .write_all(b"committed-before-consumer-cursor\n")
        .unwrap();
    marker.sync_all().unwrap();
    // Its existence is only an interprocess signal. It is created AFTER the
    // first marker's sync_all, so the parent cannot kill before that fsync.
    std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path.join("ready-to-kill"))
        .unwrap();
    std::thread::sleep(std::time::Duration::from_secs(30));
    panic!("parent must SIGKILL at this frontier");
}
#[cfg(unix)]
#[test]
fn sigkill_after_model_commit_before_cursor_reopens_without_repeated_effect() {
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};
    let t = Temp::new();
    let (m, mut inbox, journal) = eight(&t);
    let c = event(&m, 2, 8);
    inbox.append_declared(c.clone()).unwrap();
    let cursor = inbox.frontiers("RIZ6").unwrap();
    drop(inbox);
    drop(journal);
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "local_tests::inbox::crash_child"])
        .env("FINAM_INBOX_CRASH_TEST_DIR", &t.0)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let limit = Instant::now() + Duration::from_secs(15);
    while !t.0.join("ready-to-kill").exists() {
        if Instant::now() >= limit || child.try_wait().unwrap().is_some() {
            let _ = child.kill();
            let _ = child.wait();
            panic!("child did not reach durable SQL/no-ACK frontier");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    // Wait until the complete marker, not just its new directory entry.
    while std::fs::read(t.0.join("sql-durable")).unwrap() != b"committed-before-consumer-cursor\n" {
        if Instant::now() >= limit {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("marker incomplete");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    child.kill().unwrap();
    let status = child.wait().unwrap();
    use std::os::unix::process::ExitStatusExt;
    assert_eq!(status.signal(), Some(9));
    let mut inbox = Inbox::open(&t.0.join("inbox.sqlite"), m.clone()).unwrap();
    assert_eq!(inbox.frontiers("RIZ6").unwrap(), cursor);
    let mut journal = Journal::open(&t.db(), m.clone()).unwrap();
    let before = journal.export().unwrap();
    assert_eq!(before["revision"], 25);
    deliver(&mut inbox, &mut journal, &c);
    assert_eq!(
        journal.export().unwrap(),
        before,
        "no repeated callback/state/effect/marks"
    );
    assert_eq!(inbox.frontiers("RIZ6").unwrap().consumed, c.source_sequence);
    assert!(inbox
        .deliver_checked(&mut journal, "RIZ6", |_| Ok(()))
        .unwrap()
        .is_none());
}
