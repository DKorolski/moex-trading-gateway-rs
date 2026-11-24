//! Synthetic network replay through the real writer and socket pump.
use super::*;
use crate::runner::primary::{
    http::{HttpOutcome, HttpReceipt},
    live::{
        continuous::{drive, Open},
        Job,
    },
};
use futures_util::{SinkExt, StreamExt};
use std::{collections::VecDeque, time::Duration};
use tokio::sync::watch;
use tokio_tungstenite::{
    tungstenite::{protocol::Role, Message},
    WebSocketStream,
};

async fn until(mut ready: impl FnMut() -> bool) {
    tokio::time::timeout(Duration::from_secs(6), async {
        while !ready() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
}
async fn accepted(feedback: &mut watch::Receiver<Option<crate::primary::LiveDataStamp>>, t: i64) {
    tokio::time::timeout(Duration::from_secs(4), async {
        while !feedback
            .borrow_and_update()
            .as_ref()
            .is_some_and(|s| s.received_at_ms >= t)
        {
            feedback
                .changed()
                .await
                .expect("physical driver stays alive");
        }
    })
    .await
    .unwrap();
}
fn message(t: i64) -> Message {
    Message::Text(
        json!({"type":"DATA","subscription_type":"BARS","subscription_key":"new-owner-key",
        "payload":{"symbol":"RIZ6@RTSX","bars":[{
        "timestamp":chrono::DateTime::from_timestamp_millis(t).unwrap().to_rfc3339(),
        "open":{"value":"103000"},"high":{"value":"103000"},"low":{"value":"103000"},
        "close":{"value":"103000"},"volume":{"value":"2"}}]}})
        .to_string(),
    )
}

#[test]
fn quiet_reconnect_past_45s_revalidates_existing_prefix_without_another_m10_or_callback() {
    quiet_reconnect(false, 1);
}
#[test]
fn quiet_reconnect_preserves_unacked_exact_model_result_without_a_repeat_callback() {
    quiet_reconnect(true, 1);
}
#[test]
fn four_successful_physical_reconnects_preserve_prefix_and_model_state() {
    quiet_reconnect(false, 4);
}
fn quiet_reconnect(unacked: bool, reconnects: usize) {
    with_fixture_clock(usd::T, || {
        let _scope = crate::timing::share_fixture_clock();
        let clock = crate::timing::shared_fixture_sample().unwrap();
        let d = Dir::new();
        let root = StopHandle::default();
        let mut group = usd::prepared()
            .into_separated(&d.0.join("network"), root.clone())
            .unwrap();
        let source = group
            .take_sources()
            .into_iter()
            .find(|s| s.instrument == Riz6)
            .unwrap();
        let consumer = group.consumer();
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let mut owner = source.owner;
                let reference =
                    chrono::DateTime::from_timestamp_millis(source.calendar.reference_start_ms())
                        .unwrap();
                owner.bind_calendar(source.calendar).unwrap();
                let clients = Arc::new(Mutex::new(VecDeque::new()));
                let mut peers = Vec::new();
                for _ in 0..=reconnects {
                    let (a, b) = tokio::io::duplex(512 * 1024);
                    let client = WebSocketStream::from_raw_socket(a, Role::Client, None).await;
                    clients.lock().unwrap().push_back(client);
                    peers.push(WebSocketStream::from_raw_socket(b, Role::Server, None).await);
                }
                let (send, mut receive) = tokio::sync::mpsc::channel(2);
                let factory = move |open: Open| {
                    let socket = clients
                        .lock()
                        .unwrap()
                        .pop_front()
                        .expect("bounded reconnect fixture");
                    send.try_send(open.feedback.clone()).unwrap();
                    crate::socket::primary::fixture_pump_for_until(
                        Riz6,
                        socket,
                        open.generation,
                        open.stop,
                        open.slot,
                        open.tx,
                        open.feedback,
                        open.started,
                        chrono::DateTime::from_timestamp_millis(open.run_deadline_ms).unwrap(),
                    )
                };
                let fetch = |job: Job, _: StopHandle| async move {
                    let snapshot = crate::primary::additional_models::managed::tests::http_source(
                        Riz6,
                        &job.plan().unwrap(),
                    );
                    HttpOutcome {
                        result: Ok(snapshot),
                        receipt: HttpReceipt {
                            started_at_ms: now_ms(),
                            finished_at_ms: now_ms(),
                            deadline_ms: job.deadline_ms(),
                            get_attempts: 1,
                            auth_generation: Some(1),
                            body: None,
                            executor_completed: true,
                        },
                    }
                };
                let run = drive(owner, reference, factory, fetch);
                let orchestrate = async {
                    let mut peer = peers.remove(0);
                    peer.send(Message::Text(
                        r#"{"type":"EVENT","eventInfo":{"event":"HANDSHAKE_SUCCESS"}}"#.into(),
                    ))
                    .await
                    .unwrap();
                    assert!(matches!(peer.next().await, Some(Ok(Message::Text(_)))));
                    let mut feedback = receive.recv().await.unwrap();
                    for minute in 0..=10 {
                        let t = usd::T + minute * 60_000;
                        go(t + 100);
                        peer.send(message(t)).await.unwrap();
                        accepted(&mut feedback, t + 100).await;
                    }
                    go(usd::T + 601_100);
                    until(|| {
                        group
                            .shared
                            .control
                            .lock()
                            .unwrap()
                            .life
                            .lane(Riz6)
                            .unwrap()
                            .cursors()
                            .0
                            == 1
                    })
                    .await;
                    if unacked {
                        let mut models = group.shared.models.lock().unwrap();
                        let claim = group
                            .shared
                            .inbox
                            .lock()
                            .unwrap()
                            .prepare_delivery(&models, Riz6.symbol())
                            .unwrap()
                            .unwrap();
                        let _applied = claim.apply(&mut models).unwrap();
                        // Deliberately lose only the ACK. No second numerical
                        // effect is allowed when the consumer later resumes.
                    } else {
                        let c = consumer.clone();
                        let progress = tokio::task::spawn_blocking(move || {
                            crate::timing::with_shared_fixture_sample(clock, || c.step(Riz6))
                        })
                        .await
                        .unwrap()
                        .unwrap();
                        assert!(matches!(progress, Progress::Committed { .. }));
                    }
                    let before = consumer.snapshot().unwrap();
                    for cycle in 0..reconnects {
                    let fault_at=usd::T+650_000+cycle as i64*65_000;
                    go(fault_at);
                    peer.send(Message::Close(None)).await.unwrap();
                    drop(peer);
                    peer = peers.remove(0);
                    tokio::time::timeout(
                        Duration::from_secs(15),
                        peer.send(Message::Text(
                            r#"{"type":"EVENT","eventInfo":{"event":"HANDSHAKE_SUCCESS"}}"#.into(),
                        )),
                    )
                    .await
                    .unwrap()
                    .unwrap();
                    tokio::time::timeout(Duration::from_secs(15), peer.next())
                        .await
                        .unwrap()
                        .unwrap()
                        .unwrap();
                    let mut feedback = receive.recv().await.unwrap();
                    until(|| {
                        group
                            .shared
                            .control
                            .lock()
                            .unwrap()
                            .life
                            .lane(Riz6)
                            .unwrap()
                            .source()
                            == lifecycle::SourceState::SubscribedDataUnproven
                    })
                    .await;
                    let recovered_at=fault_at+60_100;
                    go(recovered_at); // 60.1s quiet, beyond the OLD 45s episode deadline
                    let paused=consumer.step(Riz6).unwrap();
                    assert!(if unacked {matches!(paused,Progress::Incomplete)} else {matches!(paused,Progress::Paused)});
                    assert_eq!(consumer.snapshot().unwrap()["models"], before["models"]);
                    peer.send(message(recovered_at.div_euclid(60_000)*60_000)).await.unwrap();
                    accepted(&mut feedback, recovered_at).await;
                    until(|| {
                        group
                            .shared
                            .control
                            .lock()
                            .unwrap()
                            .life
                            .lane(Riz6)
                            .unwrap()
                            .source()
                            == lifecycle::SourceState::Ready
                    })
                    .await;
                    let after = consumer.snapshot().unwrap();
                    assert_eq!(
                        after["models"], before["models"],
                        "recovery invokes no model callback"
                    );
                    assert_eq!(
                        after["frontiers"], before["frontiers"],
                        "no extra M10 or cursor advance"
                    );
                    if unacked {
                        assert!(matches!(consumer.step(Riz6).unwrap(),Progress::Incomplete));
                        assert_eq!(
                            consumer.snapshot().unwrap()["models"],
                            before["models"],
                            "expired model retains exact unacked result, no callback or LIVE promotion"
                        );
                    } else {
                        assert!(matches!(consumer.step(Riz6).unwrap(), Progress::Waiting));
                    }
                    }
                    source.stop.stop();
                };
                let (report, ()) = tokio::join!(run, orchestrate);
                let report = report.unwrap();
                assert_eq!(report.canonical_commits, 1);
                assert_eq!(report.recovery.len(), reconnects);
                assert!(report.recovery.iter().all(|r| !r.canonical_unresolved && !r.transport_unresolved));
                assert!(report.all_workers_drained && report.session_finalized);
                assert!(!root.is_stopped());
            });
    });
}
