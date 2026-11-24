//! Shared signal handling for the two explicit separated entry commands.
use broker_finam::{ShadowInstrument, Stage8bP1fO2GetOnlyClientV1};
use finam_signal_shadow::{auth::AuthLifecycle, primary::separated, transport::StopHandle};
use std::{collections::BTreeMap, sync::Arc};
pub(super) fn admission(receipt: serde_json::Value) -> serde_json::Value {
    serde_json::json!({"mode":"separated_md_model_v1","admission":receipt,
        "restart_allowed":false,"operational_authority":false,"orders":false})
}
pub(super) async fn run(
    group: separated::Separated,
    auth: Arc<AuthLifecycle>,
    clients: BTreeMap<ShadowInstrument, Arc<Stage8bP1fO2GetOnlyClientV1>>,
    stop: StopHandle,
) -> Result<u8, &'static str> {
    #[cfg(unix)]
    let mut interrupt = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt())
        .map_err(|_| "separated_signal")?;
    #[cfg(unix)]
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        .map_err(|_| "separated_signal")?;
    let signal = async {
        #[cfg(unix)]
        tokio::select! { _=interrupt.recv()=>(), _=terminate.recv()=>() };
        #[cfg(not(unix))]
        let _ = tokio::signal::ctrl_c().await;
    };
    let work = separated::entry::run(group, auth, clients);
    tokio::pin!(work);
    let report = tokio::select! {biased;
        _=signal=>{stop.stop();work.await}, r=&mut work=>r
    }
    .map_err(|_| "separated_entry_or_parent_export_refused")?;
    let code = report["exit_code"]
        .as_u64()
        .filter(|c| *c == 0 || *c == 2)
        .ok_or("separated_exit_code")? as u8;
    println!("{report}");
    Ok(code)
}
