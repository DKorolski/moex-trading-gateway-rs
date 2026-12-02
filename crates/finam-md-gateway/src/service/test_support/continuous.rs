//! Real supervisor/process + HTTP/WS/Redis fixtures. No FINAM or VPS.
use super::process::Process;
use super::*;
use crate::continuous::{
    self,
    tests::{approve, config as continuous_config, policy, prepare_redis, Directory},
};

#[tokio::test]
#[ignore = "requires disposable local Redis and cfg(test) subprocesses"]
async fn continuous_actual_process_crash_is_not_clean_and_requires_explicit_ack() {
    let root = Directory::new();
    let c = continuous_config(&root, std::env::var("FINAM_MD_TEST_REDIS_URL").unwrap());
    policy(&c, json!([]));
    prepare_redis(&c).await;
    continuous::initialize(&c).await.unwrap();
    let fixture = Fixture::start().await;
    let wire = fixture.upstream.wire.as_ref().unwrap();
    let mut first = Process::start(&c, wire);
    first.ready().await;
    let p = Publisher::connect(&c.redis_url, &c.prefix(), ShadowInstrument::Imoexf)
        .await
        .unwrap();
    let before = p.checkpoint().await.unwrap().unwrap();
    let (status, _) = first.finish(libc::SIGKILL).await;
    assert!(!status.success());
    wait_closed(&fixture.state).await;
    let status = continuous::inspect(&c).unwrap();
    assert_eq!(status["last_attempt"]["orderly"], false);
    assert!(
        continuous::Runtime::open(&c, continuous::instance_token(&c).unwrap())
            .await
            .is_err()
    );
    assert!(continuous::maintain(&c).await.is_err());
    // No HOLD latch is necessary to prove the previous process was unclean.
    assert!(!root.0.join("holds.json").exists());
    approve(&c, vec![]);
    continuous::acknowledge(&c).await.unwrap();
    assert!(
        continuous::acknowledge(&c).await.is_err(),
        "same approval replay"
    );
    fixture.state.stage.store(1, Ordering::SeqCst);
    let mut second = Process::start(&c, wire);
    second.ready().await;
    let (status, rows) = second.finish(libc::SIGTERM).await;
    assert!(status.success());
    assert!(rows.iter().any(|r| r["event"] == "STOPPED"));
    let after = p.checkpoint().await.unwrap().unwrap();
    assert!(after.open_ms >= before.open_ms);
    assert_eq!(
        continuous::inspect(&c).unwrap()["last_attempt"]["orderly"],
        true
    );
    // All new worker instances start with empty RAM WS coverage, unchanged tail
    // bytes remain history, not a fresh DATA claim from reopening.
    let r = continuous::Runtime::open(&c, continuous::instance_token(&c).unwrap())
        .await
        .unwrap();
    assert!(!r.has_holds());
    r.finish(true, false).await.unwrap();
    println!("CONTINUOUS_PROCESS_PASS sigkill_not_clean=true absence_hold_not_clean=true ack_once=true sigterm_join=true finam=false");
}

#[tokio::test]
#[ignore = "requires disposable local Redis and cfg(test) subprocesses"]
async fn continuous_runtime_veto_and_disconnect_without_model_or_restart() {
    let root = Directory::new();
    let c = continuous_config(&root, std::env::var("FINAM_MD_TEST_REDIS_URL").unwrap());
    policy(&c, json!([]));
    prepare_redis(&c).await;
    continuous::initialize(&c).await.unwrap();
    let fixture = Fixture::start().await;
    let wire = fixture.upstream.wire.as_ref().unwrap();
    let mut process = Process::start(&c, wire);
    process.ready().await;
    let n = Utc::now().timestamp_millis();
    policy(
        &c,
        json!([{"from_ms":n-600000,"to_ms":n+120000,"action":"publication_veto","official_url":"https://www.moex.com/fixture"}]),
    );
    fixture.state.disconnect.notify_waiters();
    let event = process.event("PUBLICATION_VETO").await;
    assert_eq!(event["details"]["reason"], "CALENDAR_VETO");
    let status = continuous::inspect(&c).unwrap();
    assert_eq!(status["exceptional_publication_veto"], true);
    assert_eq!(status["readiness_proven"], false);
    // A direct exchange requirement closes all sockets; ordinary quiet did not.
    policy(
        &c,
        json!([{"from_ms":n-1000,"to_ms":n+120000,"action":"disconnect","official_url":"https://www.moex.com/fixture"}]),
    );
    let (status, events) = process.finish(0).await;
    assert!(status.success());
    assert!(events.iter().any(|r| r["event"] == "STOPPED"));
    wait_closed(&fixture.state).await;
    assert!(
        continuous::Runtime::open(&c, continuous::instance_token(&c).unwrap())
            .await
            .is_err()
    );
    assert_eq!(
        continuous::inspect(&c).unwrap()["exchange_disconnect_required"],
        true
    );
    println!("CONTINUOUS_VETO_PASS live_policy=true no_canonical_test_data=true disconnect_join=true no_auto_restart=true finam=false");
}

#[tokio::test]
#[ignore = "requires disposable local Redis and cfg(test) subprocesses"]
async fn continuous_persisted_protocol_hold_keeps_healthy_peers_and_survives_restart() {
    let root = Directory::new();
    let c = continuous_config(&root, std::env::var("FINAM_MD_TEST_REDIS_URL").unwrap());
    policy(&c, json!([]));
    prepare_redis(&c).await;
    continuous::initialize(&c).await.unwrap();
    let fixture = Fixture::start().await;
    fixture.state.ws_mode.store(4, Ordering::SeqCst);
    let wire = fixture.upstream.wire.as_ref().unwrap();
    let mut process = Process::start(&c, wire);
    process.event("SOURCE_HOLD").await;
    process.ready().await;
    let (status, _) = process.finish(libc::SIGTERM).await;
    assert!(!status.success());
    let r = continuous::Runtime::open(&c, continuous::instance_token(&c).unwrap())
        .await
        .unwrap();
    assert!(r.held(ShadowInstrument::Imoexf, 60));
    assert!(!r.held(ShadowInstrument::Usdrubf, 60));
    assert!(!r.held(ShadowInstrument::Riz6, 60));
    r.finish(true, true).await.unwrap();
    drop(r);
    // Restart never deletes a latch. Recovery of the healthy peers does not
    // promote the failed lane back to READY.
    fixture.state.stage.store(1, Ordering::SeqCst);
    let mut again = Process::start(&c, wire);
    again.ready().await;
    let (status, rows) = again.finish(libc::SIGTERM).await;
    assert!(!status.success());
    assert!(!rows.iter().any(|r| r["instrument"] == "imoexf"
        && r["timeframe_seconds"] == 60
        && r["event"] == "WS_CONNECTING"));
    approve(&c, vec!["imoexf:60".into()]);
    continuous::acknowledge(&c).await.unwrap();
    let r = continuous::Runtime::open(&c, continuous::instance_token(&c).unwrap())
        .await
        .unwrap();
    assert!(!r.held(ShadowInstrument::Imoexf, 60));
    r.finish(true, false).await.unwrap();
    println!("CONTINUOUS_HOLD_PASS unknown_protocol_terminal=true independent_peers=true sticky_restart=true explicit_ack=true finam=false");
}

#[tokio::test]
#[ignore = "requires disposable local Redis and cfg(test) subprocesses"]
async fn continuous_stop_during_auth_and_resync_is_orderly_not_crash_ack() {
    for mode in [1, 2] {
        let root = Directory::new();
        let c = continuous_config(&root, std::env::var("FINAM_MD_TEST_REDIS_URL").unwrap());
        policy(&c, json!([]));
        prepare_redis(&c).await;
        continuous::initialize(&c).await.unwrap();
        let fixture = Fixture::start().await;
        fixture.state.http_mode.store(mode, Ordering::SeqCst);
        let mut process = Process::start(&c, fixture.upstream.wire.as_ref().unwrap());
        process.event("START").await;
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let entered = if mode == 1 {
                    fixture.state.auth_calls.load(Ordering::SeqCst)
                } else {
                    fixture.state.history_calls.load(Ordering::SeqCst)
                };
                if entered > 0 {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        let (status, events) = process.finish(libc::SIGTERM).await;
        assert!(status.success());
        assert!(events.iter().any(|v| v["event"] == "STOPPED"));
        assert_eq!(
            continuous::inspect(&c).unwrap()["last_attempt"]["orderly"],
            true
        );
        assert!(!events.iter().any(|v| v["event"] == "READY"));
        let r = continuous::Runtime::open(&c, continuous::instance_token(&c).unwrap())
            .await
            .unwrap();
        r.finish(true, false).await.unwrap();
    }
}
