//! Auxiliary receipt admission shares the live identity/policy lock, not canonical CAS.
use super::{data, Runtime};
use crate::{Error, Result};
use std::time::Duration;

pub(crate) fn observation_boundary_ms(start: i64) -> Result<i64> {
    if start < 0 {
        return Err(Error::Clock);
    }
    Ok(start
        .checked_add(599999)
        .ok_or(Error::Clock)?
        .div_euclid(600000)
        * 600000)
}

impl Runtime {
    pub(crate) fn begin_receipt_observation(
        &self,
        i: broker_finam::ShadowInstrument,
    ) -> Result<()> {
        let boundary = observation_boundary_ms(super::now())?;
        self.receipt_cutovers
            .lock()
            .map_err(|_| Error::LifecycleHold)?
            .entry(i.symbol().to_ascii_lowercase())
            .and_modify(|old| *old = (*old).max(boundary))
            .or_insert(boundary);
        Ok(())
    }
    pub(crate) fn receipt_live_from(
        &self,
        i: broker_finam::ShadowInstrument,
    ) -> Result<Option<i64>> {
        Ok(self
            .receipt_cutovers
            .lock()
            .map_err(|_| Error::LifecycleHold)?
            .get(&i.symbol().to_ascii_lowercase())
            .copied())
    }

    /// Policy roll-forward must revoke cancelled receipt authority BEFORE it is
    /// effective. Canonical writers already do this via validate_locked.
    pub(super) async fn accept_receipt_calendar_policy(
        &self,
        state: &mut super::fence::State,
    ) -> Result<()> {
        if self.config.m10_receipts {
            let proposed = self.policy()?;
            let accepted: (u64, String) = self.disk.read("calendar-revision.json")?;
            if accepted != (proposed.revision, super::hash(&proposed)?) {
                match tokio::time::timeout(Duration::from_millis(250), self.validate_locked(state))
                    .await
                {
                    Ok(Ok(())) => {}
                    Ok(Err(Error::RedisUnavailable)) | Err(_) => return Ok(()), // not accepted yet
                    Ok(Err(e)) => return Err(e),
                }
            }
            #[cfg(test)]
            if self
                .before_receipt_policy_accept
                .active
                .swap(false, std::sync::atomic::Ordering::SeqCst)
            {
                self.before_receipt_policy_accept.entered.notify_one();
                self.before_receipt_policy_accept.release.notified().await;
            }
            // Accept EXACTLY the policy for which revocation was decided. A
            // second file read here could accept a newly replaced policy without
            // advancing epoch (old proposal matched the accepted revision).
            let _guard = self.policy_lock.lock().map_err(|_| Error::Calendar)?;
            proposed.validate(&self.config.run_id, super::now())?;
            super::accept_policy(&self.disk, &proposed)?;
            return Ok(());
        }
        self.accept_live_policy()?;
        Ok(())
    }
    pub(crate) fn receipt_identity(&self) -> (String, String, String, String) {
        (
            self.config.run_id.clone(),
            self.descriptor.binding.clone(),
            self.descriptor.nonce.clone(),
            self.instance.clone(),
        )
    }

    pub(crate) async fn receipt_command(
        &self,
        conn: &mut redis::aio::ConnectionManager,
        code: &str,
        keys: &[String],
        args: &[String],
        range: (i64, i64),
    ) -> Result<Vec<String>> {
        let mut state = self.write_state.lock().await;
        self.validate_locked(&mut state).await?;
        let policy = self.accept_live_policy()?;
        if policy.disconnect(super::now()) || !policy.permits(range.0, range.1) {
            return Err(Error::CalendarVeto);
        }
        // No receipt qualifies without the accepted persistence contract.
        data::info(&self.config, conn).await?;
        let guard = serde_json::json!({
            "marker":serde_json::to_string(&self.descriptor).map_err(|_|Error::LifecycleHold)?,
            "nonce":self.descriptor.nonce,
            "epoch_prefix":format!("{}:{}:",self.descriptor.nonce,self.instance),
            "epoch": state.epoch()?,
            "valid_from_ms":policy.valid_from_ms,"valid_until_ms":policy.valid_until_ms,
            "windows":policy.windows,"from_ms":range.0,"to_ms":range.1
        })
        .to_string();
        let script = redis::Script::new(code);
        let mut command = script.prepare_invoke();
        for key in keys {
            command.key(key);
        }
        for arg in args {
            command.arg(arg);
        }
        command.arg(&guard);
        #[cfg(test)]
        {
            let hook = if args.get(7).map(String::as_str) == Some("LOOKUP") {
                &self.before_receipt_lookup
            } else {
                &self.before_receipt_write
            };
            if hook.active.swap(false, std::sync::atomic::Ordering::SeqCst) {
                let mut wire_args = args.to_vec();
                wire_args.push(guard.clone());
                *hook.wire.lock().unwrap() = Some((code.into(), keys.to_vec(), wire_args));
                hook.entered.notify_one();
                hook.release.notified().await;
            }
        }
        let reply: Vec<String> =
            tokio::time::timeout(Duration::from_secs(3), command.invoke_async(conn))
                .await
                .map_err(|_| Error::RedisUnavailable)?
                .map_err(|_| Error::RedisUnavailable)?;
        if reply.first().map(String::as_str) == Some("STALE_EPOCH") {
            // Expected revoked auxiliary authority is benign ONLY if the current
            // canonical/security witness still validates. Unknown epoch loss is strict.
            self.validate_locked(&mut state).await?;
        }
        Ok(reply)
    }
}
