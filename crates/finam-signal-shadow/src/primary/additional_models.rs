//! Native USD/RI source-to-model composition. Not a deployment permission.
//! Legacy IMOEXF entry/config/reader stay closed to these instruments.
mod cohort;
pub mod executable;
pub mod managed;
mod plan;
pub mod reader;
mod separated;
pub use cohort::{Cohort, Finish, Progress};
pub use plan::{IdentityReceipt, InstrumentEvidence, Plan, Prepared};
#[cfg(test)]
pub(crate) mod tests;

/// Exact component contract; includes the shared adapters it relies on.
pub fn implementation() -> String {
    crate::seed::digest(
        &[
            include_bytes!("additional_models.rs").as_slice(),
            include_bytes!("additional_models/plan.rs").as_slice(),
            include_bytes!("additional_models/cohort.rs").as_slice(),
            include_bytes!("additional_models/reader.rs").as_slice(),
            include_bytes!("additional_models/managed.rs").as_slice(),
            include_bytes!("additional_models/managed/reader.rs").as_slice(),
            include_bytes!("additional_models/executable.rs").as_slice(),
            include_bytes!("additional_models/executable/seed.rs").as_slice(),
            include_bytes!("additional_models/executable/artifacts.rs").as_slice(),
            include_bytes!("calendar/history.rs").as_slice(),
            include_bytes!("continuity.rs").as_slice(),
            include_bytes!("../../src/runner/primary/live.rs").as_slice(),
            include_bytes!("../../src/runner/primary/live/continuous.rs").as_slice(),
            include_bytes!("../../src/runner/primary/reconnect.rs").as_slice(),
            include_bytes!("../../src/runner/primary/bootstrap.rs").as_slice(),
            include_bytes!("../../src/auth.rs").as_slice(),
            include_bytes!("../../src/models_cli.rs").as_slice(),
            include_bytes!("../../src/models_cli/usd_ri.rs").as_slice(),
            include_bytes!("../../src/credential_permissions.rs").as_slice(),
            include_bytes!("calendar/additional.rs").as_slice(),
            include_bytes!("calendar.rs").as_slice(),
            include_bytes!("wire.rs").as_slice(),
            include_bytes!("../../src/socket/primary.rs").as_slice(),
            include_bytes!("../../src/socket/primary/close.rs").as_slice(),
            include_bytes!("../../src/runner/primary/http.rs").as_slice(),
            include_bytes!("../../../broker-finam/src/shadow_instrument.rs").as_slice(),
            include_bytes!("../../../broker-finam/src/sparse_m10.rs").as_slice(),
            include_bytes!("../../../broker-finam/src/o2_readonly.rs").as_slice(),
            include_bytes!("../../../broker-finam/src/o2_readonly/observed.rs").as_slice(),
            include_bytes!("../../../broker-finam/src/o2_readonly/observed/primary.rs").as_slice(),
            super::models_bridge::implementation().as_bytes(),
        ]
        .concat(),
    )
}
