//! Focused production receipt negative gates. Only owned synthetic Redis/loopback.
use super::{
    tests::*,
    tests_receipts::{canonical, key, setup},
    *,
};
use crate::m10::store::receipts::{classify_reply, eligible_provenance, Failure, Provenance};
use serde_json::json;
use std::time::Duration;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

#[test]
fn receipt_r1_first_append_is_not_live_cutover_and_lookup_classification_is_strict() {
    let open = 600000;
    let close = open + 600000;
    let late = super::receipts::observation_boundary_ms(close + 100).unwrap();
    assert_eq!(
        eligible_provenance(Provenance::ObservedPublication, open, Some(late)),
        Provenance::HistoricalCatchup
    );
    let straddles = super::receipts::observation_boundary_ms(open + 100).unwrap();
    assert_eq!(
        eligible_provenance(Provenance::ObservedPublication, open, Some(straddles)),
        Provenance::HistoricalCatchup
    );
    let full = super::receipts::observation_boundary_ms(open - 1).unwrap();
    assert_eq!(
        eligible_provenance(Provenance::ObservedPublication, open, Some(full)),
        Provenance::ObservedPublication
    );
    assert_eq!(
        eligible_provenance(Provenance::RecoveredContextOnly, open, Some(full)),
        Provenance::RecoveredContextOnly
    );
    assert_eq!(
        eligible_provenance(Provenance::ObservedPublication, open, None),
        Provenance::HistoricalCatchup
    );
    for (reason, error) in [
        ("FENCE", Error::LifecycleHold),
        ("SOURCE_CORRUPT", Error::CanonicalIntegrity),
        ("VETO", Error::CalendarVeto),
    ] {
        assert_eq!(
            classify_reply(&[reason.into()]),
            Err(Failure::Canonical(error))
        );
    }
    assert_eq!(
        classify_reply(&["STALE_EPOCH".into()]),
        Err(Failure::Unavailable)
    );
}

fn wire_command(wire: &fence::WireFixture) -> redis::Cmd {
    let mut q = redis::cmd("EVAL");
    q.arg(&wire.0).arg(wire.1.len());
    for key in &wire.1 {
        q.arg(key);
    }
    for arg in &wire.2 {
        q.arg(arg);
    }
    q
}
async fn raw_reply(c: &Config, wire: &fence::WireFixture) -> Vec<String> {
    wire_command(wire)
        .query_async(&mut data::connection(c).await.unwrap())
        .await
        .unwrap()
}

/// Exact captured production Lua is SUBMITTED to a TCP gate before revocation.
/// The gate forwards it only after a later barrier/policy/STOP. No logic copy.
async fn submit_delayed(
    c: &Config,
    wire: fence::WireFixture,
) -> (
    tokio::sync::oneshot::Sender<()>,
    tokio::task::JoinHandle<Vec<String>>,
) {
    let info = redis::Client::open(c.redis_url.as_str())
        .unwrap()
        .get_connection_info()
        .clone();
    let redis::ConnectionAddr::Tcp(host, port) = info.addr else {
        panic!("owned loopback TCP only")
    };
    assert_eq!(host, "127.0.0.1");
    assert!((1..=15).contains(&info.redis.db));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let packed = wire_command(&wire).get_packed_command();
    let length = packed.len();
    let (release, wait) = tokio::sync::oneshot::channel();
    let (ready, submitted) = tokio::sync::oneshot::channel();
    let proxy = tokio::spawn(async move {
        let (mut client, _) = listener.accept().await.unwrap();
        let mut request = vec![0; length];
        client.read_exact(&mut request).await.unwrap();
        ready.send(()).unwrap();
        wait.await.unwrap();
        let mut upstream = TcpStream::connect((host.as_str(), port)).await.unwrap();
        upstream
            .write_all(&redis::cmd("SELECT").arg(info.redis.db).get_packed_command())
            .await
            .unwrap();
        let mut ok = [0; 5];
        upstream.read_exact(&mut ok).await.unwrap();
        assert_eq!(&ok, b"+OK\r\n");
        upstream.write_all(&request).await.unwrap();
        let mut response = vec![];
        let mut block = [0; 4096];
        loop {
            let n = upstream.read(&mut block).await.unwrap();
            assert!(n > 0);
            response.extend_from_slice(&block[..n]);
            assert!(response.len() < 65536);
            if let Ok(value) = redis::parse_redis_value(&response) {
                client.write_all(&response).await.unwrap();
                return redis::from_redis_value::<Vec<String>>(&value).unwrap();
            }
        }
    });
    let mut client = TcpStream::connect(address).await.unwrap();
    client.write_all(&packed).await.unwrap();
    submitted.await.unwrap();
    // Request bytes have crossed a real socket. Keep the client until completion.
    let result = tokio::spawn(async move {
        let result = proxy.await.unwrap();
        drop(client);
        result
    });
    (release, result)
}

#[tokio::test]
#[ignore = "owned disposable Redis7 only"]
async fn receipt_r1_submitted_cancelled_append_lookup_revoked_by_barrier_policy_and_stop() {
    for lookup in [false, true] {
        for revocation in ["barrier", "policy", "stop"] {
            let (_root, c, r, store, p) = setup().await;
            let before = canonical(&c).await;
            let hook = if lookup {
                &r.before_receipt_lookup
            } else {
                &r.before_receipt_write
            };
            hook.active.store(true, Ordering::SeqCst);
            let plan = p.clone();
            let rt = r.clone();
            let job = tokio::spawn(async move {
                store
                    .publication_receipt(
                        &plan,
                        plan.labels[0],
                        &rt,
                        Provenance::ObservedPublication,
                        10,
                    )
                    .await
            });
            tokio::time::timeout(Duration::from_secs(3), hook.entered.notified())
                .await
                .unwrap();
            let wire = hook.wire.lock().unwrap().clone().unwrap();
            let (release, delayed) = submit_delayed(&c, wire.clone()).await;
            job.abort();
            assert!(job.await.unwrap_err().is_cancelled());
            match revocation {
                "barrier" => r.validate_live().await.unwrap(),
                "policy" => {
                    policy(
                        &c,
                        json!([{"from_ms":p.labels[0],"to_ms":p.labels[0]+600000,"action":"publication_veto","official_url":"https://www.moex.com/fixture-receipt-veto"}]),
                    );
                    let (tx, rx) = watch::channel(false);
                    let watcher = tokio::spawn(r.clone().calendar_watch(tx.clone(), rx));
                    let proposed = r.policy().unwrap();
                    tokio::time::timeout(Duration::from_secs(3), async {
                        loop {
                            let accepted: (u64, String) =
                                r.disk.read("calendar-revision.json").unwrap();
                            if accepted.0 == proposed.revision {
                                break;
                            }
                            tokio::time::sleep(Duration::from_millis(10)).await;
                        }
                    })
                    .await
                    .unwrap();
                    tx.send(true).unwrap();
                    watcher.await.unwrap().unwrap();
                    let mut fresh = wire.clone();
                    let mut g: serde_json::Value =
                        serde_json::from_str(fresh.2.last().unwrap()).unwrap();
                    g["epoch"] = json!(r.write_state.lock().await.epoch().unwrap());
                    g["windows"] = serde_json::to_value(&proposed.windows).unwrap();
                    *fresh.2.last_mut().unwrap() = g.to_string();
                    assert_eq!(raw_reply(&c, &fresh).await, ["VETO"]);
                }
                "stop" => r.finish(true, false).await.unwrap(),
                _ => unreachable!(),
            }
            let receipt_before: Option<String> = redis::cmd("GET")
                .arg(key(&c, "m10-receipt-state"))
                .query_async(&mut data::connection(&c).await.unwrap())
                .await
                .unwrap();
            release.send(()).unwrap();
            let reply = tokio::time::timeout(Duration::from_secs(3), delayed)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(reply, ["STALE_EPOCH"]);
            assert_eq!(classify_reply(&reply), Err(Failure::Unavailable));
            assert!(!r.has_holds());
            let receipt_after: Option<String> = redis::cmd("GET")
                .arg(key(&c, "m10-receipt-state"))
                .query_async(&mut data::connection(&c).await.unwrap())
                .await
                .unwrap();
            assert_eq!(receipt_before, receipt_after);
            assert_eq!(canonical(&c).await, before);
            if revocation != "stop" {
                r.validate_live().await.unwrap();
                r.finish(true, false).await.unwrap();
            }
            println!("R1_RECEIPT_DELAYED_WIRE_PASS lookup={lookup} revocation={revocation} submitted_TCP=true canonical_unchanged=true global_hold=false");
        }
    }
}

#[tokio::test]
#[ignore = "owned disposable Redis7 only"]
async fn receipt_r1_actual_second_lookup_keeps_fence_corruption_and_expiry_strict() {
    for case in ["FENCE", "SOURCE_CORRUPT", "VETO", "UNKNOWN_EPOCH"] {
        let (_root, c, r, store, p) = setup().await;
        if case == "VETO" {
            let path = &c.continuous.as_ref().unwrap().calendar_policy_file;
            let mut value: serde_json::Value =
                serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
            value["valid_until_ms"] = json!(now() + 1500);
            value["revision"] = json!(value["revision"].as_u64().unwrap() + 1);
            std::fs::write(path, serde_json::to_vec(&value).unwrap()).unwrap();
        }
        r.before_receipt_lookup.active.store(true, Ordering::SeqCst);
        let plan = p.clone();
        let rt = r.clone();
        let job = tokio::spawn(async move {
            store
                .publication_receipt(
                    &plan,
                    plan.labels[0],
                    &rt,
                    Provenance::ObservedPublication,
                    10,
                )
                .await
        });
        tokio::time::timeout(
            Duration::from_secs(3),
            r.before_receipt_lookup.entered.notified(),
        )
        .await
        .unwrap();
        let mut conn = data::connection(&c).await.unwrap();
        let expected = match case {
            "FENCE" => {
                let _: () = redis::cmd("SET")
                    .arg(format!("{}:dataset", c.prefix()))
                    .arg("foreign-fixture")
                    .query_async(&mut conn)
                    .await
                    .unwrap();
                Error::LifecycleHold
            }
            "SOURCE_CORRUPT" => {
                let _: usize = redis::cmd("XDEL")
                    .arg(key(&c, "m10"))
                    .arg(format!("{}-0", p.labels[0]))
                    .query_async(&mut conn)
                    .await
                    .unwrap();
                Error::CanonicalIntegrity
            }
            "UNKNOWN_EPOCH" => {
                let _: () = redis::cmd("SET")
                    .arg(format!("{}:write-epoch", c.prefix()))
                    .arg(format!("{}:{}:9999999", r.descriptor.nonce, r.instance))
                    .query_async(&mut conn)
                    .await
                    .unwrap();
                Error::LifecycleHold
            }
            _ => {
                let wire = r
                    .before_receipt_lookup
                    .wire
                    .lock()
                    .unwrap()
                    .clone()
                    .unwrap();
                let g: serde_json::Value = serde_json::from_str(wire.2.last().unwrap()).unwrap();
                let expiry = g["valid_until_ms"].as_i64().unwrap();
                while now() <= expiry {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
                Error::CalendarVeto
            }
        };
        r.before_receipt_lookup.release.notify_one();
        assert!(matches!(job.await.unwrap(),Err(Failure::Canonical(e)) if e==expected));
    }
}

#[tokio::test]
#[ignore = "owned disposable Redis7 only"]
async fn receipt_r1_timeout_rejects_submitted_command_without_holding_healthy_peer_or_stop() {
    let (_root, c, r, store, p) = setup().await;
    let before = canonical(&c).await;
    r.before_receipt_write.active.store(true, Ordering::SeqCst);
    let plan = p.clone();
    let rt = r.clone();
    let job = tokio::spawn(async move {
        let j = crate::journal::Journal::continuous(c.run_id.clone(), plan.instrument, rt);
        store
            .record_receipt(
                &plan,
                plan.labels[0],
                &j,
                Provenance::ObservedPublication,
                10,
            )
            .await
    });
    tokio::time::timeout(
        Duration::from_secs(3),
        r.before_receipt_write.entered.notified(),
    )
    .await
    .unwrap();
    let wire = r.before_receipt_write.wire.lock().unwrap().clone().unwrap();
    let config = r.config.clone();
    let (release, delayed) = submit_delayed(&config, wire).await;
    tokio::time::timeout(Duration::from_secs(1), job)
        .await
        .unwrap()
        .unwrap()
        .unwrap(); // actual250ms timeout
    r.validate_live().await.unwrap();
    release.send(()).unwrap();
    assert_eq!(delayed.await.unwrap(), ["STALE_EPOCH"]);
    assert_eq!(canonical(&config).await, before);
    assert!(!r.has_holds());
    let peer = crate::publication::Publisher::connect(
        &config.redis_url,
        &config.prefix(),
        ShadowInstrument::Riz6,
    )
    .await
    .unwrap()
    .with_runtime(Some(r.clone()));
    let record = super::focused::row(ShadowInstrument::Riz6, now() - 120000);
    peer.publish(&record).await.unwrap();
    assert_eq!(peer.checkpoint().await.unwrap(), Some(record));
    tokio::time::timeout(Duration::from_secs(1), r.finish(true, false))
        .await
        .unwrap()
        .unwrap();
}

#[tokio::test]
#[ignore = "owned disposable Redis7 only"]
async fn receipt_r1_policy_acceptance_waits_for_cancelled_barrier_resolution() {
    let (_root, c, r, store, p) = setup().await;
    let before = canonical(&c).await;
    let prior: (u64, String) = r.disk.read("calendar-revision.json").unwrap();
    policy(&c, json!([]));
    r.after_read_barrier.active.store(true, Ordering::SeqCst);
    {
        let mut state = r.write_state.lock().await;
        r.accept_receipt_calendar_policy(&mut state).await.unwrap();
    }
    let not_yet: (u64, String) = r.disk.read("calendar-revision.json").unwrap();
    assert_eq!(prior, not_yet);
    assert!(!r.has_holds());
    {
        let mut state = r.write_state.lock().await;
        r.accept_receipt_calendar_policy(&mut state).await.unwrap();
    }
    let accepted: (u64, String) = r.disk.read("calendar-revision.json").unwrap();
    assert_eq!(accepted.0, prior.0 + 1);
    r.before_receipt_policy_accept
        .active
        .store(true, Ordering::SeqCst);
    let rt = r.clone();
    let acceptance = tokio::spawn(async move {
        let mut state = rt.write_state.lock().await;
        rt.accept_receipt_calendar_policy(&mut state).await
    });
    tokio::time::timeout(
        Duration::from_secs(1),
        r.before_receipt_policy_accept.entered.notified(),
    )
    .await
    .unwrap();
    policy(&c, json!([])); // file replacement after same-policy check, before accept
    r.before_receipt_policy_accept.release.notify_one();
    acceptance.await.unwrap().unwrap();
    let still_captured: (u64, String) = r.disk.read("calendar-revision.json").unwrap();
    assert_eq!(still_captured, accepted);
    {
        let mut state = r.write_state.lock().await;
        r.accept_receipt_calendar_policy(&mut state).await.unwrap();
    }
    let next: (u64, String) = r.disk.read("calendar-revision.json").unwrap();
    assert_eq!(next.0, accepted.0 + 1);
    store
        .publication_receipt(&p, p.labels[0], &r, Provenance::RecoveredContextOnly, 10)
        .await
        .unwrap();
    assert_eq!(before, canonical(&c).await);
    r.finish(true, false).await.unwrap();
}

#[tokio::test]
#[ignore = "owned disposable Redis7 only"]
async fn receipt_r1_legacy_immutable_receipt_without_cutover_is_preserved_not_upgraded() {
    let (_root, c, r, store, p) = setup().await;
    let before = canonical(&c).await;
    let first = store
        .publication_receipt(&p, p.labels[0], &r, Provenance::ObservedPublication, 10)
        .await
        .unwrap();
    // Synthetic R0-shaped receipt: valid old bytes with no eligibility witness.
    let mut legacy = serde_json::to_value(&first.receipt).unwrap();
    legacy["provenance"] = json!("observed_publication");
    legacy
        .as_object_mut()
        .unwrap()
        .remove("producer_live_from_open_ms");
    let raw = legacy.to_string();
    let digest = crate::digest(raw.as_bytes());
    let mut conn = data::connection(&c).await.unwrap();
    let _: usize = redis::cmd("DEL")
        .arg(key(&c, "m10-receipts"))
        .arg(key(&c, "m10-receipt-index"))
        .arg(key(&c, "m10-receipt-state"))
        .query_async(&mut conn)
        .await
        .unwrap();
    let _: String = redis::cmd("XADD")
        .arg(key(&c, "m10-receipts"))
        .arg(&first.receipt_id)
        .arg("values_sha256")
        .arg(&digest)
        .arg("payload")
        .arg(&raw)
        .query_async(&mut conn)
        .await
        .unwrap();
    let _: usize = redis::cmd("HSET")
        .arg(key(&c, "m10-receipt-index"))
        .arg(&first.receipt.canonical_id)
        .arg(json!({"id":first.receipt_id,"sha":digest}).to_string())
        .query_async(&mut conn)
        .await
        .unwrap();
    let _: () = redis::cmd("SET")
        .arg(key(&c, "m10-receipt-state"))
        .arg(json!({"count":1,"tail":first.receipt_id}).to_string())
        .query_async(&mut conn)
        .await
        .unwrap();
    r.begin_receipt_observation(p.instrument).unwrap();
    let retained = store
        .publication_receipt(&p, p.labels[0], &r, Provenance::RecoveredContextOnly, 10)
        .await
        .unwrap();
    assert_eq!(retained.receipt_sha256, digest);
    assert!(retained.receipt.producer_live_from_open_ms.is_none());
    assert!(retained.reused_existing);
    let historical = store
        .publication_receipt(&p, p.labels[2], &r, Provenance::ObservedPublication, 10)
        .await
        .unwrap();
    assert_eq!(historical.receipt.provenance, Provenance::HistoricalCatchup);
    assert!(historical.receipt.producer_live_from_open_ms.is_some());
    assert_eq!(before, canonical(&c).await);
    r.finish(true, false).await.unwrap();
}
