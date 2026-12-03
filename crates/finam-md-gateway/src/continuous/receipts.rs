//! Auxiliary receipt admission shares the live identity/policy lock, not canonical CAS.
use super::{data, Runtime};
use crate::{Error, Result};
use std::time::Duration;

impl Runtime {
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
        #[cfg(test)]
        if self
            .before_receipt_write
            .active
            .swap(false, std::sync::atomic::Ordering::SeqCst)
        {
            self.before_receipt_write.entered.notify_one();
            self.before_receipt_write.release.notified().await;
        }
        let guard = serde_json::json!({
            "marker":serde_json::to_string(&self.descriptor).map_err(|_|Error::LifecycleHold)?,
            "nonce":self.descriptor.nonce,
            "epoch_prefix":format!("{}:{}:",self.descriptor.nonce,self.instance),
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
        command.arg(guard);
        tokio::time::timeout(Duration::from_secs(3), command.invoke_async(conn))
            .await
            .map_err(|_| Error::RedisUnavailable)?
            .map_err(|_| Error::RedisUnavailable)
    }
}
