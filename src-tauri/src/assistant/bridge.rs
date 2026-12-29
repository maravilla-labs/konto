//! What an assistant starts: this program with `--mcp`. It speaks the Model
//! Context Protocol over standard input and output and hands every tool call to
//! the running app. It holds no books itself, so it can say that Konto is closed
//! instead of failing. Serves clients of both generations of the protocol.

use serde_json::Value;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::{Mutex, Semaphore};

use konto_assistant::protocol::{Backend, error, respond};
use konto_assistant::run::failed;
use konto_assistant::tools::takes_file;

use super::channel::{self, Call, Trouble};
use super::{run, store, upload};

pub fn main(pass: PathBuf) {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build();
    match runtime {
        Ok(runtime) => runtime.block_on(serve(pass)),
        Err(e) => eprintln!("Konto: {e}"),
    }
    // Reading standard input cannot be interrupted, so do not wait for it.
    std::process::exit(0);
}

async fn serve(pass: PathBuf) {
    let out = Arc::new(Mutex::new(tokio::io::stdout()));
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    let app = Arc::new(App(pass));
    let at_once = Arc::new(Semaphore::new(8));
    while let Ok(Some(line)) = lines.next_line().await {
        if line.trim().is_empty() {
            continue;
        }
        let (out, app, at_once) = (out.clone(), app.clone(), at_once.clone());
        tokio::spawn(async move {
            let _turn = at_once.acquire().await;
            let answer = match serde_json::from_str::<Value>(&line) {
                Ok(message) => respond(&message, &*app).await,
                Err(_) => Some(error(&Value::Null, -32700, "Parse error")),
            };
            if let Some(answer) = answer {
                let mut out = out.lock().await;
                let _ = out.write_all(format!("{answer}\n").as_bytes()).await;
                let _ = out.flush().await;
            }
        });
    }
    // Input has ended; calls under way may still finish.
    let _ = tokio::time::timeout(std::time::Duration::from_secs(5), at_once.acquire_many(8)).await;
}

/// The running app, reached with the pass in this file.
struct App(PathBuf);

impl Backend for App {
    const LOCAL: bool = true;
    async fn call(&self, tool: &str, arguments: Value) -> Value {
        pass_on(&self.0, tool, arguments).await
    }
}

async fn pass_on(file: &std::path::Path, tool: &str, arguments: Value) -> Value {
    let pass = std::fs::read(file).ok().and_then(|text| serde_json::from_slice::<store::Pass>(&text).ok());
    let (Some(pass), Some(dir)) = (pass, file.parent()) else {
        return failed(run::NOT_CONNECTED);
    };
    let mut file = None;
    if takes_file(tool) {
        file = match upload::read(&arguments, dir.parent().unwrap_or(dir)) {
            Ok(file) => file,
            Err(e) => return failed(&format!("Nothing was attached or imported. {e}")),
        };
    }
    let call = Call { kind: pass.kind, secret: pass.secret, tool: tool.into(), arguments, file };
    channel::send(dir, &call).await.unwrap_or_else(|trouble| match trouble {
        Trouble::Closed => failed(
            "Konto is not running, so nothing was read or changed. Ask the user to open the Maravilla Konto app, then try again.",
        ),
        Trouble::Lost => failed(
            "The connection to Konto was lost. The step may already have been done: look it up before trying again.",
        ),
    })
}
