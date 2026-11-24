//! One bounded cooperative numerical worker. Never claim an aborted blocking
//! thread was joined; timeout leaves mutable stores unsealed.
use super::*;
use std::{
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};

#[derive(Debug)]
pub(super) struct Worker {
    halt: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<Result<()>>>,
}
impl Worker {
    pub fn start(shared: Arc<Shared>) -> Result<Self> {
        let ownership = shared
            .consumer_admission
            .try_lock()
            .map_err(|_| Error::Admission)?;
        shared
            .consumer_claimed
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .map_err(|_| Error::Admission)?;
        drop(ownership);
        let halt = Arc::new(AtomicBool::new(false));
        let stop = halt.clone();
        let failed = shared.clone();
        #[cfg(test)]
        let clock = crate::timing::shared_fixture_sample();
        let thread = thread::Builder::new()
            .name("finam-models".into())
            .spawn(move || {
                let work = || run(shared, stop);
                let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    #[cfg(test)]
                    if let Some(clock) = clock {
                        return crate::timing::with_shared_fixture_sample(clock, work);
                    }
                    work()
                }));
                match outcome {
                    Ok(r) => r,
                    Err(_) => {
                        failed.root.stop();
                        Err(Error::SharedStorage)
                    }
                }
            })
            .map_err(|_| Error::SharedStorage)?;
        Ok(Self {
            halt,
            thread: Some(thread),
        })
    }
    pub fn stop(&self) {
        self.halt.store(true, Ordering::SeqCst);
        if let Some(t) = &self.thread {
            t.thread().unpark();
        }
    }
    pub fn finished(&self) -> bool {
        self.thread.as_ref().is_some_and(|t| t.is_finished())
    }
    pub fn join(&mut self) -> Result<()> {
        if !self.finished() {
            return Err(Error::Stopped);
        }
        self.thread
            .take()
            .ok_or(Error::Stopped)?
            .join()
            .map_err(|_| Error::SharedStorage)?
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.stop();
    }
}
fn run(shared: Arc<Shared>, halt: Arc<AtomicBool>) -> Result<()> {
    let consumer = Consumer(shared.clone());
    let mut terminal = std::collections::BTreeSet::new();
    while !halt.load(Ordering::SeqCst) && !shared.root.is_stopped() {
        let mut progress = false;
        for i in shared.bindings.keys().copied() {
            if halt.load(Ordering::SeqCst) || shared.root.is_stopped() {
                break;
            }
            if terminal.contains(&i) {
                continue;
            }
            let result = consumer.step_owned(i);
            let error = result.as_ref().err().copied();
            match result {
                Ok(Progress::Committed { .. }) => progress = true,
                Ok(Progress::Incomplete | Progress::Complete)
                | Err(Error::Model | Error::ModelDeadline | Error::Continuity | Error::Stopped) => {
                    terminal.insert(i);
                    let state = shared
                        .lock(&shared.control)?
                        .life
                        .lane(i)
                        .ok_or(Error::Admission)?
                        .model();
                    shared.event(
                        "model_worker_terminal",
                        json!({"instrument":i,"error":error,
                        "state":state,
                        "at_ms":crate::timing::now_ms()}),
                    )?;
                }
                Ok(Progress::Waiting | Progress::Paused) => (),
                Err(e) => {
                    shared.source_error(i, e);
                    return Err(e);
                }
            }
        }
        if !progress {
            thread::park_timeout(Duration::from_millis(20));
        }
    }
    Ok(())
}
