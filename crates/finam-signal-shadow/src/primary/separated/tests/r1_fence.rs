use super::*;
#[test]
fn stalled_source_advance_log_never_holds_physical_gate_or_admits_next_callback() {
    with_fixture_clock(usd::T, || {
        let _scope = crate::timing::share_fixture_clock();
        let clock = crate::timing::shared_fixture_sample().unwrap();
        let d = Dir::new();
        let root = StopHandle::default();
        let mut group = usd::prepared()
            .into_separated(&d.0.join("fence"), root.clone())
            .unwrap();
        let mut owners = attach(&mut group, usd::T);
        feed(&mut owners, usd::T, 0);
        let mut ri = owners.remove(owners.iter().position(|o| o.i == Riz6).unwrap());
        let gate = ri.gate.clone();
        let (reached, receive) = std::sync::mpsc::channel();
        let (release, wait) = std::sync::mpsc::channel();
        let wait = Mutex::new(wait);
        *group.shared.log_probe.lock().unwrap() = Some(Arc::new(move |kind| {
            if kind == "md_source_advanced" {
                reached.send(()).unwrap();
                wait.lock().unwrap().recv().unwrap();
            }
        }));
        let work = std::thread::spawn(move || {
            crate::timing::with_shared_fixture_sample(clock, || {
                let result = ri.owner.tick();
                (ri, result)
            })
        });
        receive
            .recv_timeout(std::time::Duration::from_secs(3))
            .unwrap();
        let (done, latched) = std::sync::mpsc::channel();
        let fault = std::thread::spawn(move || {
            gate.fault(Failure {
                generation: 1,
                kind: Kind::Close,
                liveness: None,
            });
            done.send(()).unwrap();
        });
        let independent = latched
            .recv_timeout(std::time::Duration::from_secs(1))
            .is_ok();
        // Always release before asserting, even if the old broken fence is run.
        release.send(()).unwrap();
        fault.join().unwrap();
        let (ri, result) = work.join().unwrap();
        assert!(
            independent,
            "Close must latch before the stalled log is released"
        );
        assert!(matches!(result.unwrap(), Tick::Published { .. }));
        assert_eq!(ri.owner.processor().counters().committed, 1);
        let state = group.snapshot().unwrap();
        assert_eq!(state["models"]["revision"], 0);
        assert_eq!(
            group
                .shared
                .control
                .lock()
                .unwrap()
                .life
                .lane(Riz6)
                .unwrap()
                .cursors(),
            (1, 0)
        );
        assert!(matches!(
            group.consumer().step(Riz6).unwrap(),
            Progress::Paused
        ));
        assert!(!root.is_stopped());
    });
}
