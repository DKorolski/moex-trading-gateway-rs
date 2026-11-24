//! Same UTC timeline, two admitted groups and all three independent sources.
//! Declared generated prices, not retimestamped provider observations.
use super::*;

pub(super) async fn handshake(peer: &mut Peer) {
    peer.send(Message::Text(
        r#"{"type":"EVENT","eventInfo":{"event":"HANDSHAKE_SUCCESS"}}"#.into(),
    ))
    .await
    .unwrap();
    tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            match peer.next().await.unwrap().unwrap() {
                Message::Text(_) => break,
                Message::Ping(p) => peer.send(Message::Pong(p)).await.unwrap(),
                _ => (),
            }
        }
    })
    .await
    .unwrap();
}
pub(super) async fn replacement(clients: &Clients, i: ShadowInstrument) -> Peer {
    let (a, b) = tokio::io::duplex(512 * 1024);
    let client = WebSocketStream::from_raw_socket(a, Role::Client, None).await;
    clients
        .lock()
        .unwrap()
        .get_mut(&i)
        .unwrap()
        .push_back(client);
    WebSocketStream::from_raw_socket(b, Role::Server, None).await
}
fn imo_group(output: &Path, root: StopHandle) -> Separated {
    let mut f = crate::primary::calendar::tests::Fixture::historical_at(
        chrono::NaiveDate::from_ymd_opt(2026, 11, 2).unwrap(),
    );
    f.config.primary.delivery = crate::primary::DeliveryPolicy::ObservedBoWsHistoricalRecoveryV8;
    f.config.base.max_input_bytes = 8 * 1024 * 1024;
    let (mut plan, history, calendar) = crate::primary::models_entry::tests::inputs(&f);
    plan.stop = crate::primary::models_entry::StopMode::Bounded {
        stop_at_ms: usd::T + 12 * 600_000 + 5000,
    };
    let mut entry =
        crate::primary::entry::tests::plan(&f, crate::primary::entry::Startup::FreshSession);
    entry.account_id = "SYNTHETIC_ACCOUNT_ONLY".into();
    let model = serde_json::to_vec(&f.model).unwrap();
    let raw = serde_json::to_vec(&f.raw).unwrap();
    crate::primary::models_entry::prepare(
        f.config,
        entry,
        crate::primary::entry::Inputs {
            reference: &f.materials[0],
            mapping: &f.materials[1],
            seed_calendar: &f.materials[2],
            seed: &f.materials[3],
            model_day: &model,
            raw_calendar: &raw,
            prefix: None,
        },
        plan,
        &history,
        &calendar,
    )
    .unwrap()
    .into_separated(output, root)
    .unwrap()
}
fn model_lane(shared: &Shared, i: ShadowInstrument) -> Value {
    let export = shared.models.lock().unwrap().export().unwrap();
    json!({"states":export["states"].as_array().unwrap().iter()
        .filter(|s|s["arm"].as_str().unwrap().starts_with(&format!("{}/",i.symbol()))).collect::<Vec<_>>(),
        "inputs":export["inputs"].as_array().unwrap().iter().filter(|r|r["candle"]["instrument"]==i.symbol()).collect::<Vec<_>>(),
        "results":export["results"].as_array().unwrap().iter().filter(|r|r["arm"].as_str().unwrap().starts_with(&format!("{}/",i.symbol()))).collect::<Vec<_>>()})
}
#[test]
fn simultaneous_0825_closes_quiet_ri_preserves_eight_then_deadline_is_local_to_ri() {
    joint(false);
}
#[test]
fn account_fault_in_one_group_cancels_all_three_but_never_claims_eod() {
    joint(true);
}
fn joint(account_fault: bool) {
    with_fixture_clock(usd::T, || {
        let _scope = crate::timing::share_fixture_clock();
        let d = Dir::new();
        let root = StopHandle::default();
        let imo_path = d.0.join("imo");
        let usd_path = d.0.join("usd-ri");
        let imo = imo_group(&imo_path, root.clone());
        let usd = usd::prepared()
            .into_separated(&usd_path, root.clone())
            .unwrap();
        let imo_shared = imo.shared.clone();
        let usd_shared = usd.shared.clone();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let (clients, peers) = sockets([Imoexf, Usdrubf, Riz6].into_iter()).await;
            let usd_new = replacement(&clients, Usdrubf).await;
            let ri_new = replacement(&clients, Riz6).await;
            let mut peers = peers.into_iter().collect::<BTreeMap<_, _>>();
            let (send, mut recv) = mpsc::channel(16);
            let c = clients.clone();
            let s = send.clone();
            let a = imo.run_with(move |o| source(o, c.clone(), s.clone()));
            let b = usd.run_with(move |o| source(o, clients.clone(), send.clone()));
            let feed = async {
                for p in peers.values_mut() {
                    handshake(p).await;
                }
                let mut feedback = BTreeMap::new();
                for _ in 0..3 {
                    let (i, f) = recv.recv().await.unwrap();
                    feedback.insert(i, f);
                }
                for minute in 0..=85 {
                    let stamp = usd::T + minute * 60_000;
                    go(stamp + 100);
                    for (i, p) in &mut peers {
                        pong(p).await;
                        p.send(message(*i, stamp)).await.unwrap();
                        ack(feedback.get_mut(i).unwrap(), stamp + 100).await;
                    }
                    if minute > 0 && minute % 10 == 0 {
                        go(stamp + 1100);
                        for (i, p) in &mut peers {
                            p.send(message(*i, stamp)).await.unwrap();
                        }
                        until("all three model cursors", || {
                            imo_shared
                                .control
                                .lock()
                                .unwrap()
                                .life
                                .lane(Imoexf)
                                .unwrap()
                                .cursors()
                                .1
                                == minute as u64 / 10
                                && [Usdrubf, Riz6].iter().all(|i| {
                                    usd_shared
                                        .control
                                        .lock()
                                        .unwrap()
                                        .life
                                        .lane(*i)
                                        .unwrap()
                                        .cursors()
                                        .1
                                        == minute as u64 / 10
                                })
                        })
                        .await;
                    }
                }
                let before = model_lane(&usd_shared, Riz6);
                if account_fault {
                    usd_shared.source_error(Riz6, Error::Account);
                    return (crate::timing::run_fixture_clock(), before);
                }
                // Exact incident timing projection: both Close at 08:25:17.
                go(usd::T + 5_117_000);
                for i in [Usdrubf, Riz6] {
                    let mut old = peers.remove(&i).unwrap();
                    old.send(Message::Close(None)).await.unwrap();
                }
                go(usd::T + 5_118_000);
                let mut usd_new = usd_new;
                let mut ri_new = ri_new;
                tokio::join!(handshake(&mut usd_new), handshake(&mut ri_new));
                peers.insert(Usdrubf, usd_new);
                peers.insert(Riz6, ri_new);
                for _ in 0..2 {
                    let (i, f) = recv.recv().await.unwrap();
                    feedback.insert(i, f);
                }
                // USD has DATA; RI has only a live transport/quiet subscription.
                go(usd::T + 86 * 60_000 + 100);
                for i in [Imoexf, Usdrubf] {
                    let p = peers.get_mut(&i).unwrap();
                    pong(p).await;
                    p.send(message(i, usd::T + 86 * 60_000)).await.unwrap();
                    ack(feedback.get_mut(&i).unwrap(), now_ms()).await;
                }
                go(usd::T + 5_178_000); // 08:26:18: beyond the former 45s ceiling.
                pong(peers.get_mut(&Riz6).unwrap()).await;
                until("RI quiet subscription while USD recovered", || {
                    let c = usd_shared.control.lock().unwrap();
                    c.life.lane(Riz6).unwrap().source()
                        == lifecycle::SourceState::SubscribedDataUnproven
                        && c.life.lane(Usdrubf).unwrap().source() == lifecycle::SourceState::Ready
                })
                .await;
                {
                    let c = usd_shared.control.lock().unwrap();
                    let ri = c.life.lane(Riz6).unwrap();
                    assert_eq!(ri.model(), ModelState::PausedRecovery);
                    assert_eq!(ri.cursors(), (8, 8));
                }
                assert_eq!(
                    model_lane(&usd_shared, Riz6),
                    before,
                    "no reset or duplicate effect at 08:26"
                );
                assert!(!root.is_stopped());
                for minute in 87..=90 {
                    let stamp = usd::T + minute * 60_000;
                    go(stamp + 100);
                    for i in [Imoexf, Usdrubf] {
                        let p = peers.get_mut(&i).unwrap();
                        pong(p).await;
                        p.send(message(i, stamp)).await.unwrap();
                        ack(feedback.get_mut(&i).unwrap(), stamp + 100).await;
                    }
                }
                go(usd::T + 5_401_100);
                for i in [Imoexf, Usdrubf] {
                    peers
                        .get_mut(&i)
                        .unwrap()
                        .send(message(i, usd::T + 5_400_000))
                        .await
                        .unwrap();
                }
                until("healthy models process ninth M10", || {
                    imo_shared
                        .control
                        .lock()
                        .unwrap()
                        .life
                        .lane(Imoexf)
                        .unwrap()
                        .cursors()
                        .1
                        == 9
                        && usd_shared
                            .control
                            .lock()
                            .unwrap()
                            .life
                            .lane(Usdrubf)
                            .unwrap()
                            .cursors()
                            .1
                            == 9
                })
                .await;
                go(usd::T + 5_402_100);
                until(
                    "only RI model becomes incomplete at its own ninth delivery deadline",
                    || {
                        usd_shared
                            .control
                            .lock()
                            .unwrap()
                            .life
                            .lane(Riz6)
                            .unwrap()
                            .model()
                            == ModelState::Incomplete
                    },
                )
                .await;
                assert_eq!(
                    model_lane(&usd_shared, Riz6),
                    before,
                    "expired model cannot receive late LIVE or duplicate callback"
                );
                assert!(!root.is_stopped());
                let clock = crate::timing::run_fixture_clock();
                root.stop();
                (clock, before)
            };
            let (a, b, (_clock, before)) = tokio::join!(a, b, feed);
            for (finished, path, expected) in [
                (a, &imo_path, if account_fault { 8 } else { 9 }),
                (b, &usd_path, if account_fault { 8 } else { 9 }),
            ] {
                let finished = finished.unwrap();
                assert!(
                    finished.source_tasks_joined
                        && finished.model_worker_joined
                        && finished.artifact_writer_joined,
                    "{finished:?}"
                );
                let read = reader::inspect(path, &finished.completion.unwrap()).unwrap();
                assert_eq!(read["full_session_qualified"], false);
                for lane in read["lanes"].as_array().unwrap() {
                    let ri = lane["instrument"] == serde_json::to_value(Riz6).unwrap();
                    assert_eq!(lane["consumer_slots"], if ri { 8 } else { expected });
                    assert_eq!(lane["md_eod_complete"], false);
                }
            }
            assert_eq!(model_lane(&usd_shared, Riz6), before);
        });
    });
}
