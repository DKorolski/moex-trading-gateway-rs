//! Explicit bounded MD-only command. No implicit dotenv, model or deployment.
use finam_md_gateway::{
    config::{private_file, Config},
    Error,
};
#[tokio::main]
async fn main() {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    let result=async{
  if !(args.len()==2&&["check-config","run","init","status","acknowledge","maintain","rewrite","check-first-start","check-resume"].iter().any(|x|args[0]==*x)
      ||args.len()==3&&args[0]=="export"){return Err(Error::Config)}
  let c=Config::parse(&private_file(std::path::Path::new(&args[1]))?)?;
  if args[0]=="check-config"{println!("{}",serde_json::json!({"status":"CONFIG_VALID_NOT_ADMITTED","schema_version":c.schema_version,"continuous":c.continuous.is_some(),"instruments":c.instruments,"run_for_seconds":c.run_for_seconds,"timeframe_seconds":60,"models_attached":false,"m10_enabled":c.m10,"orders":false}));return Ok(())}
  if args[0]=="init"{finam_md_gateway::continuous::initialize(&c).await?;println!("{}",serde_json::json!({"status":"DATASET_INITIALIZED_NOT_RUNNING","orders":false}));return Ok(())}
  if args[0]=="status"{println!("{}",finam_md_gateway::continuous::inspect(&c)?);return Ok(())}
  if args[0]=="check-first-start"||args[0]=="check-resume"{
    use finam_md_gateway::continuous::{check_start_readiness, StartBranch};
    let branch=if args[0]=="check-first-start"{StartBranch::FreshInitialized}else{StartBranch::Resume};
    println!("{}",serde_json::to_string(&check_start_readiness(&c,branch).await?).map_err(|_| Error::LifecycleHold)?);
    return Ok(());
  }
  if args[0]=="acknowledge"{finam_md_gateway::continuous::acknowledge(&c).await?;println!("{}",serde_json::json!({"status":"ACKNOWLEDGED_NOT_STARTED","orders":false}));return Ok(())}
  if args[0]=="maintain"{println!("{}",finam_md_gateway::continuous::maintain(&c).await?);return Ok(())}
  if args[0]=="rewrite"{println!("{}",finam_md_gateway::continuous::rewrite(&c).await?);return Ok(())}
  if args[0]=="export"{println!("{}",finam_md_gateway::continuous::export_day(&c,args[2].to_str().ok_or(Error::Config)?).await?);return Ok(())}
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
