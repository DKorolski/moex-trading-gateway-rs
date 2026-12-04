//! No default init, broker route, timing branch, maintenance or reset command.
use finam_shadow_consumer::{config::Config, journal::Journal, runtime};
#[tokio::main(flavor = "current_thread")]
async fn main() {
    if work().await.is_err() {
        eprintln!("REFERENCE_CONSUMER_FAILED; no credentials printed; inspect scoped state");
        std::process::exit(70);
    }
}
async fn work() -> anyhow::Result<()> {
    let args: Vec<_> = std::env::args_os().collect();
    anyhow::ensure!(
        args.len() == 3,
        "usage: finam-shadow-consumer check-config|init|run CONFIG"
    );
    let c = Config::load(std::path::Path::new(&args[2]))?;
    match args[1].to_str() {
        Some("check-config") => {
            c.redis_url()?;
            Ok(())
        }
        Some("init") => {
            Journal::create(&c.state_file, c.identity)?;
            Ok(())
        }
        Some("run") => {
            let (stop, rx) = tokio::sync::watch::channel(false);
            let mut term =
                tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
            tokio::spawn(async move {
                tokio::select! {_=tokio::signal::ctrl_c()=>{},_=term.recv()=>{}}
                let _ = stop.send(true);
            });
            runtime::run(c, rx).await
        }
        _ => anyhow::bail!("unsupported operation"),
    }
}
