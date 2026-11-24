//! Native capabilities + real Coordinator/writer path; synthetic DATA/clocks.
//! No FINAM, credentials, deployment or observed-session claim.
use super::*;
use crate::{
    primary::{additional_models::tests as usd, calendar::tests::Dir, ContinuityGate, WireFrame},
    runner::primary::Tick,
    socket::primary::{fixture_subscription_for, Failure, Kind, Subscription},
    timing::{advance_fixture_clock, now_ms, with_fixture_clock},
};
use broker_finam::ShadowInstrument::{Imoexf, Riz6, Usdrubf};
mod r1_fence;
mod reconnect;
mod supervisor;

fn go(t: i64) {
    advance_fixture_clock((t - now_ms()).try_into().unwrap());
}
struct Owner {
    i: ShadowInstrument,
    owner: Coordinator,
    sub: Subscription,
    stop: StopHandle,
    gate: ContinuityGate,
}
fn attach(group: &mut Separated, t: i64) -> Vec<Owner> {
    group
        .take_sources()
        .into_iter()
        .map(|s| {
            let mut owner = s.owner;
            owner.bind_calendar(s.calendar).unwrap();
            let gate = ContinuityGate::new(1);
            owner.fixture_additional_gate(gate.clone());
            let sub = fixture_subscription_for(s.instrument, 1, t);
            owner.bind_subscription(&sub).unwrap();
            Owner {
                i: s.instrument,
                owner,
                sub,
                stop: s.stop,
                gate,
            }
        })
        .collect()
}
pub(crate) fn with_ri_owner(work: impl FnOnce(Coordinator, Separated)) {
    with_fixture_clock(usd::T, || {
        let d = Dir::new();
        let mut group = usd::prepared()
            .into_separated(&d.0.join("reconnect-unit"), StopHandle::default())
            .unwrap();
        let mut owners = attach(&mut group, usd::T);
        let ri = owners.remove(owners.iter().position(|s| s.i == Riz6).unwrap());
        work(ri.owner, group);
    });
}
fn feed(owners: &mut [Owner], t: i64, slot: i64) {
    for minute in if slot == 0 { 0 } else { 1 }..=10 {
        let stamp = t + slot * 600_000 + minute * 60_000 + 100;
        go(stamp);
        for source in owners.iter_mut() {
            let price = match source.i {
                Imoexf => "100.5",
                Usdrubf => "100",
                Riz6 => "103000",
            };
            let wire = json!({"type":"DATA","subscription_type":"BARS","subscription_key":"split-fixture",
                "payload":{"symbol":source.i.venue_symbol(),"bars":[{
                "timestamp":chrono::DateTime::from_timestamp_millis(stamp-100).unwrap().to_rfc3339(),
                "open":{"value":price},"high":{"value":price},"low":{"value":price},"close":{"value":price},"volume":{"value":"2"}}]}}).to_string();
            let mut frame = WireFrame::normalize_for(
                source.i,
                &wire,
                1,
                "split-fixture",
                chrono::DateTime::from_timestamp_millis(stamp).unwrap(),
            )
            .unwrap();
            frame.owner = Some(source.sub.owner.clone());
            source.owner.on_frame(frame).unwrap();
        }
    }
    go(t + slot * 600_000 + 601_100);
}
fn check_split(mut group: Separated, t: i64) {
    let mut owners = attach(&mut group, t);
    let consumer = group.consumer();
    feed(&mut owners, t, 0);
    for source in &mut owners {
        assert!(matches!(
            source.owner.tick().unwrap(),
            Tick::Published { .. }
        ));
    }
    let before = consumer.snapshot().unwrap();
    assert_eq!(
        before["models"]["revision"], 0,
        "producer executes no numerical callback"
    );
    for f in before["frontiers"].as_array().unwrap() {
        assert_eq!(
            f["ingested"].as_u64().unwrap(),
            f["consumed"].as_u64().unwrap() + 1
        );
    }
    for source in &owners {
        assert!(matches!(
            consumer.step(source.i).unwrap(),
            Progress::Committed { .. }
        ));
        assert!(matches!(
            consumer.step(source.i).unwrap(),
            Progress::Waiting
        ));
    }
    let after = consumer.snapshot().unwrap();
    assert_eq!(after["models"]["revision"], owners.len());
    assert_eq!(
        after["models"]["results"].as_array().unwrap().len(),
        owners.len() * 2
    );
    assert_eq!(after["root_stopped"], false);
}
#[test]
fn native_usd_ri_source_advances_before_separate_four_arm_consumer() {
    with_fixture_clock(usd::T, || {
        let d = Dir::new();
        let group = usd::prepared()
            .into_separated(&d.0.join("split"), StopHandle::default())
            .unwrap();
        check_split(group, usd::T);
    });
}

#[test]
fn native_prefix_readback_checks_original_receipt_bytes_prices_and_clocks_not_only_hash_pointer() {
    with_fixture_clock(usd::T, || {
        let d = Dir::new();
        let mut group = usd::prepared()
            .into_separated(&d.0.join("cross-check"), StopHandle::default())
            .unwrap();
        let mut owners = attach(&mut group, usd::T);
        feed(&mut owners, usd::T, 0);
        for source in &mut owners {
            source.owner.tick().unwrap();
            let seed = group.shared.bindings[&source.i].seed_len;
            let candle = group
                .shared
                .inbox
                .lock()
                .unwrap()
                .read(source.i.symbol(), seed + 1)
                .unwrap()
                .unwrap();
            let expected = source
                .owner
                .processor()
                .committed_source_hash(usd::T)
                .unwrap();
            super::recovery::checked_prefix_projection(&candle, expected).unwrap();
            let mut mutants = vec![];
            let mut c = candle.clone();
            c.data.volume = "9999".into();
            mutants.push(c);
            let mut c = candle.clone();
            c.received_ms += 1;
            mutants.push(c);
            let mut c = candle.clone();
            c.durable_ms += 1;
            c.source_processed_ms += 1;
            mutants.push(c);
            let mut c = candle.clone();
            let finam_shadow_models::local::contract::Construction::DeclaredCanonicalProjectionV1 {
                ref mut provenance,
                ..
            } = c.construction
            else {
                panic!()
            };
            provenance["source_receipt_json"] = json!("{}");
            mutants.push(c);
            let mut c = candle.clone();
            let finam_shadow_models::local::contract::Construction::DeclaredCanonicalProjectionV1 {
                ref mut provenance,
                ..
            } = c.construction
            else {
                panic!()
            };
            provenance["canonical_receipt"]["minute_bitmap"] = json!(0);
            mutants.push(c);
            // Even if an outer store checksum were recomputed, native linkage
            // must reject each changed payload or original receipt clock.
            for c in mutants {
                assert_eq!(
                    super::recovery::checked_prefix_projection(&c, expected),
                    Err(Error::SharedStorage)
                );
            }
        }
        go(usd::T + 1_201_100);
        for source in &mut owners {
            source.owner.fixture_latch_data_recovery().unwrap();
            let plan = source
                .owner
                .issue_recovery_request(
                    usd::T + 1_200_000,
                    crate::primary::RecoveryRequestScope {
                        episode: 1,
                        ordinal: 1,
                        deadline_ms: now_ms() + 45_000,
                    },
                    None,
                )
                .unwrap();
            let snapshot = crate::primary::additional_models::managed::tests::http_source(
                source.i,
                plan.request(),
            );
            assert!(matches!(
                source
                    .owner
                    .complete_recovery_request(&plan, &snapshot)
                    .unwrap(),
                crate::runner::primary::RecoveryProgress::Ready(1)
            ));
            let seed = group.shared.bindings[&source.i].seed_len;
            let candle = group
                .shared
                .inbox
                .lock()
                .unwrap()
                .read(source.i.symbol(), seed + 2)
                .unwrap()
                .unwrap();
            super::recovery::checked_prefix_projection(
                &candle,
                source
                    .owner
                    .processor()
                    .committed_source_hash(usd::T + 600_000)
                    .unwrap(),
            )
            .unwrap();
        }
    });
}
#[test]
fn native_imoexf_uses_the_same_source_only_adapter_without_old_close_fill_observer() {
    let f = crate::primary::models_entry::tests::fixture();
    with_fixture_clock(f.open(), || {
        let d = Dir::new();
        let (plan, history, calendar) = crate::primary::models_entry::tests::inputs(&f);
        let prepared =
            crate::primary::models_entry::tests::prepare_fixture(&f, plan, &history, &calendar)
                .unwrap();
        let group = prepared
            .into_separated(&d.0.join("split"), StopHandle::default())
            .unwrap();
        check_split(group, f.open());
    });
}
#[test]
fn expired_ri_consumer_does_not_stop_either_source_or_healthy_usd_model() {
    with_fixture_clock(usd::T, || {
        let d = Dir::new();
        let root = StopHandle::default();
        let mut group = usd::prepared()
            .into_separated(&d.0.join("split"), root.clone())
            .unwrap();
        let mut owners = attach(&mut group, usd::T);
        let consumer = group.consumer();
        feed(&mut owners, usd::T, 0);
        for source in &mut owners {
            source.owner.tick().unwrap();
        }
        assert!(matches!(
            consumer.step(Usdrubf).unwrap(),
            Progress::Committed { .. }
        ));
        go(usd::T + 602_001);
        assert!(matches!(consumer.step(Riz6).unwrap(), Progress::Incomplete));
        feed(&mut owners, usd::T, 1);
        for source in &mut owners {
            assert!(matches!(
                source.owner.tick().unwrap(),
                Tick::Published { .. }
            ));
        }
        assert!(matches!(
            consumer.step(Usdrubf).unwrap(),
            Progress::Committed { .. }
        ));
        assert!(matches!(consumer.step(Riz6).unwrap(), Progress::Incomplete));
        let out = consumer.snapshot().unwrap();
        assert_eq!(out["models"]["revision"], 2);
        assert!(owners
            .iter()
            .all(|s| !s.stop.is_stopped() && s.owner.processor().counters().committed == 2));
        assert!(!root.is_stopped());
    });
}
#[test]
fn physical_ri_pause_is_local_and_does_not_invent_subscription_ack() {
    with_fixture_clock(usd::T, || {
        let d = Dir::new();
        let root = StopHandle::default();
        let mut group = usd::prepared()
            .into_separated(&d.0.join("split"), root.clone())
            .unwrap();
        let mut owners = attach(&mut group, usd::T);
        feed(&mut owners, usd::T, 0);
        let consumer = group.consumer();
        for source in &mut owners {
            source.owner.tick().unwrap();
            consumer.step(source.i).unwrap();
        }
        go(usd::T + 650_000);
        let ri = owners.iter_mut().find(|s| s.i == Riz6).unwrap();
        ri.gate.fault(Failure {
            generation: 1,
            kind: Kind::Close,
            liveness: None,
        });
        ri.owner.latch_recovery().unwrap();
        assert!(matches!(consumer.step(Riz6).unwrap(), Progress::Paused));
        assert!(matches!(consumer.step(Usdrubf).unwrap(), Progress::Waiting));
        assert!(!root.is_stopped());
        assert!(owners.iter().all(|s| !s.stop.is_stopped()));
    });
}
#[test]
fn held_model_mutex_cannot_block_native_md_publication() {
    with_fixture_clock(usd::T, || {
        let _scope = crate::timing::share_fixture_clock();
        let clock = crate::timing::shared_fixture_sample().unwrap();
        let d = Dir::new();
        let mut group = usd::prepared()
            .into_separated(&d.0.join("split"), StopHandle::default())
            .unwrap();
        let mut owners = attach(&mut group, usd::T);
        let mut source = owners.remove(0);
        let locked_models = group.shared.models.lock().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            crate::timing::with_shared_fixture_sample(clock, || {
                feed(std::slice::from_mut(&mut source), usd::T, 0);
                let result = source.owner.tick();
                tx.send(result).unwrap();
            })
        });
        let result = rx.recv_timeout(std::time::Duration::from_secs(5));
        // Release even on failure, so a regressed worker can join and cannot
        // remain detached after this test.
        drop(locked_models);
        worker.join().unwrap();
        assert!(matches!(result.unwrap().unwrap(), Tick::Published { .. }));
    });
}
#[test]
fn poisoned_shared_ingress_writer_stops_the_group_not_just_one_model() {
    with_fixture_clock(usd::T, || {
        let d = Dir::new();
        let root = StopHandle::default();
        let mut group = usd::prepared()
            .into_separated(&d.0.join("split"), root.clone())
            .unwrap();
        let mut owners = attach(&mut group, usd::T);
        feed(&mut owners, usd::T, 0);
        let shared = group.shared.clone();
        assert!(std::thread::spawn(move || {
            let _guard = shared.inbox.lock().unwrap();
            panic!("synthetic shared writer panic");
        })
        .join()
        .is_err());
        assert!(owners[0].owner.tick().is_err());
        assert!(root.is_stopped());
        assert!(owners.iter().all(|s| s.stop.is_stopped()));
    });
}
#[test]
fn real_async_writer_and_duplex_socket_use_the_source_only_barrier_and_join() {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::{
        tungstenite::{protocol::Role, Message},
        WebSocketStream,
    };
    with_fixture_clock(usd::T, || {
        let _scope = crate::timing::share_fixture_clock();
        let clock = crate::timing::shared_fixture_sample().unwrap();
        let d = Dir::new();
        let root = StopHandle::default();
        let mut group = usd::prepared()
            .into_separated(&d.0.join("async-split"), root.clone())
            .unwrap();
        let source = group
            .take_sources()
            .into_iter()
            .find(|s| s.instrument == Riz6)
            .unwrap();
        let consumer = group.consumer();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let mut owner = source.owner;
            let reference = chrono::DateTime::from_timestamp_millis(source.calendar.reference_start_ms()).unwrap();
            owner.bind_calendar(source.calendar).unwrap();
            let (a, b) = tokio::io::duplex(512 * 1024);
            let client = WebSocketStream::from_raw_socket(a, Role::Client, None).await;
            let mut peer = WebSocketStream::from_raw_socket(b, Role::Server, None).await;
            let socket = Arc::new(Mutex::new(Some(client)));
            let (tx, mut rx) = tokio::sync::mpsc::channel(1);
            let factory = move |open: crate::runner::primary::live::continuous::Open| {
                let client = socket.lock().unwrap().take().expect("no retry in this barrier fixture");
                tx.try_send(open.feedback.clone()).unwrap();
                crate::socket::primary::fixture_pump_for_until(Riz6, client, open.generation, open.stop,
                    open.slot, open.tx, open.feedback, open.started,
                    chrono::DateTime::from_timestamp_millis(open.run_deadline_ms).unwrap())
            };
            let fetch = |_: crate::runner::primary::live::Job, _: StopHandle| async {
                panic!("dense first M10 must not require REST")
            };
            let drive = crate::runner::primary::live::continuous::drive(owner, reference, factory, fetch);
            tokio::pin!(drive);
            let orchestrate = async {
                peer.send(Message::Text(r#"{"type":"EVENT","eventInfo":{"event":"HANDSHAKE_SUCCESS"}}"#.into())).await.unwrap();
                let Some(Ok(Message::Text(text))) = peer.next().await else { panic!("SUBSCRIBE send"); };
                assert_eq!(serde_json::from_str::<Value>(&text).unwrap()["action"], "SUBSCRIBE");
                let mut feedback = rx.recv().await.unwrap();
                for minute in 0..=10 {
                    let t = usd::T + minute * 60_000 + 100;
                    go(t);
                    let row = json!({"timestamp":chrono::DateTime::from_timestamp_millis(t-100).unwrap().to_rfc3339(),
                        "open":{"value":"103000"},"high":{"value":"103000"},"low":{"value":"103000"},
                        "close":{"value":"103000"},"volume":{"value":"2"}});
                    peer.send(Message::Text(json!({"type":"DATA","subscription_type":"BARS",
                        "subscription_key":"fixture-bars-key","payload":{"symbol":"RIZ6@RTSX","bars":[row]}}).to_string())).await.unwrap();
                    tokio::time::timeout(std::time::Duration::from_secs(3), async {
                        while !feedback.borrow_and_update().as_ref().is_some_and(|s| s.received_at_ms >= t) {
                            feedback.changed().await.unwrap();
                        }
                    }).await.unwrap();
                }
                go(usd::T + 601_100);
                tokio::time::timeout(std::time::Duration::from_secs(4), async {
                    loop {
                        if group.shared.control.lock().unwrap().life.lane(Riz6).unwrap().cursors().0 == 1 { break; }
                        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                    }
                }).await.unwrap();
                assert_eq!(consumer.snapshot().unwrap()["models"]["revision"], 0);
                let applied = tokio::task::spawn_blocking(move || crate::timing::with_shared_fixture_sample(clock,
                    || consumer.step(Riz6))).await.unwrap().unwrap();
                assert!(matches!(applied, Progress::Committed {..}));
                source.stop.stop();
            };
            let (report, ()) = tokio::join!(drive, orchestrate);
            let report = report.unwrap();
            assert_eq!(report.canonical_commits, 1);
            assert!(report.all_workers_drained && report.session_finalized);
            assert!(!root.is_stopped());
        });
    });
}
#[test]
fn token_validation_and_clock_failures_are_shared_but_network_loss_is_local() {
    use crate::{auth::PrimaryAuthClass, runner::primary::reconnect};
    assert!(!shared_auth_or_clock(&live::Cause::Socket(Box::new(
        Failure {
            generation: 2,
            kind: Kind::Close,
            liveness: None
        }
    ))));
    assert!(!shared_auth_or_clock(&live::Cause::Recovery(
        reconnect::Error::Auth(PrimaryAuthClass::Unavailable)
    )));
    for c in [
        PrimaryAuthClass::Authentication,
        PrimaryAuthClass::Validation,
        PrimaryAuthClass::Clock,
        PrimaryAuthClass::Unknown,
    ] {
        assert!(shared_auth_or_clock(&live::Cause::Recovery(
            reconnect::Error::Auth(c)
        )));
    }
}
#[test]
fn oversized_control_record_keeps_existing_bound_and_stops_shared_writer() {
    with_fixture_clock(usd::T, || {
        let d = Dir::new();
        let root = StopHandle::default();
        let group = usd::prepared()
            .into_separated(&d.0.join("split"), root.clone())
            .unwrap();
        assert_eq!(
            group.shared.event(
                "synthetic_oversize",
                json!({"data":"x".repeat(2 * 1024 * 1024)})
            ),
            Err(Error::SharedStorage)
        );
        assert!(root.is_stopped());
    });
}
