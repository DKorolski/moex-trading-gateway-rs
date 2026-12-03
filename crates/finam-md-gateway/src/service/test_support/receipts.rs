//! Opt-in receipt path in the REAL production M10 actor, synthetic loopback only.
use super::*;
use crate::continuous::{
    self,
    tests::{config as config2, policy, prepare_redis, Directory},
};

#[tokio::test]
#[ignore = "disposable local Redis and loopback HTTP only"]
async fn receipt_production_m10_actor_opt_in_publishes_and_stops() {
    let root = Directory::new();
    let mut c = config2(&root, std::env::var("FINAM_MD_TEST_REDIS_URL").unwrap());
    c.m10_receipts = true;
    policy(&c, json!([]));
    prepare_redis(&c).await;
    continuous::initialize(&c).await.unwrap();
    let fixture = Fixture::start().await;
    fixture.state.http_mode.store(4, Ordering::SeqCst);
    let i = ShadowInstrument::Imoexf;
    // Fixture calendar deliberately describes yesterday; restore its actual
    // accepted open Plan, rather than pretending today has a scheduled session.
    let grant = fixture.upstream.grant().await.unwrap();
    let cal = crate::m10::calendar::Calendar::admit(
        fixture.upstream.schedule(i, &grant.token).await.unwrap(),
        i,
        Utc::now().timestamp_millis(),
    )
    .unwrap();
    let plan = cal.plan(*cal.days.keys().next().unwrap()).unwrap().unwrap();
    let db = crate::m10::store::Store::new(
        Publisher::connect(&c.redis_url, &c.prefix(), i)
            .await
            .unwrap(),
        &c.prefix(),
        i,
    );
    db.append_session(&crate::m10::store::Session::Plan(plan.clone()))
        .await
        .unwrap();
    let runtime = continuous::Runtime::open(&c, continuous::instance_token(&c).unwrap())
        .await
        .unwrap();
    let j = Arc::new(Journal::continuous(c.run_id.clone(), i, runtime.clone()));
    let journal = j.clone();
    let (stop, rx) = watch::channel(false);
    let (_coverage, proof) = watch::channel(None);
    let task = tokio::spawn(crate::m10::run(
        Arc::new(c.clone()),
        fixture.upstream.clone(),
        i,
        j,
        proof,
        rx,
    ));
    tokio::time::timeout(Duration::from_secs(12), async {
        loop {
            if journal
                .fixture_lines()
                .iter()
                .any(|r| r["event"] == "EOD_ACCOUNTED")
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    stop.send(true).unwrap();
    task.await.unwrap().unwrap();
    runtime.finish(true, false).await.unwrap();
    let rows = journal.fixture_lines();
    assert!(rows.iter().any(|r| r["event"] == "RECEIPT_PERSISTED"));
    let mut conn = redis::Client::open(c.redis_url.as_str())
        .unwrap()
        .get_multiplexed_async_connection()
        .await
        .unwrap();
    let len: usize = redis::cmd("XLEN")
        .arg(format!("{}:imoexf:m10-receipts", c.prefix()))
        .query_async(&mut conn)
        .await
        .unwrap();
    assert_eq!(len, 3);
    let receipts: Vec<(String, Vec<String>)> = redis::cmd("XRANGE")
        .arg(format!("{}:imoexf:m10-receipts", c.prefix()))
        .arg("-")
        .arg("+")
        .query_async(&mut conn)
        .await
        .unwrap();
    for (_, fields) in receipts {
        let raw = &fields[3];
        let body: serde_json::Value = serde_json::from_str(raw).unwrap();
        assert_eq!(body["provenance"], "historical_catchup");
        assert!(body["producer_live_from_open_ms"].is_i64());
    }
    assert!(rows
        .iter()
        .filter(|r| r["event"] == "RECEIPT_PERSISTED")
        .all(|r| r["details"]["confirmed_at_ms"].as_i64().unwrap()
            <= r["details"]["receipt_acknowledged_at_ms"].as_i64().unwrap()));
    println!(
        "RECEIPT_ACTOR_PASS {}",
        json!({"canonical_slots":3,"receipts":len,"EOD":true,"STOP":true,"provider_calls":false})
    );
}
