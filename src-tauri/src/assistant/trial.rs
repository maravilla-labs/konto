//! Tries a new connection the way the assistant will use it: starts the program
//! named in its settings and asks for something.

use serde_json::{Value, json};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

use super::run::NOT_CONNECTED;
use super::clients::FLAG;

pub async fn run(program: &str, pass: &str) -> Result<(), String> {
    let answers = tokio::time::timeout(Duration::from_secs(20), ask(program, pass));
    let last = answers.await.map_err(|_| "no answer")?.map_err(|e| e.to_string())?;
    let text = last["result"]["content"][0]["text"].as_str().unwrap_or("no answer");
    // A refusal because of the role is an answer too: the way to the books works.
    if text.starts_with("Books of") || text.starts_with("Not allowed") {
        return Ok(());
    }
    Err(if text == NOT_CONNECTED { "the access was refused".into() } else { text.into() })
}

async fn ask(program: &str, pass: &str) -> std::io::Result<Value> {
    let mut process = Command::new(program)
        .args([FLAG, pass])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    let (Some(mut input), Some(output)) = (process.stdin.take(), process.stdout.take()) else {
        return Err(std::io::ErrorKind::BrokenPipe.into());
    };
    let mut lines = BufReader::new(output).lines();
    let mut last = Value::Null;
    for message in [
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": { "name": "konto", "version": "1" } } }),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "booking_options", "arguments": {} } }),
    ] {
        input.write_all(format!("{message}\n").as_bytes()).await?;
        let line = lines.next_line().await?.ok_or(std::io::ErrorKind::UnexpectedEof)?;
        last = serde_json::from_str(&line)?;
    }
    Ok(last)
}
