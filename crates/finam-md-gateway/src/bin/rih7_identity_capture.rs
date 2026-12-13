use std::io::{Read, Write};

#[tokio::main(flavor = "current_thread")]
async fn main() {
    // Machine-to-machine private pipe. No free-form request or URL in argv.
    if std::env::args_os().len() != 1 {
        std::process::exit(64);
    }
    let mut raw = Vec::new();
    if std::io::stdin().take(16385).read_to_end(&mut raw).is_err() || raw.len() > 16384 {
        std::process::exit(65);
    }
    let result = finam_md_gateway::rih7_identity_capture::capture(&mut raw).await;
    let Ok(bytes) = serde_json::to_vec(&result) else {
        std::process::exit(66)
    };
    if std::io::stdout().write_all(&bytes).is_err() {
        std::process::exit(67);
    }
}
