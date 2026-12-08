//! Bounded DIAG-START. Closed stages/outcomes, no URL, Redis strings or secrets.
use super::*;
use std::io::Write;

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub(super) enum Stage {
    Begin,
    Configuration,
    WriterLock,
    LocalGuards,
    CalendarPolicy,
    DescriptorAndHolds,
    PriorTerminal,
    DurableOpening,
    RedisDescriptor,
    RedisIdentity,
    RetainedAuthority,
    WriteEpoch,
    CanonicalAudit,
    DurableRunning,
    StartedMarker,
    FinalValidation,
}
pub(super) struct Trace {
    instance: String,
    stage: Stage,
    done: bool,
}
impl Trace {
    pub fn new(instance: &str) -> Self {
        Self {
            instance: instance.into(),
            stage: Stage::Begin,
            done: false,
        }
    }
    pub fn stage(&mut self, stage: Stage) {
        self.stage = stage;
        self.emit("ENTER", None);
    }
    pub fn finish(&mut self, error: Option<Error>) {
        self.emit(
            if error.is_some() {
                "REJECTED"
            } else {
                "OPENED"
            },
            error,
        );
        self.done = true;
    }
    fn emit(&self, outcome: &str, error: Option<Error>) {
        // Instance is internally generated SHA256, never supplied by a broker.
        let value = serde_json::json!({"schema":"finam.md.startup-diagnostic.v1",
            "instance":self.instance,"pid":std::process::id(),"at_ms":now(),
            "stage":self.stage,"outcome":outcome,"reason":error});
        let _ = writeln!(std::io::stdout().lock(), "{value}");
    }
}
impl Drop for Trace {
    fn drop(&mut self) {
        if !self.done {
            self.emit("CANCELLED_OR_UNWIND", None);
        }
    }
}
pub(super) fn preserve(disk: &disk::Disk, attempt: &Attempt) -> Result<()> {
    disk.write(
        "prior-terminal-attempt.json",
        &serde_json::json!({
            "original_raw_sha256":disk.raw_hash("attempt.json")?,"attempt":attempt
        }),
        true,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn predecessor_is_durable_and_not_replaced_by_a_new_opening() {
        let root = super::super::tests::Directory::new();
        let c = super::super::tests::config(&root, "redis://127.0.0.1:12345/15".into());
        let d = disk::Disk::lock(&c, false).unwrap();
        let a = Attempt {
            schema: "finam.md.continuous-attempt.v1".into(),
            instance: "a".repeat(64),
            phase: "terminal".into(),
            orderly: true,
            points: Default::default(),
            holds_hash: "b".repeat(64),
            reason: Some(Error::Protocol),
            epoch: Some("old-exact-epoch".into()),
        };
        d.write("attempt.json", &a, true).unwrap();
        let original = d.raw_hash("attempt.json").unwrap();
        preserve(&d, &a).unwrap();
        let mut opening = a.clone();
        opening.phase = "opening".into();
        opening.orderly = false;
        d.write("attempt.json", &opening, true).unwrap();
        let prior: serde_json::Value = d.read("prior-terminal-attempt.json").unwrap();
        assert_eq!(prior["original_raw_sha256"], original);
        assert_eq!(prior["attempt"], serde_json::to_value(a).unwrap());
        assert_ne!(original, d.raw_hash("attempt.json").unwrap());
    }
}
