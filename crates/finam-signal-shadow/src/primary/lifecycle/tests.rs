use super::*;
use ShadowInstrument::{Imoexf, Riz6, Usdrubf};

fn at(ms: u64) -> Time {
    let t = chrono::DateTime::parse_from_rfc3339("2026-11-23T07:00:00+03:00")
        .unwrap()
        .timestamp_millis();
    Time {
        utc_ms: t + ms as i64,
        mono_ms: ms,
    }
}
fn lane(i: ShadowInstrument) -> Lane {
    let mut l = Lane::new(
        i,
        0,
        0,
        0,
        (1..=101).map(|n| at(n * 600_000 + 2_000).utc_ms).collect(),
        at(101 * 600_000 + 10_000).utc_ms,
        at(0),
    )
    .unwrap();
    l.subscribed(1, at(100)).unwrap();
    l
}
fn eight(i: ShadowInstrument) -> Lane {
    let mut l = lane(i);
    for slot in 1..=8 {
        let now = at(slot * 600_000 + 1_000);
        l.canonical_progress(1, slot, now).unwrap();
        l.model_progress(slot, now).unwrap();
    }
    l
}
#[test]
fn incident_082517_pong_without_data_does_not_end_model_at_082602() {
    // Exact clocks from the sealed incident, not a newly invented 45 s trace.
    // Prices and continuation after the old terminal remain synthetic tests.
    let trace: serde_json::Value = serde_json::from_str(include_str!(
        "../../../fixtures/recovery/usd-ri-20261123-clock.json"
    ))
    .unwrap();
    let stamp = |ms: i64| {
        at((ms - trace["session_open_ms"].as_i64().unwrap())
            .try_into()
            .unwrap())
    };
    let field = |v: &serde_json::Value, name: &str| stamp(v[name].as_i64().unwrap());
    let mut lanes = vec![eight(Imoexf)];
    for row in trace["sources"].as_array().unwrap() {
        let i = match row["instrument"].as_str().unwrap() {
            "usdrubf" => Usdrubf,
            "riz6" => Riz6,
            _ => panic!(),
        };
        let mut l = Lane::new(
            i,
            0,
            0,
            0,
            (1..=101).map(|n| at(n * 600_000 + 2_000).utc_ms).collect(),
            at(101 * 600_000 + 10_000).utc_ms,
            at(0),
        )
        .unwrap();
        l.subscribed(1, field(row, "initial_subscribe_ms")).unwrap();
        for slot in 1..=7 {
            l.canonical_progress(1, slot, at(slot * 600_000 + 1_000))
                .unwrap();
            l.model_progress(slot, at(slot * 600_000 + 1_100)).unwrap();
        }
        l.fault(Fault::Transport, field(row, "first_fault_ms"))
            .unwrap();
        l.subscribed(2, field(row, "first_resubscribe_ms")).unwrap();
        l.canonical_progress(2, 8, at(80 * 60_000 + 1_000)).unwrap();
        l.model_progress(8, at(80 * 60_000 + 1_100)).unwrap();
        l.fault(Fault::Transport, field(row, "second_fault_ms"))
            .unwrap();
        assert_eq!(row["provider_ack"], false);
        l.subscribed(3, field(row, "second_resubscribe_ms"))
            .unwrap();
        l.tick(field(row, "last_matched_pong_ms")).unwrap();
        lanes.push(l);
    }
    let mut s = Supervisor::new(lanes).unwrap();
    assert_eq!(
        trace["sources"][1]["last_live_data_ms"],
        serde_json::Value::Null
    );
    assert!(
        trace["old_terminal_at_ms"].as_i64().unwrap()
            < trace["required_close_ms"].as_i64().unwrap()
    );
    assert_eq!(
        trace["next_label_ms"].as_i64().unwrap() + 600_000,
        trace["required_close_ms"].as_i64().unwrap()
    );
    let ri = s.lane_mut(Riz6).unwrap();
    // A pong is transport evidence only: no fake DATA/canonical transition.
    ri.tick(field(&trace, "old_terminal_at_ms")).unwrap();
    assert_eq!(ri.source(), SourceState::SubscribedDataUnproven);
    assert_eq!(ri.model(), ModelState::PausedRecovery);
    assert_eq!(ri.cursors(), (8, 8));
    assert_eq!(s.lane(Usdrubf).unwrap().cursors(), (8, 8));
    assert_eq!(s.lane(Imoexf).unwrap().model(), ModelState::Ready);
    for i in [Imoexf, Usdrubf, Riz6] {
        let l = s.lane_mut(i).unwrap();
        let close = trace["required_close_ms"].as_i64().unwrap();
        let ninth = trace["source_commits"].as_u64().unwrap() + 1;
        l.canonical_progress(if i == Imoexf { 1 } else { 3 }, ninth, stamp(close + 1_000))
            .unwrap();
        l.model_progress(ninth, stamp(close + 1_100)).unwrap();
        assert_eq!(l.cursors(), (9, 9));
        assert_eq!(l.model(), ModelState::Ready);
    }
}
#[test]
fn model_deadline_is_local_and_late_history_never_revives_live_session() {
    let mut s = Supervisor::new(vec![eight(Usdrubf), eight(Riz6)]).unwrap();
    s.fault(Riz6, Fault::Transport, at(85 * 60_000)).unwrap();
    let ri = s.lane_mut(Riz6).unwrap();
    ri.subscribed(2, at(85 * 60_000 + 1_000)).unwrap();
    ri.tick(at(90 * 60_000 + 2_000)).unwrap();
    assert_eq!(ri.model(), ModelState::Incomplete);
    assert_eq!(ri.source(), SourceState::SubscribedDataUnproven);
    ri.canonical_progress(2, 9, at(90 * 60_000 + 30_000))
        .unwrap();
    assert_eq!(ri.source(), SourceState::Ready);
    assert_eq!(
        ri.model_progress(9, at(90 * 60_000 + 30_001)),
        Err(Error::ModelDeadline)
    );
    assert_eq!(ri.cursors(), (9, 8));
    let usd = s.lane_mut(Usdrubf).unwrap();
    usd.canonical_progress(1, 9, at(90 * 60_000 + 1_000))
        .unwrap();
    usd.model_progress(9, at(90 * 60_000 + 1_100)).unwrap();
    assert_eq!(usd.cursors(), (9, 9));
}
#[test]
fn durable_ack_reconciliation_is_idempotent_and_never_revives_terminal_model() {
    let mut ri = eight(Riz6);
    ri.canonical_progress(1, 9, at(90 * 60_000 + 1_000))
        .unwrap();
    ri.reconcile_ack(9, at(90 * 60_000 + 2_001), false).unwrap();
    assert_eq!(ri.cursors(), (9, 9));
    assert_eq!(ri.model(), ModelState::Incomplete);
    ri.reconcile_ack(9, at(90 * 60_000 + 2_002), true).unwrap();
    assert_eq!(ri.cursors(), (9, 9));
    assert_eq!(
        ri.model(),
        ModelState::Incomplete,
        "replayed projection cannot upgrade terminal ACK"
    );
}
#[test]
fn more_than_three_successful_reconnects_have_no_lifetime_limit() {
    let mut l = lane(Imoexf);
    for slot in 1..=12 {
        let close = slot * 600_000;
        l.fault(Fault::Transport, at(close - 50_000)).unwrap();
        l.subscribed(slot + 1, at(close - 49_000)).unwrap();
        l.canonical_progress(slot + 1, slot, at(close + 1_000))
            .unwrap();
        l.model_progress(slot, at(close + 1_100)).unwrap();
    }
    assert_eq!(l.cursors(), (12, 12));
    assert_eq!(l.model(), ModelState::Ready);
}
#[test]
fn quiet_subscription_does_not_spend_physical_outage_budget() {
    let mut l = lane(Riz6);
    l.tick(at(1_200_001)).unwrap();
    assert_eq!(l.source(), SourceState::SubscribedDataUnproven);
    assert_eq!(l.model(), ModelState::Incomplete);
    l.fault(Fault::Transport, at(1_200_002)).unwrap();
    l.subscribed(2, at(1_201_002)).unwrap();
    assert_eq!(l.recovery_spent_ms, 1_100);
}
#[test]
fn physical_outage_is_bounded_by_monotonic_600_seconds() {
    let mut l = lane(Riz6);
    l.fault(Fault::Transport, at(1_000)).unwrap();
    l.tick(at(600_899)).unwrap(); // Initial connect also spent 100 ms.
    assert_eq!(l.tick(at(600_900)), Err(Error::RecoveryCeiling));
    assert_eq!(l.source(), SourceState::Held);
    assert!(l.subscribed(2, at(600_901)).is_err());
}
#[test]
fn flapping_without_durable_progress_does_not_get_new_full_budget() {
    let mut l = lane(Riz6);
    for generation in 2..=4 {
        let start = (generation - 2) * 200_000 + 1_000;
        l.fault(Fault::Transport, at(start)).unwrap();
        l.subscribed(generation, at(start + 150_000)).unwrap();
    }
    l.fault(Fault::Transport, at(601_000)).unwrap();
    assert_eq!(l.tick(at(750_900)), Err(Error::RecoveryCeiling));
}
#[test]
fn backoff_is_capped_jittered_and_never_overflows() {
    for (attempt, base) in [1_000, 2_000, 4_000, 8_000, 16_000, 30_000]
        .into_iter()
        .enumerate()
    {
        assert_eq!(retry_delay_ms(attempt as u64, 200), base);
        for entropy in 0..=400 {
            let d = retry_delay_ms(attempt as u64, entropy);
            assert!(d >= base * 8 / 10 && d <= (base * 12 / 10).min(30_000));
        }
    }
    assert!(retry_delay_ms(u64::MAX, u64::MAX) <= 30_000);
}
#[test]
fn flapping_retry_ordinal_is_reset_by_progress_not_subscribe() {
    let mut l = lane(Riz6);
    l.fault(Fault::Transport, at(1_000)).unwrap();
    assert_eq!(l.retry_delay(at(1_000), 200).unwrap(), 1_000);
    l.subscribed(2, at(2_000)).unwrap();
    l.fault(Fault::Transport, at(3_000)).unwrap();
    assert_eq!(l.retry_delay(at(3_000), 200).unwrap(), 2_000);
    l.subscribed(3, at(4_000)).unwrap();
    l.canonical_progress(3, 1, at(601_000)).unwrap();
    l.fault(Fault::Transport, at(602_000)).unwrap();
    assert_eq!(l.retry_delay(at(602_000), 200).unwrap(), 1_000);
}
#[test]
fn source_and_model_faults_are_local_but_writer_identity_faults_fan_out() {
    for f in [
        Fault::Model,
        Fault::SourceIntegrity,
        Fault::Transport,
        Fault::AuthExpiredOrUnavailable,
    ] {
        let mut s = Supervisor::new(vec![eight(Imoexf), eight(Usdrubf), eight(Riz6)]).unwrap();
        assert_eq!(s.fault(Riz6, f, at(85 * 60_000)), Ok(Scope::Instrument));
        for i in [Imoexf, Usdrubf] {
            assert_eq!(s.lane(i).unwrap().model(), ModelState::Ready);
            assert_eq!(s.lane(i).unwrap().source(), SourceState::Ready);
        }
    }
    for f in [Fault::SharedWriterIntegrity, Fault::AccountIdentity] {
        let mut s = Supervisor::new(vec![eight(Usdrubf), eight(Riz6)]).unwrap();
        assert_eq!(s.fault(Riz6, f, at(85 * 60_000)), Ok(Scope::Group));
        for i in [Usdrubf, Riz6] {
            assert_eq!(s.lane(i).unwrap().source(), SourceState::Stopped);
        }
    }
}
#[test]
fn wrong_generation_prefix_gap_and_duplicate_cannot_restore_readiness() {
    let mut l = eight(Riz6);
    l.fault(Fault::Transport, at(85 * 60_000)).unwrap();
    l.subscribed(2, at(85 * 60_000 + 1_000)).unwrap();
    for (generation, slot) in [(1, 9), (2, 8), (2, 10)] {
        assert_eq!(
            l.canonical_progress(generation, slot, at(90 * 60_000 + 1_000)),
            Err(Error::Binding)
        );
    }
    assert_eq!(l.cursors(), (8, 8));
    assert_eq!(l.model(), ModelState::PausedRecovery);
}
#[test]
fn stop_and_eod_during_recovery_do_not_wait_for_outage_ceiling() {
    let mut l = eight(Riz6);
    l.fault(Fault::Transport, at(85 * 60_000)).unwrap();
    l.stop();
    assert!(l.subscribed(2, at(85 * 60_000 + 1_000)).is_err());
    assert_eq!(l.model(), ModelState::Stopped);
    let mut l = eight(Riz6);
    l.fault(Fault::Transport, at(85 * 60_000)).unwrap();
    l.tick(at(101 * 600_000 + 10_000)).unwrap();
    assert_eq!(l.source(), SourceState::Stopped);
    assert_eq!(l.model(), ModelState::Incomplete);
}
#[test]
fn clock_discontinuity_fans_out_and_cannot_reset_deadlines() {
    let mut s = Supervisor::new(vec![eight(Usdrubf), eight(Riz6)]).unwrap();
    let mut bad = at(85 * 60_000);
    bad.utc_ms += 101;
    assert_eq!(s.fault(Riz6, Fault::Transport, bad), Err(Error::Clock));
    assert_eq!(s.lane(Usdrubf).unwrap().source(), SourceState::Stopped);
}
#[test]
fn shared_corruption_stops_group_even_if_local_recovery_already_exhausted() {
    let mut s = Supervisor::new(vec![eight(Usdrubf), eight(Riz6)]).unwrap();
    s.fault(Riz6, Fault::Transport, at(85 * 60_000)).unwrap();
    assert_eq!(
        s.fault(Riz6, Fault::SharedWriterIntegrity, at(96 * 60_000)),
        Ok(Scope::Group)
    );
    assert_eq!(s.lane(Usdrubf).unwrap().source(), SourceState::Stopped);
    assert_eq!(s.lane(Riz6).unwrap().source(), SourceState::Stopped);
}
#[test]
fn small_clock_steps_cannot_accumulate_an_unbounded_deadline_shift() {
    let mut l = lane(Riz6);
    for (ms, shift) in [(1_000, 50), (2_000, 100)] {
        let mut now = at(ms);
        now.utc_ms += shift;
        l.tick(now).unwrap();
    }
    let mut now = at(3_000);
    now.utc_ms += 150;
    assert_eq!(l.tick(now), Err(Error::Clock));
}
#[test]
fn historical_append_does_not_prove_live_subscription_or_resume_model() {
    let mut l = eight(Riz6);
    l.fault(Fault::Transport, at(85 * 60_000)).unwrap();
    l.subscribed(2, at(85 * 60_000 + 1_000)).unwrap();
    l.canonical_history_progress(2, 9, at(90 * 60_000 + 1_000))
        .unwrap();
    assert_eq!(l.source(), SourceState::SubscribedDataUnproven);
    assert_eq!(l.model(), ModelState::PausedRecovery);
    assert_eq!(l.cursors(), (9, 8));
    assert_eq!(
        l.model_progress(9, at(90 * 60_000 + 1_100)),
        Err(Error::Binding)
    );
}
#[test]
fn data_only_pause_is_not_a_physical_outage_or_new_generation() {
    let mut l = eight(Riz6);
    l.data_unproven(at(85 * 60_000)).unwrap();
    l.tick(at(96 * 60_000)).unwrap();
    assert_eq!(l.source(), SourceState::SubscribedDataUnproven);
    assert_eq!(l.generation(), 1);
    assert_eq!(l.model(), ModelState::Incomplete);
}
#[test]
fn model_failure_after_source_stop_is_incomplete_without_source_resurrection() {
    let mut l = eight(Riz6);
    l.stop();
    l.model_incomplete(at(85 * 60_000)).unwrap();
    assert_eq!(l.source(), SourceState::Stopped);
    assert_eq!(l.model(), ModelState::Incomplete);
    assert_eq!(l.cursors(), (8, 8));
}
#[test]
fn model_cursor_never_advances_from_subscribe_or_unproven_prefix() {
    let mut l = lane(Usdrubf);
    assert_eq!(l.model_progress(1, at(601_000)), Err(Error::Binding));
    assert_eq!(l.cursors(), (0, 0));
    l.canonical_progress(1, 1, at(601_100)).unwrap();
    l.model_progress(1, at(601_200)).unwrap();
    assert_eq!(l.model_progress(1, at(601_300)), Err(Error::Binding));
    assert_eq!(l.cursors(), (1, 1));
}

#[test]
fn checked_existing_prefix_resumes_without_append_but_does_not_reset_flapping_budget() {
    let mut l = eight(Riz6);
    l.fault(Fault::Transport, at(85 * 60_000)).unwrap();
    assert_eq!(
        l.physical_remaining_ms(at(85 * 60_000 + 1_000)).unwrap(),
        Some(599_000)
    );
    l.subscribed(2, at(85 * 60_000 + 2_000)).unwrap();
    assert_eq!(l.physical_remaining_ms(at(86 * 60_000)).unwrap(), None);
    assert_eq!(
        l.prefix_revalidated(1, 8, at(86 * 60_000)),
        Err(Error::Binding)
    );
    assert_eq!(
        l.prefix_revalidated(2, 9, at(86 * 60_000)),
        Err(Error::Binding)
    );
    l.prefix_revalidated(2, 8, at(86 * 60_000)).unwrap();
    assert_eq!(l.source(), SourceState::Ready);
    assert_eq!(l.model(), ModelState::Ready);
    assert_eq!(l.cursors(), (8, 8));
    l.fault(Fault::Transport, at(87 * 60_000)).unwrap();
    assert_eq!(
        l.physical_remaining_ms(at(87 * 60_000)).unwrap(),
        Some(598_000)
    );
}

#[test]
fn checked_prefix_never_resurrects_an_expired_model_or_a_terminal_source() {
    let mut l = eight(Riz6);
    l.fault(Fault::Transport, at(85 * 60_000)).unwrap();
    l.subscribed(2, at(85 * 60_000 + 1_000)).unwrap();
    l.prefix_revalidated(2, 8, at(91 * 60_000)).unwrap();
    assert_eq!(l.source(), SourceState::Ready);
    assert_eq!(l.model(), ModelState::Incomplete);
    assert_eq!(l.cursors(), (8, 8));
    l.stop();
    assert_eq!(
        l.prefix_revalidated(2, 8, at(92 * 60_000)),
        Err(Error::Binding)
    );
}
