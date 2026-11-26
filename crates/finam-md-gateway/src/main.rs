//! Explicit bounded MD-only command. No implicit dotenv, model or deployment.
use finam_md_gateway::{
    config::{private_file, Config},
    Error,
};
#[tokio::main]
async fn main() {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    let result=async{
  if args.len()!=2||!(args[0]=="check-config"||args[0]=="run"){return Err(Error::Config)}
  let c=Config::parse(&private_file(std::path::Path::new(&args[1]))?)?;
  if args[0]=="check-config"{println!("{}",serde_json::json!({"status":"CONFIG_VALID_NOT_ADMITTED","instruments":c.instruments,"run_for_seconds":c.run_for_seconds,"timeframe_seconds":60,"models_attached":false,"m10_published":false,"orders":false}));return Ok(())}
  let mut raw=private_file(&c.secret_file)?;let secret=std::str::from_utf8(&raw).map_err(|_|Error::InputFile)?.trim();if secret.is_empty()||secret.chars().any(char::is_whitespace){return Err(Error::InputFile)}
  let secret=broker_finam::SecretToken::new(secret);raw.fill(0);
  finam_md_gateway::service::run(c,secret).await
 }.await;
    if let Err(e) = result {
        eprintln!(
            "{}",
            serde_json::json!({"schema":"finam.md.exit.v1","status":"FAILED","reason":e,"orders":false})
        );
        std::process::exit(1)
    }
}
