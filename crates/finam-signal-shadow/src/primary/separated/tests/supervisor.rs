//! Real async source drivers plus the real numerical worker and sealed reader.
//! Payload/clocks are synthetic. No FINAM, VPS, credentials or observed EOD.
use super::*;
use futures_util::{FutureExt, SinkExt, StreamExt};
use std::time::Duration;
use tokio::sync::{mpsc, watch};
use tokio_tungstenite::{
    tungstenite::{protocol::Role, Message},
    WebSocketStream,
};
mod adapter;
mod evidence;
mod joint;
mod r1;
type Clients = Arc<Mutex<BTreeMap<ShadowInstrument, std::collections::VecDeque<Socket>>>>;
type Peer = WebSocketStream<tokio::io::DuplexStream>;
type Feedback = watch::Receiver<Option<crate::primary::LiveDataStamp>>;
type Socket = WebSocketStream<tokio::io::DuplexStream>;

async fn until(what: &str, mut f: impl FnMut() -> bool) {
    tokio::time::timeout(Duration::from_secs(6), async {
        while !f() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("supervisor fixture timeout: {what}"));
}
async fn ack(rx: &mut Feedback, t: i64) {
    tokio::time::timeout(Duration::from_secs(3), async {
        while !rx
            .borrow_and_update()
            .as_ref()
            .is_some_and(|r| r.received_at_ms >= t)
        {
            rx.changed().await.unwrap();
        }
    })
    .await
    .unwrap();
}
async fn pong(peer: &mut Peer) {
    while let Some(Some(Ok(message))) = peer.next().now_or_never() {
        if let Message::Ping(payload) = message {
            peer.send(Message::Pong(payload)).await.unwrap();
        }
    }
}
fn message(i: ShadowInstrument, t: i64) -> Message {
    let p = if i == Riz6 {
        "103000"
    } else if i == Imoexf {
        "100.5"
    } else {
        "100"
    };
    Message::Text(json!({"type":"DATA","subscription_type":"BARS","subscription_key":"supervisor-fixture",
        "payload":{"symbol":i.venue_symbol(),"bars":[{"timestamp":chrono::DateTime::from_timestamp_millis(t).unwrap().to_rfc3339(),
            "open":{"value":p},"high":{"value":p},"low":{"value":p},"close":{"value":p},"volume":{"value":"2"}}]}}).to_string())
}
async fn sockets(
    instruments: impl Iterator<Item = ShadowInstrument>,
) -> (Clients, Vec<(ShadowInstrument, Peer)>) {
    let mut clients = BTreeMap::new();
    let mut peers = Vec::new();
    for i in instruments {
        let (a, b) = tokio::io::duplex(512 * 1024);
        clients.insert(
            i,
            [WebSocketStream::from_raw_socket(a, Role::Client, None).await].into(),
        );
        peers.push((
            i,
            WebSocketStream::from_raw_socket(b, Role::Server, None).await,
        ));
    }
    (Arc::new(Mutex::new(clients)), peers)
}
async fn source(
    source: SourceOwner,
    clients: Clients,
    ready: mpsc::Sender<(ShadowInstrument, Feedback)>,
) -> std::result::Result<live::RunReport, live::Cause> {
    source_with_tail(source, clients, ready, false).await
}
async fn source_with_tail(
    source: SourceOwner,
    clients: Clients,
    ready: mpsc::Sender<(ShadowInstrument, Feedback)>,
    missing_tail: bool,
) -> std::result::Result<live::RunReport, live::Cause> {
    let SourceOwner {
        instrument: i,
        mut owner,
        calendar,
        ..
    } = source;
    let reference = chrono::DateTime::from_timestamp_millis(calendar.reference_start_ms()).unwrap();
    owner.bind_calendar(calendar).unwrap();
    let socket = clients.lock().unwrap().remove(&i).unwrap();
    let socket = Arc::new(Mutex::new(socket));
    crate::runner::primary::live::continuous::drive(
        owner,
        reference,
        move |open: crate::runner::primary::live::continuous::Open| {
            let socket = socket
                .lock()
                .unwrap()
                .pop_front()
                .expect("admitted bounded supervisor fixture sockets");
            ready.try_send((i, open.feedback.clone())).unwrap();
            crate::socket::primary::fixture_pump_for_until(
                i,
                socket,
                open.generation,
                open.stop,
                open.slot,
                open.tx,
                open.feedback,
                open.started,
                chrono::DateTime::from_timestamp_millis(open.run_deadline_ms).unwrap(),
            )
        },
        move |job: crate::runner::primary::live::Job, _: StopHandle| async move {
            let mut snapshot = crate::primary::additional_models::managed::tests::http_source(
                i,
                &job.plan().unwrap(),
            );
            if missing_tail && matches!(job, crate::runner::primary::live::Job::Proof(_)) {
                let mut evidence = snapshot.evidence().clone();
                let part = evidence.parts.last_mut().unwrap();
                let mut body: Value = serde_json::from_str(&part.raw_body).unwrap();
                body["bars"].as_array_mut().unwrap().pop();
                part.raw_body = body.to_string();
                part.declared_body_bytes = Some(part.raw_body.len() as u64);
                part.response_sha256 = crate::seed::digest(part.raw_body.as_bytes());
                snapshot = broker_finam::sparse_m10::AdmittedClosedM1Snapshot::admit_for(
                    i,
                    evidence,
                    &job.plan().unwrap(),
                    chrono::DateTime::from_timestamp_millis(now_ms()).unwrap(),
                )
                .unwrap();
            }
            crate::runner::primary::http::HttpOutcome {
                result: Ok(snapshot),
                receipt: crate::runner::primary::http::HttpReceipt {
                    started_at_ms: now_ms(),
                    finished_at_ms: now_ms(),
                    deadline_ms: job.deadline_ms(),
                    get_attempts: 1,
                    auth_generation: Some(1),
                    body: None,
                    executor_completed: true,
                },
            }
        },
    )
    .await
}
#[test]
fn joined_worker_drives_both_sources_seals_exact_ack_last_and_reader_is_readonly() {
    supervised_case(false, false, false);
}
#[test]
fn blocked_model_worker_cannot_seal_or_be_declared_joined_after_bounded_stop() {
    supervised_case(true, false, false);
}
#[test]
fn same_joined_worker_and_reader_support_native_imoexf_without_legacy_observer() {
    supervised_case(false, true, false);
}
#[test]
fn full_native_usd_ri_grid_worker_eod_and_matching_reader_remain_per_model() {
    supervised_case(false, false, true);
}
fn supervised_case(block_model: bool, imo: bool, full: bool) {
    let f = crate::primary::models_entry::tests::fixture();
    let t = if imo { f.open() } else { usd::T };
    with_fixture_clock(t, || {
        let _clock = crate::timing::share_fixture_clock();
        let d = Dir::new();
        let external = std::env::var_os("FINAM_ENTRY_CHILD_OUTPUT");
        let output = external
            .as_ref()
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| d.0.join("supervised"));
        let root = StopHandle::default();
        let mut group = if imo {
            let (p, h, c) = crate::primary::models_entry::tests::inputs(&f);
            crate::primary::models_entry::tests::prepare_fixture(&f, p, &h, &c)
                .unwrap()
                .into_separated(&output, root.clone())
                .unwrap()
        } else {
            (if full {
                usd::prepared_eod()
            } else {
                usd::prepared()
            })
            .into_separated(&output, root.clone())
            .unwrap()
        };
        if external.is_some() {
            evidence::fixture_inputs(&mut group);
        }
        let instruments = group.shared.bindings.keys().copied().collect::<Vec<_>>();
        let entry_context = super::super::entry::context(&group).unwrap();
        let count = instruments.len();
        let consumer = group.consumer();
        let shared = group.shared.clone();
        let (release, wait) = std::sync::mpsc::channel();
        let (ready, held) = std::sync::mpsc::channel();
        let holder = if block_model {
            let shared = shared.clone();
            let t = std::thread::spawn(move || {
                let _models = shared.models.lock().unwrap();
                ready.send(()).unwrap();
                wait.recv().unwrap();
            });
            held.recv().unwrap();
            Some(t)
        } else {
            None
        };
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let (clients, mut peers) = sockets(instruments.iter().copied()).await;
            let (send, mut receive) = mpsc::channel(count);
            let run = group.run_with(move |s| source(s, clients.clone(), send.clone()));
            let feed = async {
                for (_, peer) in &mut peers {
                    peer.send(Message::Text(
                        r#"{"type":"EVENT","eventInfo":{"event":"HANDSHAKE_SUCCESS"}}"#.into(),
                    ))
                    .await
                    .unwrap();
                    assert!(matches!(peer.next().await, Some(Ok(Message::Text(_)))));
                }
                let mut feedback = BTreeMap::new();
                for _ in 0..count {
                    let (i, f) = receive.recv().await.unwrap();
                    feedback.insert(i, f);
                }
                assert!(
                    matches!(consumer.step(instruments[0]), Err(Error::Admission)),
                    "single owned numerical worker"
                );
                let slots = if full { 101 } else { 1 };
                for minute in 0..=if full { 1009 } else { 10 } {
                    let stamp = t + minute * 60_000;
                    go(stamp + 100);
                    for (i, p) in &mut peers {
                        pong(p).await;
                        p.send(message(*i, stamp)).await.unwrap();
                        ack(feedback.get_mut(i).unwrap(), stamp + 100).await;
                    }
                    if minute > 0 && minute % 10 == 0 {
                        go(t + minute * 60_000 + 1100);
                        if full {
                            for (i,p) in &mut peers {
                                pong(p).await;p.send(message(*i,t+minute*60_000)).await.unwrap();
                            }
                            until(&format!("model cursor at minute {minute}"), || {
                                let c = shared.control.lock().unwrap();
                                instruments.iter().all(|i| {
                                    let l=c.life.lane(*i).unwrap();
                                    assert!(!matches!(l.model(),ModelState::Incomplete|ModelState::Stopped),
                                        "early model terminal {i:?} {:?} source {:?} cursors {:?} at minute {minute}",l.model(),l.source(),l.cursors());
                                    l.cursors().1 == minute as u64/10
                                })
                            })
                            .await;
                        }
                    }
                }
                go(t + slots * 600_000 + 1100);
                if full {
                    // Fake UTC alone does not wake a real Tokio timer that
                    // was scheduled ~61s earlier. An exact duplicate last M1
                    // wakes the actor to issue SESSION_END; it is NOT new
                    // DATA readiness, a fabricated next M1 or a model input.
                    for (i, p) in &mut peers {
                        pong(p).await;
                        p.send(message(*i, t + 1009 * 60_000)).await.unwrap();
                    }
                }
                if block_model {
                    until("source while numerical worker is blocked", || {
                        let c = shared.control.lock().unwrap();
                        c.life.lane(Riz6).unwrap().cursors().0 == 1
                            && c.life.lane(Usdrubf).unwrap().cursors().0 == 1
                            && shared.before_model_lock.load(std::sync::atomic::Ordering::SeqCst)
                    })
                    .await;
                } else {
                    until("final consumer cursor", || {
                        let c = shared.control.lock().unwrap();
                        instruments
                            .iter()
                            .all(|i| c.life.lane(*i).unwrap().cursors().1 == slots as u64)
                    })
                    .await;
                }
                let running = crate::timing::run_fixture_clock();
                if full {
                    go(t + 101 * 600_000 + 9900);
                    // Wake the real actor after the declared EOD clock jump.
                    // Production uses its real EOD timer; the repeated old
                    // frame supplies no new source/model authority.
                    for (i,p) in &mut peers {p.send(message(*i,t+1009*60_000)).await.unwrap();}
                } else {
                    root.stop();
                }
                running
            };
            let (finished, _running) = tokio::join!(run, feed);
            let mut finished = finished.unwrap();
            if block_model {
                assert!(
                    finished.source_tasks_joined,
                    "source remains independent of model mutex"
                );
                assert!(
                    !finished.model_worker_joined
                        && finished.completion.is_none()
                        && !finished.artifact_writer_joined
                );
                assert!(
                    !output.join("completion.candidate.json").exists(),
                    "never inspect/seal mutable stores"
                );
                release.send(()).unwrap();
                holder.unwrap().join().unwrap();
                assert!(finished.join_remaining_model(2000).await);
                assert!(
                    finished.completion.is_none(),
                    "late join cannot upgrade failed attempt"
                );
                assert_eq!(consumer.snapshot().unwrap()["models"]["revision"], 0);
                return;
            }
            assert!(
                finished.source_tasks_joined
                    && finished.model_worker_joined
                    && finished.artifact_writer_joined,
                "{finished:?}"
            );
            let pin = finished.completion.as_ref().unwrap().clone();
            if !full || external.is_some() {
                let result = super::super::entry::finish(&output, entry_context.clone(), finished).unwrap();
                assert_eq!(result["exit_code"], 2);
                assert_eq!(result["status"], "SEPARATED_JOINED_SNAPSHOT");
                assert_eq!(result["run_id"], entry_context["run_id"]);
                let bytes = std::fs::read(output.join("parent-result.candidate.json")).unwrap();
                assert_eq!(result["parent_record_sha256"], crate::seed::digest(&bytes));
                let record: Value = serde_json::from_slice(&bytes).unwrap();
                assert_eq!(record["publication"], "UNPUBLISHED_PARENT_RECORD");
                assert_eq!(record["parent_witness"], serde_json::to_value(&pin).unwrap());
                assert_eq!(record["context"]["identity"]["bindings"].as_array().unwrap().len(), count);
                assert_eq!(record["matching_readback_performed"], false);
                assert!(!output.join("completion.json").exists());
                if external.is_some() {
                    use std::io::Write;
                    println!("{result}");std::io::stdout().flush().unwrap();
                    return; // Exited-process verifier owns semantic readback.
                }
            }
            let before = reader::file_pins(&output).unwrap();
            let inspected = reader::inspect(&output, &pin).unwrap();
            assert_eq!(inspected["lanes"].as_array().unwrap().len(), count);
            for lane in inspected["lanes"].as_array().unwrap() {
                assert_eq!(lane["consumer_slots"], if full { 101 } else { 1 });
                assert_eq!(lane["source_slots"], if full { 101 } else { 1 });
                let proof:Value=serde_json::from_slice(&std::fs::read(output.join("completion.candidate.json")).unwrap()).unwrap();
                assert_eq!(lane["md_eod_complete"], full,"lane={lane}; proof={}",
                    json!({"root_stopped":proof["root_stopped"],"stop":proof["stop"],"sources":proof["sources"]}));
                if full {
                    assert!(lane["models"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .all(|a| a["semantic_eod_complete"] == true));
                }
            }
            assert_eq!(reader::file_pins(&output).unwrap(), before);
            assert_eq!(inspected["full_session_qualified"], false);
            if !full && external.is_none() {
                assert_rehashed_refusals(&output, &pin);
            }
        });
    });
}
fn assert_rehashed_refusals(output: &Path, pin: &super::super::supervisor::Pin) {
    let original = std::fs::read(output.join("completion.candidate.json")).unwrap();
    let done: Value = serde_json::from_slice(&original).unwrap();
    for mut value in [
        {
            let mut v = done.clone();
            v["model_worker_joined"] = json!(false);
            v
        },
        {
            let mut v = done.clone();
            v["sources"][0]["canonical"] =
                json!(done["sources"][0]["canonical"].as_u64().unwrap() + 1);
            v
        },
        {
            let mut v = done.clone();
            v["stop"]["elapsed_ms"] = json!(15001);
            v
        },
        {
            let mut v = done.clone();
            v["bindings"][0]["seed_len"] = json!(0);
            v
        },
        {
            let mut v = done.clone();
            v["full_session_qualified"] = json!(true);
            v
        },
    ] {
        // Deliberately recompute outer pins; semantics must still refuse.
        value["files"] = reader::file_pins(output).unwrap();
        std::fs::remove_file(output.join("completion.candidate.json")).unwrap();
        let forged = reader::write_completion(output, &value).unwrap();
        assert!(reader::inspect(output, &forged).is_err());
    }
    std::fs::write(output.join("completion.candidate.json"), original).unwrap();
    reader::inspect(output, pin).unwrap();
    assert_source_refusals(output, pin);
}
fn assert_source_refusals(output: &Path, pin: &super::super::supervisor::Pin) {
    let original = std::fs::read(output.join("separated-control.jsonl")).unwrap();
    let completion = std::fs::read(output.join("completion.candidate.json")).unwrap();
    let rows = std::str::from_utf8(&original)
        .unwrap()
        .lines()
        .map(|s| serde_json::from_str::<Value>(s).unwrap()["payload"].clone())
        .collect::<Vec<_>>();
    for case in 0..8 {
        let mut rows = rows.clone();
        let instrument =
            rows.iter().find(|r| r["kind"] == "transport").unwrap()["data"]["instrument"].clone();
        let find = |r: &Value, name: &str| {
            r["kind"] == "transport"
                && r["data"]["instrument"] == instrument
                && r["data"]["event"]["event"] == name
        };
        match case {
            0 => {
                let r = rows
                    .iter_mut()
                    .find(|r| find(r, "primary_calendar_bound"))
                    .unwrap();
                r["data"]["event"]["event"] = json!("omitted_calendar");
            }
            1 => {
                let r = rows
                    .iter_mut()
                    .find(|r| find(r, "primary_calendar_bound"))
                    .unwrap();
                r["data"]["event"]["evidence"]["raw_calendar_raw_json"] = json!("{}");
            }
            2 => {
                let r = rows
                    .iter_mut()
                    .find(|r| find(r, "primary_subscription_sent"))
                    .unwrap();
                r["data"]["event"]["auth_generation"] = json!(0);
            }
            3 => {
                let r = rows
                    .iter_mut()
                    .find(|r| find(r, "primary_subscription_sent"))
                    .unwrap();
                r["data"]["event"]["generation"] = json!(2);
            }
            4 => {
                // Both producer copies agree and all outer pins are resealed,
                // but no additional actual HTTP completion receipt exists.
                let r = rows
                    .iter_mut()
                    .find(|r| find(r, "primary_async_shutdown"))
                    .unwrap();
                let total = &mut r["data"]["event"]["http"]["bootstrap"];
                for k in ["scheduled", "completed"] {
                    total[k] = json!(total[k].as_u64().unwrap() + 1);
                }
                let http = r["data"]["event"]["http"].clone();
                let report = rows
                    .iter_mut()
                    .find(|r| r["kind"] == "source_result" && r["data"]["instrument"] == instrument)
                    .unwrap();
                report["data"]["report"]["Ok"]["http"] = http;
            }
            5 => {
                let r = rows
                    .iter_mut()
                    .find(|r| find(r, "primary_eod_prepared"))
                    .unwrap();
                r["data"]["event"]["canonical_labels"] = json!(99);
            }
            6 => {
                let r = rows
                    .iter_mut()
                    .find(|r| r["kind"] == "consumer_cursor_checked")
                    .unwrap();
                r["data"]["at_ms"] = json!(0);
            }
            _ => {
                let r = rows.iter_mut().find(|r| r["kind"] == "transport").unwrap();
                r["data"]["instrument"] = json!("unknown");
            }
        }
        let mut text = Vec::new();
        let mut head = "0".repeat(64);
        for row in &mut rows {
            row["previous_sha256"] = json!(head);
            head = crate::seed::digest(&serde_json::to_vec(row).unwrap());
            serde_json::to_writer(&mut text, &json!({"payload":row,"sha256":head})).unwrap();
            text.push(b'\n');
        }
        std::fs::write(output.join("separated-control.jsonl"), text).unwrap();
        let mut done: Value = serde_json::from_slice(&completion).unwrap();
        done["files"] = reader::file_pins(output).unwrap();
        std::fs::remove_file(output.join("completion.candidate.json")).unwrap();
        let forged = reader::write_completion(output, &done).unwrap();
        assert!(
            reader::inspect(output, &forged).is_err(),
            "source/calendar refusal case {case}"
        );
    }
    std::fs::write(output.join("separated-control.jsonl"), original).unwrap();
    std::fs::write(output.join("completion.candidate.json"), completion).unwrap();
    reader::inspect(output, pin).unwrap();
}
#[test]
fn stop_witness_uses_one_anchor_and_rejects_skew_or_overrun() {
    use super::super::supervisor::{StopReason, StopWitness};
    let mut w = StopWitness {
        reason: StopReason::RunDeadline,
        requested_at_ms: 1000,
        joined_at_ms: 1100,
        elapsed_ms: 100,
        budget_ms: 1000,
    };
    w.validate().unwrap();
    w.elapsed_ms = 0;
    w.joined_at_ms = 1101;
    assert!(w.validate().is_err());
    w.elapsed_ms = 1001;
    w.joined_at_ms = 2001;
    assert!(w.validate().is_err());
    assert!(!super::super::supervisor::force_source_stop(
        StopReason::RunDeadline,
        2000,
        2000
    ));
    assert!(super::super::supervisor::force_source_stop(
        StopReason::RunDeadline,
        1999,
        2000
    ));
    assert!(super::super::supervisor::force_source_stop(
        StopReason::OperatorOrSharedFault,
        2001,
        2000
    ));
}
