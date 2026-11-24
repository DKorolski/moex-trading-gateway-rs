//! Assigned attempt generations and successfully bound subscriptions differ.
use super::*;
#[derive(Default)]
pub(super) struct Lineage {
    bound: u64,
    episode: u64,
    base: u64,
    attempt: u64,
    assigned: u64,
    failed: bool,
    retryable: bool,
    subscribed: bool,
    ready: bool,
    reuse_allocated: bool,
}
impl Lineage {
    pub fn final_generation(&self, a: &Value) -> bool {
        let Some(g) = a["generation"].as_u64() else {
            return false;
        };
        if g > 0
            && g <= self.assigned
            && (a["episode"] != self.episode
                || (g == self.assigned && a["attempt"] == self.attempt))
        {
            return true;
        }
        // Allocation cancelled during backoff can precede PrepareAttempt.
        // It is terminal/unbound and grants no skipped successful SUBSCRIBE.
        let Some(next) = self.attempt.checked_add(1) else {
            return false;
        };
        a["episode"] == self.episode
            && a["attempt"].as_u64() == Some(next)
            && self.base.checked_add(next) == Some(g)
            && a["stage"] == "Failed"
            && !a["terminal"].is_null()
            && a["transport_unresolved"] == true
            && a["canonical_unresolved"] == true
    }
    pub fn bound(&self) -> u64 {
        self.bound
    }
    pub fn event(&mut self, e: &Value) -> anyhow::Result<()> {
        let number = |v: &Value, k: &str| v[k].as_u64().with_context(|| format!("attempt {k}"));
        match e["event"].as_str().unwrap_or("") {
            "primary_recovery_episode_started" => {
                let a = &e["audit"];
                ensure!(self.episode == 0 || self.ready, "unclosed previous episode");
                let base = if self.assigned == 0 { 1 } else { self.assigned };
                ensure!(
                    a["episode"] == self.episode.checked_add(1).context("episode overflow")?
                        && a["attempt"] == 0
                        && a["generation"] == base
                        && a["original"]["generation"] == base,
                    "episode original assigned generation"
                );
                self.episode += 1;
                self.base = base;
                self.attempt = 0;
                self.failed = false;
                self.subscribed = false;
                self.ready = false;
                self.retryable = false;
                self.reuse_allocated = false;
            }
            "primary_recovery_attempt_prepared" => {
                ensure!(
                    self.episode > 0 && (self.attempt == 0 || (self.failed && self.retryable)),
                    "attempt without failed predecessor"
                );
                let next = self.attempt.checked_add(1).context("attempt overflow")?;
                let g = self.base.checked_add(next).context("generation overflow")?;
                ensure!(
                    e["episode"] == self.episode
                        && e["attempt"] == next
                        && e["generation"] == g
                        && (self.assigned == 0 || g > self.assigned),
                    "exact prepared attempt lineage"
                );
                self.attempt = next;
                self.assigned = g;
                self.reuse_allocated = false;
                self.failed = false;
                self.subscribed = false;
            }
            "primary_subscription_sent" => {
                let g = number(e, "generation")?;
                if self.episode == 0 {
                    ensure!(
                        self.bound == 0 && self.assigned == 0 && g == 1,
                        "initial subscription generation"
                    );
                    self.assigned = 1;
                } else {
                    ensure!(
                        self.attempt > 0 && !self.failed && !self.subscribed && g == self.assigned,
                        "subscription without exact live attempt"
                    );
                }
                ensure!(g > self.bound, "subscription reuse/rollback");
                self.bound = g;
                self.subscribed = true;
            }
            "primary_recovery_attempt_failed" => {
                let a = &e["audit"];
                ensure!(
                    self.episode > 0
                        && self.attempt > 0
                        && !self.failed
                        && !self.ready
                        && a["episode"] == self.episode
                        && a["attempt"] == self.attempt
                        && a["generation"] == self.assigned
                        && a["original"]["generation"] == self.base
                        && a["stage"] == "Failed"
                        && !a["last_error"].is_null(),
                    "failed attempt lineage"
                );
                self.failed = true;
                self.retryable = a["terminal"].is_null() && retryable(&a["last_error"]);
            }
            "md_recovery_transport_reuse_allocated" => {
                let a = &e["audit"];
                ensure!(
                    self.episode > 0
                        && self.attempt == 0
                        && self.bound == self.base
                        && a["episode"] == self.episode
                        && a["attempt"] == 1
                        && a["generation"] == self.bound
                        && a["original"]["kind"] == json!({"Source":"Continuity"})
                        && a["stage"] == "Resync"
                        && a["transport_unresolved"] == true
                        && a["canonical_unresolved"] == true
                        && a["terminal"].is_null(),
                    "exact bound reuse allocation"
                );
                self.attempt = 1;
                self.assigned = self.bound;
                self.reuse_allocated = true;
            }
            "md_recovery_transport_reused" => {
                let a = &e["audit"];
                ensure!(
                    self.reuse_allocated
                        && self.attempt == 1
                        && self.assigned == self.bound
                        && !self.subscribed
                        && !self.failed
                        && a["episode"] == self.episode
                        && a["attempt"] == self.attempt
                        && a["generation"] == self.bound
                        && a["original"]["kind"] == json!({"Source":"Continuity"})
                        && a["stage"] == "TransportReady"
                        && a["transport_unresolved"] == false
                        && a["terminal"].is_null(),
                    "exact reused bound attempt"
                );
                self.subscribed = true;
            }
            "primary_recovery_episode_ready" => {
                let a = &e["audit"];
                ensure!(
                    self.episode > 0
                        && self.subscribed
                        && !self.failed
                        && !self.ready
                        && a["episode"] == self.episode
                        && a["attempt"] == self.attempt
                        && a["generation"] == self.bound
                        && a["stage"] == "Ready"
                        && a["transport_unresolved"] == false
                        && a["canonical_unresolved"] == false
                        && a["terminal"].is_null(),
                    "Ready without successful bound attempt"
                );
                self.ready = true;
            }
            _ => (),
        }
        Ok(())
    }
}
fn retryable(e: &Value) -> bool {
    if e == &json!("NoFreshData")
        || e == &json!({"Auth":"Unavailable"})
        || e == &json!({"Rest":"Unavailable"})
        || e == &json!({"Rest":"Timeout"})
    {
        return true;
    }
    ["Connect", "Read", "Eof", "Close", "Send"]
        .iter()
        .any(|k| e == &json!({"Transport":k}))
        || [
            "Pong",
            "TransportIdle",
            "BarsDataSilence",
            "HeartbeatSend",
            "ServerPongFlush",
        ]
        .iter()
        .any(|k| e == &json!({"Transport":{"Liveness":k}}))
        || e == &json!({"Transport":{"Auth":"Unavailable"}})
        || e == &json!({"Transport":{"Source":"Continuity"}})
}
#[cfg(test)]
mod tests {
    use super::*;
    fn trace(error: Value) -> Vec<Value> {
        vec![
            json!({"event":"primary_subscription_sent","generation":1}),
            json!({"event":"primary_recovery_episode_started","audit":{"episode":1,"attempt":0,
                "generation":1,"original":{"generation":1}}}),
            json!({"event":"primary_recovery_attempt_prepared","episode":1,"attempt":1,"generation":2}),
            json!({"event":"primary_recovery_attempt_failed","audit":{"episode":1,"attempt":1,"generation":2,
                "original":{"generation":1},"stage":"Failed","last_error":error,"terminal":null}}),
            json!({"event":"primary_recovery_attempt_prepared","episode":1,"attempt":2,"generation":3}),
            json!({"event":"primary_subscription_sent","generation":3}),
        ]
    }
    #[test]
    fn skipped_unbound_attempt_has_exact_failure_proof_not_merely_increasing_generation() {
        for error in [
            json!({"Auth":"Unavailable"}),
            json!({"Transport":"Connect"}),
        ] {
            let events = trace(error);
            let mut l = Lineage::default();
            for e in &events {
                l.event(e).unwrap();
            }
            assert_eq!(l.bound(), 3);
            for omit in [2, 3, 4] {
                let mut l = Lineage::default();
                assert!(events
                    .iter()
                    .enumerate()
                    .filter(|(n, _)| *n != omit)
                    .try_for_each(|(_, e)| l.event(e))
                    .is_err());
            }
            for reuse in [1, 2, 4] {
                let mut changed = events.clone();
                changed[5]["generation"] = json!(reuse);
                let mut l = Lineage::default();
                assert!(changed.iter().try_for_each(|e| l.event(e)).is_err());
            }
        }
        let mut l = Lineage::default();
        assert!(
            trace(json!("Binding"))
                .iter()
                .try_for_each(|e| l.event(e))
                .is_err(),
            "fatal failure cannot grant retry"
        );
    }
    #[test]
    fn reused_current_transport_is_explicit_and_does_not_invent_a_subscription() {
        let mut l = Lineage::default();
        l.event(&json!({"event":"primary_subscription_sent","generation":1}))
            .unwrap();
        l.event(&json!({"event":"primary_recovery_episode_started","audit":{
            "episode":1,"attempt":0,"generation":1,"original":{"generation":1}}}))
            .unwrap();
        l.event(&json!({"event":"md_recovery_transport_reuse_allocated","audit":{"episode":1,"attempt":1,
            "generation":1,"original":{"kind":{"Source":"Continuity"}},"stage":"Resync",
            "transport_unresolved":true,"canonical_unresolved":true,"terminal":null}})).unwrap();
        l.event(
            &json!({"event":"md_recovery_transport_reused","audit":{"episode":1,"attempt":1,
            "generation":1,"original":{"kind":{"Source":"Continuity"}},"stage":"TransportReady",
            "transport_unresolved":false,"terminal":null}}),
        )
        .unwrap();
        l.event(&json!({"event":"primary_recovery_episode_ready","audit":{"episode":1,"attempt":1,"generation":1,
            "stage":"Ready","transport_unresolved":false,"canonical_unresolved":false,"terminal":null}})).unwrap();
        assert_eq!(l.bound(), 1);
        assert!(l
            .event(&json!({"event":"primary_subscription_sent","generation":1}))
            .is_err());
    }
    #[test]
    fn allocated_reuse_can_stop_without_materializing_transport_or_ready_but_never_jump() {
        let mut l = Lineage::default();
        l.event(&json!({"event":"primary_subscription_sent","generation":1}))
            .unwrap();
        l.event(&json!({"event":"primary_recovery_episode_started","audit":{
            "episode":1,"attempt":0,"generation":1,"original":{"generation":1}}}))
            .unwrap();
        let stop = json!({"episode":1,"attempt":1,"generation":1,"stage":"Failed",
            "terminal":"Stopped","transport_unresolved":true,"canonical_unresolved":true});
        assert!(
            !l.final_generation(&stop),
            "unproven same-generation attempt refused"
        );
        l.event(&json!({"event":"md_recovery_transport_reuse_allocated","audit":{"episode":1,"attempt":1,
            "generation":1,"original":{"kind":{"Source":"Continuity"}},"stage":"Resync",
            "transport_unresolved":true,"canonical_unresolved":true,"terminal":null}})).unwrap();
        assert!(l.final_generation(&stop));
        let mut forged = stop.clone();
        forged["generation"] = json!(7);
        assert!(!l.final_generation(&forged));
        let mut forged = stop;
        forged["attempt"] = json!(7);
        assert!(!l.final_generation(&forged));
        assert!(l
            .event(
                &json!({"event":"primary_recovery_episode_ready","audit":{"episode":1,
            "attempt":1,"generation":1,"stage":"Ready","transport_unresolved":false,
            "canonical_unresolved":false,"terminal":null}})
            )
            .is_err());
    }
}
