//! Real async/writer STOP cuts, not terminal JSON forged to fit the reader.
use super::*;
#[derive(Clone, Copy)]
enum Cut {
    BeforeBind,
    BeforeAttempt,
    AllocatedReuse,
}
#[test]
fn stop_before_initial_bind_preserves_the_healthy_peer_without_inventing_a_subscription() {
    cut(Cut::BeforeBind);
}
#[test]
fn stop_before_first_attempt_keeps_exact_original_bound_generation() {
    cut(Cut::BeforeAttempt);
}
#[test]
fn stop_after_reuse_allocation_before_transport_materialization_keeps_peer_and_never_ready() {
    cut(Cut::AllocatedReuse);
}
fn cut(cut: Cut) {
    with_fixture_clock(usd::T, || {
        let _scope = crate::timing::share_fixture_clock();
        let d = Dir::new();
        let output = d.0.join("terminal-cuts");
        let root = StopHandle::default();
        let group = usd::prepared()
            .into_separated(&output, root.clone())
            .unwrap();
        let shared = group.shared.clone();
        let stopped = root.clone();
        *shared.transport_probe.lock().unwrap() = Some(Arc::new(move |i, e| {
            if i == Riz6
                && match cut {
                    Cut::BeforeBind => false,
                    Cut::BeforeAttempt => e["event"] == "primary_recovery_episode_started",
                    Cut::AllocatedReuse => e["event"] == "md_recovery_transport_reuse_allocated",
                }
            {
                stopped.stop();
            }
        }));
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let (clients, mut peers) = sockets([Usdrubf, Riz6].into_iter()).await;
            let (tx, mut rx) = mpsc::channel(8);
            let work = group.run_with(move |s| {
                let tail = s.instrument == Riz6 && matches!(cut, Cut::AllocatedReuse);
                source_with_tail(s, clients.clone(), tx.clone(), tail)
            });
            let task = tokio::spawn(work);
            for (i, p) in &mut peers {
                if *i != Riz6 || !matches!(cut, Cut::BeforeBind) {
                    joint::handshake(p).await;
                }
            }
            let mut feedback = BTreeMap::new();
            for _ in 0..2 {
                let (i, f) = rx.recv().await.unwrap();
                feedback.insert(i, f);
            }
            // Reuse/attempt cuts retain an actual qualified peer prefix.
            // Initial-bind STOP is tested immediately, with the original seed
            // prefix: do not hold a handshake beyond its real 5s budget while
            // manually jumping ten synthetic minutes to manufacture a peer.
            if !matches!(cut, Cut::BeforeBind) {
                for minute in 0..=10 {
                    let t = usd::T + minute * 60_000;
                    go(t + 100);
                    let (_, peer) = peers.iter_mut().find(|(i, _)| *i == Usdrubf).unwrap();
                    pong(peer).await;
                    peer.send(message(Usdrubf, t)).await.unwrap();
                    ack(feedback.get_mut(&Usdrubf).unwrap(), t + 100).await;
                    if !matches!(cut, Cut::BeforeBind)
                        && minute < 10
                        && !(matches!(cut, Cut::AllocatedReuse) && minute == 4)
                    {
                        let (_, peer) = peers.iter_mut().find(|(i, _)| *i == Riz6).unwrap();
                        pong(peer).await;
                        peer.send(message(Riz6, t)).await.unwrap();
                        ack(feedback.get_mut(&Riz6).unwrap(), t + 100).await;
                    }
                }
                go(usd::T + 601_100);
                let (_, peer) = peers.iter_mut().find(|(i, _)| *i == Usdrubf).unwrap();
                peer.send(message(Usdrubf, usd::T + 600_000)).await.unwrap();
                until("healthy USD cursor", || {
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
            }
            // Start measured wall/monotonic drain BEFORE any action can STOP
            // the sources. Starting it afterwards hides scheduling time in
            // a frozen fixture clock and creates artificial completion skew.
            let _running = crate::timing::run_fixture_clock();
            match cut {
                Cut::BeforeBind => root.stop(),
                Cut::BeforeAttempt => {
                    let (_, peer) = peers.iter_mut().find(|(i, _)| *i == Riz6).unwrap();
                    peer.close(None).await.unwrap();
                }
                Cut::AllocatedReuse => {
                    let (_, peer) = peers.iter_mut().find(|(i, _)| *i == Riz6).unwrap();
                    peer.send(message(Riz6, usd::T + 600_000)).await.unwrap();
                    until("missing REST tail observed", || {
                        std::fs::read_to_string(output.join("separated-control.jsonl"))
                            .unwrap()
                            .lines()
                            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
                            .any(|r| {
                                r["payload"]["data"]["instrument"] == "riz6"
                                    && r["payload"]["data"]["event"]["event"]
                                        == "primary_rest_observation"
                            })
                    })
                    .await;
                    // The V8 observer does not itself block/cause recovery.
                    // Advance past the unchanged canonical source deadline;
                    // a real duplicate frame wakes the native expiry path.
                    go(usd::T + 602_100);
                    peer.send(message(Riz6, usd::T + 600_000)).await.unwrap();
                }
            }
            let stopped = tokio::time::timeout(Duration::from_secs(6), async {
                while !root.is_stopped() {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            })
            .await
            .is_ok();
            if !stopped {
                root.stop();
            }
            let result = task.await.unwrap().unwrap();
            if !stopped {
                let text = std::fs::read_to_string(output.join("separated-control.jsonl")).unwrap();
                let trace = text
                    .lines()
                    .map(|l| serde_json::from_str::<Value>(l).unwrap()["payload"].clone())
                    .filter(|r| r["data"]["instrument"] == "riz6")
                    .collect::<Vec<_>>();
                panic!(
                    "native cut not reached: {}",
                    serde_json::to_string(&trace).unwrap()
                );
            }
            assert!(
                result.source_tasks_joined
                    && result.model_worker_joined
                    && result.artifact_writer_joined,
                "{result:?}"
            );
            let pin = result.completion.unwrap();
            let proof = reader::inspect(&output, &pin).unwrap_or_else(|e| {
                let v: Value = serde_json::from_slice(
                    &std::fs::read(output.join("completion.candidate.json")).unwrap(),
                )
                .unwrap();
                panic!("{e}; sources={}; stop={}", v["sources"], v["stop"]);
            });
            let usd = proof["lanes"]
                .as_array()
                .unwrap()
                .iter()
                .find(|l| l["instrument"] == "usdrubf")
                .unwrap();
            assert_eq!(
                usd["qualified_consumer_slots"],
                if matches!(cut, Cut::BeforeBind) { 0 } else { 1 }
            );
            if matches!(cut, Cut::BeforeBind) {
                assert_eq!(
                    shared.models.lock().unwrap().export().unwrap()["revision"],
                    0
                );
            }
            assert!(proof["lanes"]
                .as_array()
                .unwrap()
                .iter()
                .all(|l| l["md_eod_complete"] == false));
            let rows: Vec<Value> = std::fs::read_to_string(output.join("separated-control.jsonl"))
                .unwrap()
                .lines()
                .map(|l| serde_json::from_str::<Value>(l).unwrap()["payload"].clone())
                .collect();
            let ri = rows
                .iter()
                .filter(|r| r["kind"] == "transport" && r["data"]["instrument"] == "riz6")
                .map(|r| &r["data"]["event"])
                .collect::<Vec<_>>();
            assert!(!ri
                .iter()
                .any(|e| e["event"] == "primary_recovery_episode_ready"));
            if matches!(cut, Cut::AllocatedReuse) {
                assert!(ri
                    .iter()
                    .any(|e| e["event"] == "md_recovery_transport_reuse_allocated"));
                assert!(!ri
                    .iter()
                    .any(|e| e["event"] == "md_recovery_transport_reused"));
                assert_reuse_refusals(&output, &pin);
            }
            if matches!(cut, Cut::BeforeBind) {
                assert!(!ri.iter().any(|e| e["event"] == "primary_subscription_sent"));
            }
        });
    });
}

fn assert_reuse_refusals(output: &Path, pin: &super::super::super::supervisor::Pin) {
    let control = std::fs::read(output.join("separated-control.jsonl")).unwrap();
    let candidate = std::fs::read(output.join("completion.candidate.json")).unwrap();
    for alter in [false, true] {
        let mut rows = std::str::from_utf8(&control)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str::<Value>(l).unwrap()["payload"].clone())
            .collect::<Vec<_>>();
        let index = rows
            .iter()
            .position(|r| {
                r["kind"] == "transport"
                    && r["data"]["instrument"] == "riz6"
                    && r["data"]["event"]["event"] == "md_recovery_transport_reuse_allocated"
            })
            .unwrap();
        if alter {
            rows[index]["data"]["event"]["audit"]["generation"] = json!(99);
        } else {
            rows.remove(index);
        }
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
        assert!(reader::inspect(output, &forged).is_err());
        std::fs::write(output.join("separated-control.jsonl"), &control).unwrap();
        std::fs::write(output.join("completion.candidate.json"), &candidate).unwrap();
    }
    reader::inspect(output, pin).unwrap();
}
