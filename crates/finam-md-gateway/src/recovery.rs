//! Deadline for unresolved finite recovery commands, not a DATA-silence timer.
use crate::{Error, Result};
use std::{future::Future, time::Duration};
use tokio::{sync::watch, time::Instant};
#[derive(Clone)]
pub(crate) struct Recovery {
    deadline: watch::Sender<Option<Instant>>,
}
impl Default for Recovery {
    fn default() -> Self {
        Self {
            deadline: watch::channel(None).0,
        }
    }
}
impl Recovery {
    pub fn progressed(&self) {
        self.deadline.send_replace(None);
    }
    pub fn failed(&self) -> Result<()> {
        self.deadline.send_if_modified(|at| {
            if at.is_none() {
                *at = Some(Instant::now() + Duration::from_secs(600));
                true
            } else {
                false
            }
        });
        if self
            .deadline
            .borrow()
            .is_some_and(|at| Instant::now() >= at)
        {
            return Err(Error::RecoveryExhausted);
        }
        Ok(())
    }
    pub fn cap(&self, delay: Duration) -> Duration {
        let delay = delay.min(Duration::from_secs(30));
        self.deadline.borrow().map_or(delay, |at| {
            delay.min(at.saturating_duration_since(Instant::now()))
        })
    }
    pub async fn limit<T>(&self, work: impl Future<Output = Result<T>>) -> Result<T> {
        tokio::pin!(work);
        let mut rx = self.deadline.subscribe();
        loop {
            let at = *rx.borrow_and_update();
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
                if self.deadline.borrow().is_some_and(|at|Instant::now()>=at){return Err(Error::RecoveryExhausted)}
            },_=rx.changed()=>{},r=&mut work=>return r}
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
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
