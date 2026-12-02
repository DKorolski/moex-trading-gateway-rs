use super::*;
use crate::continuous::{
    self,
    focused::{row, RedisFixture},
    tests::{config as config2, policy, prepare_redis, Directory},
    Runtime,
};
use crate::m10::{
    calendar::Calendar,
    store::{Session, Store},
    Slot,
};

async fn runtime() -> (Directory, Config, Arc<Runtime>) {
    let root = Directory::new();
    let c = config2(&root, std::env::var("FINAM_MD_TEST_REDIS_URL").unwrap());
    policy(&c, json!([]));
    prepare_redis(&c).await;
    continuous::initialize(&c).await.unwrap();
    let r = Runtime::open(&c, continuous::instance_token(&c).unwrap())
        .await
        .unwrap();
    (root, c, r)
}
fn replace(c: &Config, mut f: impl FnMut(&mut Value)) {
    use std::os::unix::fs::PermissionsExt;
    let path = &c.continuous.as_ref().unwrap().calendar_policy_file;
    let mut value: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    value["revision"] = (value["revision"].as_u64().unwrap() + 1).into();
    f(&mut value);
    let tmp = path.with_extension("replacement");
    std::fs::write(&tmp, serde_json::to_vec(&value).unwrap()).unwrap();
    std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600)).unwrap();
    std::fs::rename(tmp, path).unwrap();
}
async fn accepted(c: &Config) {
    let target: Value = serde_json::from_slice(
        &std::fs::read(&c.continuous.as_ref().unwrap().calendar_policy_file).unwrap(),
    )
    .unwrap();
    let path = c
        .continuous
        .as_ref()
        .unwrap()
        .state_dir
        .join("calendar-revision.json");
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let stored: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            if stored["body"][0] == target["revision"] {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
}
#[tokio::test]
#[ignore = "requires disposable local Redis"]
async fn r1_m10_delayed_production_rest_veto_or_expiry_cannot_commit() {
    for reason in ["veto", "expiry"] {
        let root = Directory::new();
        let c = config2(&root, std::env::var("FINAM_MD_TEST_REDIS_URL").unwrap());
        policy(&c, json!([]));
        prepare_redis(&c).await;
        continuous::initialize(&c).await.unwrap();
        let fixture = Fixture::start().await;
        fixture.state.http_mode.store(7, Ordering::SeqCst);
        let i = ShadowInstrument::Imoexf;
        let grant = fixture.upstream.grant().await.unwrap();
        let cal = Calendar::admit(
            fixture.upstream.schedule(i, &grant.token).await.unwrap(),
            i,
            Utc::now().timestamp_millis(),
        )
        .unwrap();
        let p = cal.plan(*cal.days.keys().next().unwrap()).unwrap().unwrap();
        let db = Store::new(
            Publisher::connect(&c.redis_url, &c.prefix(), i)
                .await
                .unwrap(),
            &c.prefix(),
            i,
        );
        db.append_session(&Session::Plan(p.clone())).await.unwrap();
        let r = Runtime::open(&c, continuous::instance_token(&c).unwrap())
            .await
            .unwrap();
        let (stop, rx) = watch::channel(false);
        let (_coverage, proof) = watch::channel(None);
        let j = Arc::new(Journal::continuous(c.run_id.clone(), i, r.clone()));
        let task = tokio::spawn(crate::m10::run(
            Arc::new(c.clone()),
            fixture.upstream.clone(),
            i,
            j,
            proof,
            rx.clone(),
        ));
        tokio::time::timeout(
            Duration::from_secs(3),
            fixture.state.history_entered.notified(),
        )
        .await
        .unwrap();
        let watcher = if reason == "veto" {
            policy(
                &c,
                json!([{"from_ms":p.labels[0],"to_ms":p.labels[0]+600000,"action":"publication_veto","official_url":"https://www.moex.com/fixture"}]),
            );
            let task = tokio::spawn(r.clone().calendar_watch(stop.clone(), rx.clone()));
            accepted(&c).await;
            Some(task)
        } else {
            replace(&c, |v| {
                v["valid_until_ms"] = (Utc::now().timestamp_millis() + 100).into()
            });
            tokio::time::sleep(Duration::from_millis(150)).await;
            None
        };
        fixture.state.history_release.notify_one();
        let failure = tokio::time::timeout(Duration::from_secs(4), task)
            .await
            .unwrap()
            .unwrap()
            .unwrap_err();
        assert!(matches!(failure, Error::Calendar | Error::CalendarVeto));
        assert!(db.slot_tail().await.unwrap().is_none());
        let mut conn = redis::Client::open(c.redis_url.as_str())
            .unwrap()
            .get_multiplexed_async_connection()
            .await
            .unwrap();
        let frontier: Option<String> = redis::cmd("GET")
            .arg(format!("{}:imoexf:m10-frontier", c.prefix()))
            .query_async(&mut conn)
            .await
            .unwrap();
        assert!(frontier.is_none());
        if reason == "veto" {
            let healthy = Publisher::connect(&c.redis_url, &c.prefix(), ShadowInstrument::Usdrubf)
                .await
                .unwrap()
                .with_runtime(Some(r.clone()));
            healthy
                .publish(&row(
                    ShadowInstrument::Usdrubf,
                    Utc::now().timestamp_millis() - 120000,
                ))
                .await
                .unwrap();
        }
        stop.send(true).unwrap();
        if let Some(t) = watcher {
            t.await.unwrap().unwrap();
        }
        r.latch(i, 600, failure).unwrap();
        r.finish(true, true).await.unwrap();
    }
    println!("R1_REST_POLICY_PASS actual_m10_run_and_http_barrier=true accepted_veto_or_expiry_after_rest=true no_slot_or_frontier=true healthy_unaffected_range=true");
}

#[tokio::test]
#[ignore = "requires disposable local Redis"]
async fn r1_policy_expiry_at_redis_linearization_blocks_previously_admitted_m1() {
    let (_root, c, r) = runtime().await;
    let deadline = Utc::now().timestamp_millis() + 700;
    replace(&c, |v| v["valid_until_ms"] = deadline.into());
    r.before_write.active.store(true, Ordering::SeqCst);
    let p = Publisher::connect(&c.redis_url, &c.prefix(), ShadowInstrument::Imoexf)
        .await
        .unwrap()
        .with_runtime(Some(r.clone()));
    let task = tokio::spawn(async move {
        p.publish(&row(
            ShadowInstrument::Imoexf,
            Utc::now().timestamp_millis() - 120000,
        ))
        .await
    });
    tokio::time::timeout(Duration::from_secs(3), r.before_write.entered.notified())
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(
        (deadline - Utc::now().timestamp_millis()).max(0) as u64 + 30,
    ))
    .await;
    r.before_write.release.notify_one();
    assert_eq!(task.await.unwrap().err(), Some(Error::CalendarVeto));
    let p = Publisher::connect(&c.redis_url, &c.prefix(), ShadowInstrument::Imoexf)
        .await
        .unwrap();
    assert!(p.checkpoint().await.unwrap().is_none());
    r.finish(true, false).await.unwrap();
    println!("R1_EXPIRY_LUA_PASS policy_valid_at_rust_precheck=true expired_before_actual_lua=true zero_m1_mutation=true");
}

#[tokio::test]
#[ignore = "requires disposable local Redis"]
async fn r1_fenced_calendar_admission_covers_m1_plan_and_eod() {
    for kind in ["m1", "plan", "eod"] {
        let root = Directory::new();
        let c = config2(&root, std::env::var("FINAM_MD_TEST_REDIS_URL").unwrap());
        policy(&c, json!([]));
        prepare_redis(&c).await;
        continuous::initialize(&c).await.unwrap();
        let fixture = Fixture::start().await;
        let i = ShadowInstrument::Imoexf;
        let grant = fixture.upstream.grant().await.unwrap();
        let cal = Calendar::admit(
            fixture.upstream.schedule(i, &grant.token).await.unwrap(),
            i,
            Utc::now().timestamp_millis(),
        )
        .unwrap();
        let p = cal.plan(*cal.days.keys().next().unwrap()).unwrap().unwrap();
        let source = Publisher::connect(&c.redis_url, &c.prefix(), i)
            .await
            .unwrap();
        let raw = Store::new(source, &c.prefix(), i);
        if kind == "eod" {
            raw.append_session(&Session::Plan(p.clone())).await.unwrap();
            for label in &p.labels {
                raw.append_slot(
                    &Slot::historical_fixture(&p, *label, crate::m10::tests::raw(&p, *label, &[1])),
                    &p,
                )
                .await
                .unwrap();
            }
        }
        let r = Runtime::open(&c, continuous::instance_token(&c).unwrap())
            .await
            .unwrap();
        let source = Publisher::connect(&c.redis_url, &c.prefix(), i)
            .await
            .unwrap()
            .with_runtime(Some(r.clone()));
        let db = Store::new(source.clone(), &c.prefix(), i);
        policy(
            &c,
            json!([{"from_ms":p.labels[0],"to_ms":p.labels[0]+600000,"action":"publication_veto","official_url":"https://www.moex.com/fixture"}]),
        );
        let outcome = match kind {
            "m1" => source.publish(&row(i, p.labels[0] + 60000)).await,
            "plan" => db.append_session(&Session::Plan(p.clone())).await,
            _ => {
                let e = crate::m10::store::Eod::build(
                    p.clone(),
                    db.day_slots(&p).await.unwrap(),
                    Utc::now().timestamp_millis(),
                )
                .unwrap();
                db.append_session(&Session::Eod(e)).await
            }
        };
        assert_eq!(outcome.err(), Some(Error::CalendarVeto), "{kind}");
        if kind == "eod" {
            assert!(matches!(
                raw.session().await.unwrap(),
                Some(Session::Plan(_))
            ));
        } else {
            assert!(raw.session().await.unwrap().is_none());
            assert!(source.checkpoint().await.unwrap().is_none());
        }
        r.finish(true, false).await.unwrap();
    }
    println!("R1_ADMISSION_PASS m1=true plan=true eod=true no_fake_eod=true");
}

#[tokio::test]
#[ignore = "requires disposable local Redis"]
async fn r1_disconnect_during_pending_resource_probe_closes_actual_ws_without_waiting_info() {
    let (_root, c, r) = runtime().await;
    let fixture = Fixture::start().await;
    let i = ShadowInstrument::Imoexf;
    let (stop, mut rx) = watch::channel(false);
    let (coverage, _) = watch::channel(None);
    let j = Arc::new(Journal::continuous(c.run_id.clone(), i, r.clone()));
    let worker = tokio::spawn(worker_feed(
        Arc::new(c.clone()),
        fixture.upstream.clone(),
        i,
        j.clone(),
        stop.clone(),
        rx.clone(),
        coverage,
    ));
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            if j.fixture_lines().iter().any(|v| v["event"] == "READY") {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    r.before_resource_read.active.store(true, Ordering::SeqCst);
    let monitor = tokio::spawn(r.clone().monitor(stop.clone(), rx.clone()));
    tokio::time::timeout(
        Duration::from_secs(3),
        r.before_resource_read.entered.notified(),
    )
    .await
    .unwrap();
    let watcher = tokio::spawn(r.clone().calendar_watch(stop.clone(), rx.clone()));
    let n = Utc::now().timestamp_millis();
    let started = std::time::Instant::now();
    policy(
        &c,
        json!([{"from_ms":n-1000,"to_ms":n+60000,"action":"disconnect","official_url":"https://www.moex.com/fixture"}]),
    );
    tokio::time::timeout(
        Duration::from_millis(1500),
        crate::service::wait_stop(&mut rx),
    )
    .await
    .unwrap();
    tokio::time::timeout(Duration::from_secs(3), worker)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    monitor.await.unwrap().unwrap();
    watcher.await.unwrap().unwrap();
    wait_closed(&fixture.state).await;
    assert!(started.elapsed() < Duration::from_millis(2500));
    r.finish(true, false).await.unwrap();
    println!("R1_DISCONNECT_PASS info_probe_still_pending=true independent_calendar_guard=true stop_signal_under_1500ms=true actual_ws_join_under_2500ms=true");
}

#[tokio::test]
#[ignore = "creates only its own additional loopback Redis"]
async fn r1_actual_gateway_alive_redis_replaced_healthy_info_no_rebootstrap_and_global_hold() {
    for foreign in [false, true] {
        let root = Directory::new();
        let mut redis = RedisFixture::new();
        let c = config2(&root, redis.url());
        policy(&c, json!([]));
        prepare_redis(&c).await;
        continuous::initialize(&c).await.unwrap();
        let fixture = Fixture::start().await;
        let mut process =
            super::process::Process::start(&c, fixture.upstream.wire.as_ref().unwrap());
        process.ready().await;
        redis.restart(true);
        prepare_redis(&c).await;
        if foreign {
            let mut conn = redis::Client::open(c.redis_url.as_str())
                .unwrap()
                .get_multiplexed_async_connection()
                .await
                .unwrap();
            let _: String = redis::cmd("SET")
                .arg(format!("{}:dataset", c.prefix()))
                .arg("foreign-dataset")
                .query_async(&mut conn)
                .await
                .unwrap();
        }
        fixture.state.disconnect.notify_waiters();
        let (status, events) = process.finish(0).await;
        assert!(!status.success());
        assert!(events
            .iter()
            .any(|v| v["details"]["reason"] == "LIFECYCLE_HOLD"));
        let snapshot = continuous::inspect(&c).unwrap();
        assert_eq!(snapshot["holds"]["global"]["reason"], "LIFECYCLE_HOLD");
        assert_eq!(snapshot["last_attempt"]["orderly"], false);
        let mut conn = redis::Client::open(c.redis_url.as_str())
            .unwrap()
            .get_multiplexed_async_connection()
            .await
            .unwrap();
        for i in &c.instruments {
            for suffix in ["m1", "m10", "sessions"] {
                let len: usize = redis::cmd("XLEN")
                    .arg(format!(
                        "{}:{}:{suffix}",
                        c.prefix(),
                        i.symbol().to_ascii_lowercase()
                    ))
                    .query_async(&mut conn)
                    .await
                    .unwrap();
                assert_eq!(len, 0);
            }
        }
        wait_closed(&fixture.state).await;
    }
    println!("R1_ACTOR_REDIS_REPLACEMENT_PASS unchanged_md_process=true healthy_replacement_info=true no_m1_m10_session_bootstrap=true durable_global_hold=true");
}

#[tokio::test]
#[ignore = "requires disposable local Redis"]
async fn r1_policy_acceptance_serializes_with_inflight_commit_and_preserves_old_windows() {
    let (_root, c, r) = runtime().await;
    let record = row(
        ShadowInstrument::Imoexf,
        Utc::now().timestamp_millis() - 120000,
    );
    let p = Publisher::connect(&c.redis_url, &c.prefix(), ShadowInstrument::Imoexf)
        .await
        .unwrap()
        .with_runtime(Some(r.clone()));
    let clone = p.clone();
    let proposed = record.clone();
    r.before_write.active.store(true, Ordering::SeqCst);
    let write = tokio::spawn(async move { clone.publish(&proposed).await });
    tokio::time::timeout(Duration::from_secs(3), r.before_write.entered.notified())
        .await
        .unwrap();
    let accepted_path = c
        .continuous
        .as_ref()
        .unwrap()
        .state_dir
        .join("calendar-revision.json");
    let old = std::fs::read(&accepted_path).unwrap();
    policy(
        &c,
        json!([{"from_ms":record.open_ms,"to_ms":record.close_ms,"action":"publication_veto","official_url":"https://www.moex.com/fixture"}]),
    );
    let (stop, rx) = watch::channel(false);
    let watcher = tokio::spawn(r.clone().calendar_watch(stop.clone(), rx));
    tokio::time::sleep(Duration::from_millis(1100)).await;
    assert_eq!(
        std::fs::read(&accepted_path).unwrap(),
        old,
        "proposed file is not an effective accepted revision during prior admission"
    );
    r.before_write.release.notify_one();
    write.await.unwrap().unwrap();
    accepted(&c).await;
    assert_eq!(p.publish(&record).await.err(), Some(Error::CalendarVeto));
    // No retroactive canonical rewrite, and no expiry/roll-forward removal of
    // an earlier official veto window even when the incoming revision is higher.
    let retained = Publisher::connect(&c.redis_url, &c.prefix(), ShadowInstrument::Imoexf)
        .await
        .unwrap()
        .checkpoint()
        .await
        .unwrap()
        .unwrap();
    assert_eq!(retained.values_hash(), record.values_hash());
    stop.send(true).unwrap();
    watcher.await.unwrap().unwrap();
    replace(&c, |v| v["windows"] = json!([]));
    assert_eq!(
        p.publish(&row(
            ShadowInstrument::Imoexf,
            Utc::now().timestamp_millis() - 60000 - 2000
        ))
        .await
        .err(),
        Some(Error::Calendar)
    );
    r.finish(true, false).await.unwrap();
    println!("R1_POLICY_FENCE_PASS transition_after_prior_admission=true accepted_revision_blocks_following_commit=true no_rewrite=true old_official_windows_not_dropped=true");
}
