//! Deadline for unresolved finite recovery commands, not a DATA-silence timer.
use crate::{Error, Result};
use std::{future::Future, time::Duration};
use tokio::{sync::watch, time::Instant};
#[derive(Clone)]
pub(crate) struct Recovery {
    deadline: watch::Sender<Budget>,
}
#[derive(Clone, Copy, Default)]
struct Budget {
    sequence: u64,
    verified_through: i64,
    at: Option<Instant>,
    /// Remaining ACTIVE gap time; external availability waiting does not spend it.
    paused: Option<Duration>,
}
impl Default for Recovery {
    fn default() -> Self {
        Self {
            deadline: watch::channel(Budget::default()).0,
        }
    }
}
impl Recovery {
    pub fn progressed(&self) {
        self.deadline.send_modify(|b| {
            b.at = None;
            b.paused = None;
        });
    }
    /// A replay of an already verified range is not new progress. This cursor
    /// is task-local and never changes the canonical Redis frontier.
    pub fn resolved_through(&self, end: i64) {
        self.deadline.send_modify(|b| {
            if end > b.verified_through {
                b.verified_through = end;
                b.at = None;
                b.paused = None;
            }
        });
    }
    #[cfg(test)]
    pub(crate) fn fixture_paused(left: Duration) -> Self {
        Self {
            deadline: watch::channel(Budget {
                sequence: 1,
                paused: Some(left),
                ..Default::default()
            })
            .0,
        }
    }
    /// Do not clear an unresolved episode or grant another 600s on reconnect.
    pub fn wait_availability(&self) -> Result<()> {
        let mut exhausted = false;
        self.deadline.send_modify(|b| {
            if let Some(at) = b.at.take() {
                exhausted = Instant::now() >= at;
                b.paused = Some(at.saturating_duration_since(Instant::now()));
            }
        });
        if exhausted {
            Err(Error::RecoveryExhausted)
        } else {
            Ok(())
        }
    }
    pub fn resumed(&self) {
        self.deadline.send_modify(|b| {
            if let Some(left) = b.paused.take() {
                b.at = Some(Instant::now() + left);
            }
        });
    }
    pub fn remaining_ms(&self) -> Option<u64> {
        let b = *self.deadline.borrow();
        b.paused
            .or_else(|| b.at.map(|at| at.saturating_duration_since(Instant::now())))
            .map(|d| d.as_millis() as u64)
    }
    pub fn check(&self) -> Result<()> {
        if self
            .deadline
            .borrow()
            .at
            .is_some_and(|at| Instant::now() >= at)
        {
            Err(Error::RecoveryExhausted)
        } else {
            Ok(())
        }
    }
    /// Boundary from a usable response/proof to active admission/readback work.
    pub fn usable(&self) -> Result<()> {
        self.resumed();
        self.check()
    }
    pub fn episode(&self) -> Option<u64> {
        let b = *self.deadline.borrow();
        (b.at.is_some() || b.paused.is_some()).then_some(b.sequence)
    }
    pub fn failed(&self) -> Result<()> {
        self.resumed();
        self.deadline.send_if_modified(|b| {
            if b.at.is_none() {
                b.sequence = b.sequence.saturating_add(1);
                b.at = Some(Instant::now() + Duration::from_secs(600));
                true
            } else {
                false
            }
        });
        if self
            .deadline
            .borrow()
            .at
            .is_some_and(|at| Instant::now() >= at)
        {
            return Err(Error::RecoveryExhausted);
        }
        Ok(())
    }
    pub fn cap(&self, delay: Duration) -> Duration {
        let delay = delay.min(Duration::from_secs(30));
        self.deadline.borrow().at.map_or(delay, |at| {
            delay.min(at.saturating_duration_since(Instant::now()))
        })
    }
    pub async fn limit<T>(&self, work: impl Future<Output = Result<T>>) -> Result<T> {
        tokio::pin!(work);
        let mut rx = self.deadline.subscribe();
        loop {
            let at = rx.borrow_and_update().at;
            if at.is_some_and(|at| Instant::now() >= at) {
                return Err(Error::RecoveryExhausted);
            }
            let expire = async {
                match at {
                    Some(at) => tokio::time::sleep_until(at).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {biased;_=expire=>{
                if self.deadline.borrow().at.is_some_and(|at|Instant::now()>=at){return Err(Error::RecoveryExhausted)}
            },_=rx.changed()=>{},r=&mut work=>return r}
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test(start_paused = true)]
    async fn repeated_verified_range_cannot_forgive_an_unresolved_episode_but_new_range_can() {
        let r = Recovery::default();
        r.resolved_through(60000);
        r.failed().unwrap();
        let episode = r.episode();
        tokio::time::advance(Duration::from_secs(599)).await;
        r.resolved_through(60000);
        assert_eq!(r.remaining_ms(), Some(1000));
        assert_eq!(r.episode(), episode);
        r.resolved_through(120000);
        assert_eq!(r.episode(), None);
        r.failed().unwrap();
        assert_eq!(r.remaining_ms(), Some(600000));
        assert_ne!(r.episode(), episode);
    }
    #[tokio::test(start_paused = true)]
    async fn usable_boundary_restores_the_original_remainder_before_work_and_stop() {
        let r = Recovery::fixture_paused(Duration::from_secs(1));
        tokio::time::advance(Duration::from_secs(10000)).await;
        r.usable().unwrap();
        assert_eq!(r.remaining_ms(), Some(1000));
        assert_eq!(
            r.limit(async {
                tokio::time::sleep(Duration::from_secs(2)).await;
                Ok(())
            })
            .await,
            Err(Error::RecoveryExhausted)
        );
    }
    #[tokio::test(start_paused = true)]
    async fn availability_pauses_but_never_refills_a_finite_gap_episode() {
        let r = Recovery::default();
        r.failed().unwrap();
        tokio::time::advance(Duration::from_secs(477)).await;
        r.wait_availability().unwrap();
        assert_eq!(r.remaining_ms(), Some(123000));
        tokio::time::advance(Duration::from_secs(86400)).await;
        r.wait_availability().unwrap();
        assert_eq!(r.remaining_ms(), Some(123000));
        r.failed().unwrap();
        tokio::time::advance(Duration::from_secs(122)).await;
        assert_eq!(r.cap(Duration::from_secs(30)), Duration::from_secs(1));
        r.wait_availability().unwrap();
        tokio::time::advance(Duration::from_secs(700)).await;
        r.resumed();
        tokio::time::advance(Duration::from_secs(1)).await;
        assert_eq!(
            r.limit(async { Ok(()) }).await,
            Err(Error::RecoveryExhausted)
        );
    }
    #[tokio::test(start_paused = true)]
    async fn availability_without_a_data_episode_does_not_create_a_new_deadline() {
        let r = Recovery::default();
        r.wait_availability().unwrap();
        tokio::time::advance(Duration::from_secs(1200)).await;
        assert_eq!(r.remaining_ms(), None);
        r.resumed();
        assert_eq!(r.remaining_ms(), None);
        r.failed().unwrap();
        assert_eq!(r.remaining_ms(), Some(600000));
    }
    #[tokio::test(start_paused = true)]
    async fn repeated_failure_cannot_leave_connect_or_resync_pending_past_budget() {
        for _ in 0..2 {
            let r = Recovery::default();
            r.failed().unwrap();
            tokio::time::advance(Duration::from_secs(599)).await;
            r.failed().unwrap();
            assert_eq!(r.cap(Duration::from_secs(36)), Duration::from_secs(1));
            let pending = r.limit(std::future::pending::<Result<()>>());
            assert_eq!(pending.await.err(), Some(Error::RecoveryExhausted));
            assert!(r.failed().is_err());
        }
    }
    #[tokio::test(start_paused = true)]
    async fn completed_commands_allow_quiet_observation_without_claiming_data_ready() {
        let r = Recovery::default();
        r.failed().unwrap();
        r.limit(async { Ok(()) }).await.unwrap(); // finite commands completed
        tokio::time::advance(Duration::from_secs(61)).await;
        r.progressed(); // physical stability, not a fabricated BARS/DATA capability
        tokio::time::advance(Duration::from_secs(700)).await;
        r.failed().unwrap();
        assert_eq!(r.cap(Duration::from_secs(36)), Duration::from_secs(30));
        tokio::time::advance(Duration::from_secs(600)).await;
        assert_eq!(
            r.limit(async { Ok(()) }).await.err(),
            Some(Error::RecoveryExhausted)
        );
    }
    #[tokio::test(start_paused = true)]
    async fn progress_before_timeout_cannot_expire_an_old_deadline() {
        let r = Recovery::default();
        r.failed().unwrap();
        let other = r.clone();
        let task =
            tokio::spawn(async move { other.limit(std::future::pending::<Result<()>>()).await });
        tokio::task::yield_now().await;
        tokio::time::advance(Duration::from_secs(599)).await;
        r.progressed();
        tokio::time::advance(Duration::from_secs(2)).await;
        tokio::task::yield_now().await;
        assert!(!task.is_finished());
        task.abort();
        let _ = task.await;
    }
}
