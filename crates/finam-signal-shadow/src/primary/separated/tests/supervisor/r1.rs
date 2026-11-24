use super::super::super::supervisor::ArtifactPhase;
use super::*;
use finam_shadow_models::local::inbox::{AckPhase, AckStatus};
#[derive(Clone, Copy, Debug)]
enum Change {
    Close,
    Deadline,
    Stop,
}
#[derive(Clone, Copy, Debug)]
enum Case {
    Ack(AckPhase, Change),
    Artifact(ArtifactPhase, bool),
    BoundedArtifact,
    ParentExport(bool),
}
#[test]
fn parent_record_export_timeout_never_issues_a_verified_receipt() {
    exercise(Case::ParentExport(true));
}
#[test]
fn parent_record_existing_path_refuses_without_overwrite_or_readoption() {
    exercise(Case::ParentExport(false));
}
#[test]
fn bounded_artifact_join_is_in_parent_witness_not_candidate_marker() {
    exercise(Case::BoundedArtifact);
}
#[test]
fn ack_commit_readback_cuts_record_terminal_outcomes_without_losing_peer_evidence() {
    for phase in [
        AckPhase::BeforeCommit,
        AckPhase::AfterCommit,
        AckPhase::AfterReadback,
    ] {
        for change in [Change::Close, Change::Deadline, Change::Stop] {
            exercise(Case::Ack(phase, change));
        }
    }
}
#[test]
fn timed_out_artifact_task_can_only_leave_unpublished_candidate_after_cleanup() {
    for phase in [
        ArtifactPhase::BeforeStage,
        ArtifactPhase::BeforeCandidate,
        ArtifactPhase::BeforeFsync,
        ArtifactPhase::AfterFsync,
    ] {
        exercise(Case::Artifact(phase, false));
    }
}
#[test]
fn parent_drop_during_artifact_fsync_cannot_publish_completion() {
    exercise(Case::Artifact(ArtifactPhase::BeforeFsync, true));
}
pub(super) fn produce_unqualified_child() {
    exercise(Case::Ack(AckPhase::AfterReadback, Change::Deadline));
}
fn exercise(case: Case) {
    with_fixture_clock(usd::T, || {
        let _scope = crate::timing::share_fixture_clock();
        let d = Dir::new();
        let external = std::env::var_os("FINAM_ENTRY_CHILD_OUTPUT");
        let output = external
            .as_ref()
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| d.0.join("r1"));
        let root = StopHandle::default();
        let mut group = usd::prepared()
            .into_separated(&output, root.clone())
            .unwrap();
        if external.is_some() {
            super::evidence::fixture_inputs(&mut group);
        }
        let shared = group.shared.clone();
        let context = super::super::super::entry::context(&group).unwrap();
        let (send, reached) = std::sync::mpsc::channel();
        let (release, wait) = std::sync::mpsc::channel();
        let wait = Mutex::new(wait);
        match case {
            Case::ParentExport(_) => (),
            Case::BoundedArtifact => {
                *shared.artifact_probe.lock().unwrap() = Some(Arc::new(move |phase| {
                    if phase == ArtifactPhase::BeforeFsync {
                        std::thread::sleep(Duration::from_millis(80));
                    }
                }))
            }
            Case::Ack(wanted, _) => {
                *shared.ack_probe.lock().unwrap() = Some(Arc::new(move |i, phase| {
                    if i == Riz6 && phase == wanted {
                        send.send(()).unwrap();
                        wait.lock().unwrap().recv().unwrap();
                    }
                }))
            }
            Case::Artifact(wanted, _) => {
                *shared.artifact_probe.lock().unwrap() = Some(Arc::new(move |phase| {
                    if phase == wanted {
                        send.send(()).unwrap();
                        wait.lock().unwrap().recv().unwrap();
                    }
                }))
            }
        }
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let (clients, mut peers) = sockets([Usdrubf, Riz6].into_iter()).await;
            let (send, mut receive) = mpsc::channel(8);
            let run = group
                .run_with(move |source_owner| source(source_owner, clients.clone(), send.clone()));
            let mut task = tokio::spawn(run);
            for (_, p) in &mut peers {
                super::joint::handshake(p).await;
            }
            let mut feedback = BTreeMap::new();
            for _ in 0..2 {
                let (i, f) = receive.recv().await.unwrap();
                feedback.insert(i, f);
            }
            for minute in 0..=10 {
                let stamp = usd::T + minute * 60_000;
                go(stamp + 100);
                for (i, p) in &mut peers {
                    // Keep RI's first completed slot unavailable until the
                    // healthy peer has really ACKed. Worker scheduling order
                    // is not an admission or durability guarantee.
                    if minute == 10 && *i == Riz6 {
                        continue;
                    }
                    pong(p).await;
                    p.send(message(*i, stamp)).await.unwrap();
                    ack(feedback.get_mut(i).unwrap(), stamp + 100).await;
                }
            }
            go(usd::T + 601_100);
            let (_, usd_peer) = peers.iter_mut().find(|(i, _)| *i == Usdrubf).unwrap();
            usd_peer
                .send(message(Usdrubf, usd::T + 600_000))
                .await
                .unwrap();
            until("healthy peer ACK before RI fault barrier", || {
                shared
                    .control
                    .lock()
                    .unwrap()
                    .life
                    .lane(Usdrubf)
                    .unwrap()
                    .cursors()
                    .1
                    == 1
            })
            .await;
            let (_, ri_peer) = peers.iter_mut().find(|(i, _)| *i == Riz6).unwrap();
            ri_peer.send(message(Riz6, usd::T + 600_000)).await.unwrap();
            let running;
            match case {
                Case::BoundedArtifact | Case::ParentExport(_) => {
                    until("qualified prefix before bounded export", || {
                        let c = shared.control.lock().unwrap();
                        [Usdrubf, Riz6]
                            .iter()
                            .all(|i| c.life.lane(*i).unwrap().cursors().1 == 1)
                    })
                    .await;
                    running = crate::timing::run_fixture_clock();
                    root.stop();
                }
                Case::Ack(_, change) => {
                    until("ACK barrier", || reached.try_recv().is_ok()).await;
                    assert_eq!(
                        shared
                            .control
                            .lock()
                            .unwrap()
                            .life
                            .lane(Usdrubf)
                            .unwrap()
                            .cursors()
                            .1,
                        1
                    );
                    match change {
                        Change::Close => shared.gates.lock().unwrap()[&Riz6].fault(
                            crate::socket::primary::Failure {
                                generation: 1,
                                kind: crate::socket::primary::Kind::Close,
                                liveness: None,
                            },
                        ),
                        Change::Deadline => go(usd::T + 602_001),
                        Change::Stop => root.stop(),
                    }
                    release.send(()).unwrap();
                    until("durable terminal ACK", || {
                        shared
                            .control
                            .lock()
                            .unwrap()
                            .life
                            .lane(Riz6)
                            .unwrap()
                            .cursors()
                            .1
                            == 1
                    })
                    .await;
                    running = crate::timing::run_fixture_clock();
                    root.stop();
                }
                Case::Artifact(_, cancel) => {
                    until("both qualified model cursors", || {
                        let c = shared.control.lock().unwrap();
                        [Usdrubf, Riz6]
                            .iter()
                            .all(|i| c.life.lane(*i).unwrap().cursors().1 == 1)
                    })
                    .await;
                    running = crate::timing::run_fixture_clock();
                    root.stop();
                    until("artifact barrier", || reached.try_recv().is_ok()).await;
                    if cancel {
                        task.abort();
                        assert!(task.await.unwrap_err().is_cancelled());
                        release.send(()).unwrap();
                        until("late unpublished candidate", || {
                            std::fs::read(output.join("completion.candidate.json"))
                                .is_ok_and(|b| serde_json::from_slice::<Value>(&b).is_ok())
                        })
                        .await;
                        assert!(!output.join("completion.json").exists());
                        return;
                    }
                }
            }
            let mut result = (&mut task).await.unwrap().unwrap();
            match case {
                Case::ParentExport(late) => {
                    let path = output.join("parent-result.candidate.json");
                    if late {
                        assert!(super::super::super::entry::finish_over_budget(
                            &output, context, result
                        )
                        .is_err());
                        let record: Value =
                            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
                        assert_eq!(record["publication"], "UNPUBLISHED_PARENT_RECORD");
                    } else {
                        std::fs::write(&path, b"preexisting-not-trusted").unwrap();
                        assert!(
                            super::super::super::entry::finish(&output, context, result).is_err()
                        );
                        assert_eq!(std::fs::read(path).unwrap(), b"preexisting-not-trusted");
                    }
                    assert!(!output.join("completion.json").exists());
                }
                Case::BoundedArtifact => {
                    let pin = result.completion.unwrap();
                    let candidate: Value = serde_json::from_slice(
                        &std::fs::read(output.join("completion.candidate.json")).unwrap(),
                    )
                    .unwrap();
                    assert!(
                        pin.stop().elapsed_ms
                            >= candidate["stop"]["elapsed_ms"].as_u64().unwrap() + 60,
                        "parent witness must include artifact fsync/join latency"
                    );
                    reader::inspect(&output, &pin).unwrap();
                    assert!(!output.join("completion.json").exists());
                }
                Case::Ack(_, change) => {
                    assert!(
                        result.source_tasks_joined
                            && result.model_worker_joined
                            && result.artifact_writer_joined,
                        "{case:?}: {result:?}"
                    );
                    let pin = result.completion.as_ref().unwrap().clone();
                    if external.is_some() {
                        use std::io::Write;
                        let report =
                            super::super::super::entry::finish(&output, context, result).unwrap();
                        println!("{report}");
                        std::io::stdout().flush().unwrap();
                        return; // No semantic readback in the observer process.
                    }
                    let proof = reader::inspect(&output, &pin).unwrap();
                    for lane in proof["lanes"].as_array().unwrap() {
                        assert_eq!(lane["consumer_slots"], 1);
                        assert_eq!(
                            lane["qualified_consumer_slots"],
                            if lane["instrument"] == "riz6" { 0 } else { 1 }
                        );
                        assert_eq!(lane["md_eod_complete"], false);
                    }
                    let seed = shared.bindings[&Riz6].seed_len;
                    let ack = shared
                        .inbox
                        .lock()
                        .unwrap()
                        .ack_record(Riz6.symbol(), seed + 1)
                        .unwrap()
                        .unwrap();
                    assert_eq!(
                        ack.outcome.unwrap().status,
                        match change {
                            Change::Close => AckStatus::ContinuityLost,
                            Change::Deadline => AckStatus::Late,
                            Change::Stop => AckStatus::Stopped,
                        }
                    );
                    assert_eq!(
                        shared.models.lock().unwrap().export().unwrap()["revision"],
                        2,
                        "one effect per source"
                    );
                    assert!(
                        !output.join("completion.json").exists(),
                        "candidate is never an official marker"
                    );
                    assert_missing_ack_materialization(&output, &pin);
                }
                Case::Artifact(..) => {
                    assert!(
                        result.completion.is_none() && !result.artifact_writer_joined,
                        "{result:?}"
                    );
                    assert!(!output.join("completion.json").exists());
                    release.send(()).unwrap();
                    assert!(result.join_remaining_artifact(3000).await);
                    assert!(
                        result.completion.is_none(),
                        "late cleanup must not mint a Pin"
                    );
                    assert!(!output.join("completion.json").exists());
                }
            }
            drop(running);
        });
    });
}
#[test]
fn failed_before_subscribe_generation_two_then_generation_three_continues_and_reader_checks_each_attempt(
) {
    with_fixture_clock(usd::T, || {
        let _scope = crate::timing::share_fixture_clock();
        let d = Dir::new();
        let output = d.0.join("attempts");
        let root = StopHandle::default();
        let group = usd::prepared()
            .into_separated(&output, root.clone())
            .unwrap();
        let shared = group.shared.clone();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let (clients, mut peers) = sockets([Usdrubf, Riz6].into_iter()).await;
            let mut failed = super::joint::replacement(&clients, Riz6).await;
            let mut success = super::joint::replacement(&clients, Riz6).await;
            let (send, mut receive) = mpsc::channel(8);
            let run = group.run_with(move |o| source(o, clients.clone(), send.clone()));
            let feed = async {
                for (_, p) in &mut peers {
                    super::joint::handshake(p).await;
                }
                let mut feedback = BTreeMap::new();
                for _ in 0..2 {
                    let (i, f) = receive.recv().await.unwrap();
                    feedback.insert(i, f);
                }
                for minute in 0..=10 {
                    let stamp = usd::T + minute * 60_000;
                    go(stamp + 100);
                    for (i, p) in &mut peers {
                        p.send(message(*i, stamp)).await.unwrap();
                        ack(feedback.get_mut(i).unwrap(), stamp + 100).await;
                    }
                }
                go(usd::T + 601_100);
                for (i, p) in &mut peers {
                    p.send(message(*i, usd::T + 600_000)).await.unwrap();
                }
                until("initial model prefix", || {
                    shared
                        .control
                        .lock()
                        .unwrap()
                        .life
                        .lane(Riz6)
                        .unwrap()
                        .cursors()
                        .1
                        == 1
                })
                .await;
                go(usd::T + 650_000);
                peers
                    .iter_mut()
                    .find(|(i, _)| *i == Riz6)
                    .unwrap()
                    .1
                    .send(Message::Close(None))
                    .await
                    .unwrap();
                // Real physical attempt g2 ends before HANDSHAKE/SUBSCRIBE.
                failed.send(Message::Close(None)).await.unwrap();
                super::joint::handshake(&mut success).await;
                let mut recovered = None;
                for _ in 0..2 {
                    let (i, f) = receive.recv().await.unwrap();
                    assert_eq!(i, Riz6);
                    recovered = Some(f);
                }
                let mut recovered = recovered.unwrap();
                go(usd::T + 660_100);
                success.send(message(Riz6, usd::T + 660_000)).await.unwrap();
                ack(&mut recovered, now_ms()).await;
                until("g3 native ready without repeated model effect", || {
                    let c = shared.control.lock().unwrap();
                    let ri = c.life.lane(Riz6).unwrap();
                    ri.generation() == 3 && ri.source() == lifecycle::SourceState::Ready
                })
                .await;
                assert_eq!(
                    shared.models.lock().unwrap().export().unwrap()["revision"],
                    2
                );
                let clock = crate::timing::run_fixture_clock();
                root.stop();
                clock
            };
            let (finished, _clock) = tokio::join!(run, feed);
            let result = finished.unwrap();
            let pin = result.completion.unwrap();
            let proof = reader::inspect(&output, &pin).unwrap();
            assert!(proof["lanes"]
                .as_array()
                .unwrap()
                .iter()
                .all(|l| l["consumer_slots"] == 1));
            assert_attempt_mutants(&output, &pin);
        });
    });
}
fn assert_attempt_mutants(output: &Path, pin: &super::super::super::supervisor::Pin) {
    let control = std::fs::read(output.join("separated-control.jsonl")).unwrap();
    let candidate = std::fs::read(output.join("completion.candidate.json")).unwrap();
    let rows = std::str::from_utf8(&control)
        .unwrap()
        .lines()
        .map(|s| serde_json::from_str::<Value>(s).unwrap()["payload"].clone())
        .collect::<Vec<_>>();
    for (name, g, alter) in [
        ("primary_recovery_attempt_prepared", 2, false),
        ("primary_recovery_attempt_failed", 2, false),
        ("primary_recovery_attempt_prepared", 3, false),
        ("primary_recovery_attempt_prepared", 3, true),
        ("primary_recovery_attempt_failed", 2, true),
    ] {
        let mut changed = rows.clone();
        let before = changed.len();
        if alter {
            let r = changed
                .iter_mut()
                .find(|r| {
                    r["kind"] == "transport"
                        && r["data"]["instrument"] == "riz6"
                        && r["data"]["event"]["event"] == name
                        && (r["data"]["event"]["generation"] == g
                            || r["data"]["event"]["audit"]["generation"] == g)
                })
                .unwrap();
            if name == "primary_recovery_attempt_failed" {
                r["data"]["event"]["audit"]["attempt"] = json!(99);
            } else {
                r["data"]["event"]["attempt"] = json!(99);
            }
        } else {
            changed.retain(|r| {
                !(r["kind"] == "transport"
                    && r["data"]["instrument"] == "riz6"
                    && r["data"]["event"]["event"] == name
                    && (r["data"]["event"]["generation"] == g
                        || r["data"]["event"]["audit"]["generation"] == g))
            });
        }
        assert_eq!(
            changed.len() + usize::from(!alter),
            before,
            "one exact mutation"
        );
        let mut bytes = Vec::new();
        let mut head = "0".repeat(64);
        for (n, row) in changed.iter_mut().enumerate() {
            row["sequence"] = json!(n);
            row["previous_sha256"] = json!(head);
            head = crate::seed::digest(&serde_json::to_vec(row).unwrap());
            serde_json::to_writer(&mut bytes, &json!({"payload":row,"sha256":head})).unwrap();
            bytes.push(b'\n');
        }
        std::fs::write(output.join("separated-control.jsonl"), bytes).unwrap();
        let mut done: Value = serde_json::from_slice(&candidate).unwrap();
        done["files"] = reader::file_pins(output).unwrap();
        std::fs::remove_file(output.join("completion.candidate.json")).unwrap();
        let forged = reader::write_completion(output, &done).unwrap();
        assert!(
            reader::inspect(output, &forged).is_err(),
            "missing {name} g{g}"
        );
    }
    std::fs::write(output.join("separated-control.jsonl"), control).unwrap();
    std::fs::write(output.join("completion.candidate.json"), candidate).unwrap();
    reader::inspect(output, pin).unwrap();
}
fn assert_missing_ack_materialization(output: &Path, pin: &super::super::super::supervisor::Pin) {
    let original = std::fs::read(output.join("separated-control.jsonl")).unwrap();
    let candidate = std::fs::read(output.join("completion.candidate.json")).unwrap();
    let original_rows = std::str::from_utf8(&original)
        .unwrap()
        .lines()
        .map(|s| serde_json::from_str::<Value>(s).unwrap()["payload"].clone())
        .collect::<Vec<_>>();
    for duplicate in [false, true] {
        let mut rows = original_rows.clone();
        let before = rows.len();
        if duplicate {
            let row = rows
                .iter()
                .find(|r| {
                    r["kind"] == "consumer_cursor_checked" && r["data"]["instrument"] == "riz6"
                })
                .unwrap()
                .clone();
            rows.insert(rows.len() - 1, row);
        } else {
            rows.retain(|r| {
                !(r["kind"] == "consumer_cursor_checked" && r["data"]["instrument"] == "riz6")
            });
        }
        assert_eq!(rows.len(), if duplicate { before + 1 } else { before - 1 });
        let mut bytes = Vec::new();
        let mut head = "0".repeat(64);
        for (n, row) in rows.iter_mut().enumerate() {
            row["sequence"] = json!(n);
            row["previous_sha256"] = json!(head);
            head = crate::seed::digest(&serde_json::to_vec(row).unwrap());
            serde_json::to_writer(&mut bytes, &json!({"payload":row,"sha256":head})).unwrap();
            bytes.push(b'\n');
        }
        std::fs::write(output.join("separated-control.jsonl"), bytes).unwrap();
        let mut done: Value = serde_json::from_slice(&candidate).unwrap();
        done["files"] = reader::file_pins(output).unwrap();
        std::fs::remove_file(output.join("completion.candidate.json")).unwrap();
        let forged = reader::write_completion(output, &done).unwrap();
        let proof = reader::inspect(output, &forged).unwrap();
        assert!(proof["lanes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["instrument"] == "usdrubf" && l["qualified_consumer_slots"] == 1));
        assert!(proof["lanes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["instrument"] == "riz6" && l["qualified_consumer_slots"] == 0));
    }
    std::fs::write(output.join("separated-control.jsonl"), original).unwrap();
    std::fs::write(output.join("completion.candidate.json"), candidate).unwrap();
    reader::inspect(output, pin).unwrap();
}
