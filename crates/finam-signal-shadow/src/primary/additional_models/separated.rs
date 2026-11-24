//! Explicit alternative to the legacy model-before-source barrier.
use super::*;
use crate::{
    primary::{
        separated::{AdmittedSource, Separated},
        PrimaryProcessor,
    },
    runner::primary::runtimes::RuntimeSettings,
    transport::StopHandle,
};
use anyhow::{ensure, Result};
use std::path::Path;
impl Prepared {
    pub fn into_separated(self, output: &Path, stop: StopHandle) -> Result<Separated> {
        let now = crate::timing::now_ms();
        self.identities_fresh(now)?;
        ensure!(
            now >= self.plan.start_not_before_ms && now < self.plan.start_before_ms,
            "fresh source entry"
        );
        let admission = self.receipt()?;
        let mut sources = Vec::new();
        for (instrument, calendar) in self.calendars {
            let hash = self.configs[&instrument].clone();
            let processor = PrimaryProcessor::from_additional_source(
                hash.clone(),
                instrument,
                calendar.required().to_vec(),
                1,
                now,
                self.plan.stop_at_ms,
            )
            .map_err(|_| anyhow::anyhow!("native additional source"))?;
            let metadata_valid_until_ms = self.identities[&instrument]
                .received_at_ms
                .iter()
                .min()
                .unwrap()
                .saturating_add(300_000);
            sources.push(AdmittedSource {
                processor,
                calendar,
                settings: RuntimeSettings {
                    config_sha256: hash,
                    deadline_ms: self.plan.stop_at_ms,
                    clock_uncertainty_ms: 100,
                    stop_timeout_ms: 1000,
                    policy: plan::policy(),
                },
                account_sha256: self.plan.account_sha256.clone(),
                metadata_valid_until_ms,
            });
        }
        Separated::create(self.manifest, sources, output, stop, admission)
    }
}
