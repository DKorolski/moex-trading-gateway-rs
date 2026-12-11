//! Separate CLI. No implicit init or automatic recovery from durable HOLD.
use finam_shadow_consumer::standalone::usd_runtime::service;
#[tokio::main(flavor = "current_thread")]
async fn main() {
    if work().await.is_err() {
        eprintln!("USDRUBF_REFERENCE_STOPPED_UNSUCCESSFULLY; inspect the scoped checkpoint; no credentials printed");
        std::process::exit(70);
    }
}
async fn work() -> anyhow::Result<()> {
    let args: Vec<_> = std::env::args_os().collect();
    anyhow::ensure!(
        args.len() == 3,
        "usage: finam-usdrubf-reference check-config|init|run CONFIG"
    );
    let action = args[1]
        .to_str()
        .ok_or_else(|| anyhow::anyhow!("action encoding"))?;
    let (tx, rx) = tokio::sync::watch::channel(false);
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    tokio::spawn(async move {
        tokio::select! {_=tokio::signal::ctrl_c()=>{},_=term.recv()=>{}}
        let _ = tx.send(true);
    });
    service::command(action, std::path::Path::new(&args[2]), rx).await
}
