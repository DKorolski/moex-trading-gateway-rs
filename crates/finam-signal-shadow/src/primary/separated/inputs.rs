//! Public admission metadata only; never a token, account-bearing Frozen or Pin.
use super::*;
use serde::Deserialize;
pub const IMO_FILES: [&str; 11] = [
    "config",
    "reference",
    "mapping",
    "seed_calendar",
    "seed",
    "model_day",
    "raw_calendar",
    "entry_plan",
    "models_plan",
    "models_history",
    "models_context_calendar",
];
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InputReceipt {
    pub schema: String,
    pub inputs: BTreeMap<String, String>,
    pub admission: Value,
}
pub(super) fn sha(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
impl InputReceipt {
    pub fn new(inputs: BTreeMap<String, String>, admission: Value) -> anyhow::Result<Self> {
        let value = Self {
            schema: "finam.shadow.separated-input-receipt.v1".into(),
            inputs,
            admission,
        };
        value.validate()?;
        Ok(value)
    }
    pub(super) fn validate(&self) -> anyhow::Result<()> {
        ensure!(
            self.schema == "finam.shadow.separated-input-receipt.v1"
                && self.inputs.values().all(|v| sha(v)),
            "input receipt schema/hash"
        );
        let usd = self.inputs.len() == 1 && self.inputs.contains_key("frozen_input");
        ensure!(
            usd || (self.inputs.len() == IMO_FILES.len()
                && IMO_FILES.iter().all(|k| self.inputs.contains_key(*k))),
            "exact entry input inventory"
        );
        if usd {
            ensure!(
                self.admission["input_sha256"] == self.inputs["frozen_input"]
                    && self.admission["history_sha256"].as_str().is_some_and(sha),
                "frozen/history receipt linkage"
            );
        }
        Ok(())
    }
    pub fn sha256(&self) -> anyhow::Result<String> {
        Ok(crate::seed::digest(&serde_json::to_vec(self)?))
    }
}
impl Separated {
    pub fn record_entry_inputs(&mut self, receipt: InputReceipt) -> anyhow::Result<()> {
        receipt.validate()?;
        ensure!(
            self.entry_inputs.is_none()
                && self.sources.len() == self.shared.bindings.len()
                && !self.shared.root.is_stopped(),
            "one pre-start input receipt"
        );
        ensure!(
            receipt.inputs.contains_key("frozen_input")
                != self.shared.bindings.contains_key(&ShadowInstrument::Imoexf),
            "input receipt instrument group"
        );
        self.shared
            .event("entry_input_receipt", serde_json::to_value(&receipt)?)?;
        self.entry_inputs = Some(receipt);
        Ok(())
    }
}
pub fn executable_sha256(path: &Path) -> anyhow::Result<String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let meta = std::fs::metadata(path)?;
    ensure!(
        meta.is_file() && meta.len() <= 512 * 1024 * 1024,
        "executable bound"
    );
    let mut file = File::open(path)?;
    let mut hash = Sha256::new();
    let mut total = 0u64;
    let mut buffer = [0u8; 65536];
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        ensure!(total <= meta.len(), "executable changed");
        hash.update(&buffer[..n]);
    }
    ensure!(total == meta.len(), "executable changed");
    Ok(format!("{:x}", hash.finalize()))
}
