//! How an assistant's process reaches the running app: a socket (macOS, Linux)
//! or a named pipe (Windows) that only this computer account can open. There is
//! no network port, so web pages and other people cannot reach it.
//!
//! One line of JSON each way, then the connection ends.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};

/// Where the running app listens; new at every start.
const ADDRESS: &str = "address";
/// A file of 10 MB as Base64, and what comes with it.
const LONGEST: u64 = 15 * 1024 * 1024;
/// Creating a PDF or sending an email takes a while.
const PATIENCE: Duration = Duration::from_secs(180);

#[derive(Serialize, Deserialize)]
pub struct Call {
    pub kind: String,
    pub secret: String,
    pub tool: String,
    pub arguments: Value,
    /// Read by the assistant's process, if the arguments name one.
    pub file: Option<konto_assistant::file::File>,
}

async fn answer<S: AsyncRead + AsyncWrite + Unpin>(stream: S) -> std::io::Result<()> {
    let mut stream = BufReader::new(stream);
    let mut line = String::new();
    let mut limited = (&mut stream).take(LONGEST);
    tokio::time::timeout(Duration::from_secs(10), limited.read_line(&mut line)).await??;
    let result = match serde_json::from_str::<Call>(&line) {
        Ok(call) => super::run::call(call).await,
        Err(_) => konto_assistant::run::failed("Konto did not understand the request."),
    };
    stream.write_all(format!("{result}\n").as_bytes()).await?;
    stream.flush().await?;
    // The other side closes first; a pipe would drop what it has not read yet.
    let _ = tokio::time::timeout(Duration::from_secs(5), stream.read(&mut [0u8; 1])).await;
    Ok(())
}

async fn ask<S: AsyncRead + AsyncWrite + Unpin>(stream: S, call: &Call) -> std::io::Result<Value> {
    let mut stream = BufReader::new(stream);
    stream.write_all(format!("{}\n", serde_json::to_string(call)?).as_bytes()).await?;
    stream.flush().await?;
    let mut line = String::new();
    tokio::time::timeout(PATIENCE, stream.read_line(&mut line)).await??;
    Ok(serde_json::from_str(&line)?)
}

#[cfg(unix)]
pub async fn listen(dir: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    super::files::private_dir(dir)?;
    let mut socket = dir.join("konto.sock");
    // The system allows about 100 characters.
    if socket.as_os_str().len() > 100 {
        socket = std::env::temp_dir().join(format!("konto-{:016x}.sock", rand::random::<u64>()));
    }
    let _ = std::fs::remove_file(&socket);
    let listener = tokio::net::UnixListener::bind(&socket)?;
    std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600))?;
    super::files::write(&dir.join(ADDRESS), socket.to_string_lossy().as_bytes())?;
    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                tokio::spawn(answer(stream));
            }
            Err(e) => {
                tracing::warn!("Assistant connection: {e}");
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        }
    }
}

#[cfg(windows)]
pub async fn listen(dir: &Path) -> std::io::Result<()> {
    use tokio::net::windows::named_pipe::ServerOptions;
    super::files::private_dir(dir)?;
    // Nobody can guess the name and wait for us with it.
    let name = format!(r"\\.\pipe\konto-{:032x}", rand::random::<u128>());
    let mut pipe = ServerOptions::new().first_pipe_instance(true).reject_remote_clients(true).create(&name)?;
    super::files::write(&dir.join(ADDRESS), name.as_bytes())?;
    loop {
        pipe.connect().await?;
        let next = ServerOptions::new().reject_remote_clients(true).create(&name)?;
        tokio::spawn(answer(std::mem::replace(&mut pipe, next)));
    }
}

/// An error before anything was sent means that the app does not run.
pub enum Trouble {
    Closed,
    Lost,
}

pub async fn send(dir: &Path, call: &Call) -> Result<Value, Trouble> {
    let address = std::fs::read_to_string(dir.join(ADDRESS)).map_err(|_| Trouble::Closed)?;
    #[cfg(unix)]
    let stream = tokio::net::UnixStream::connect(address).await;
    #[cfg(windows)]
    let stream = tokio::net::windows::named_pipe::ClientOptions::new().open(address);
    ask(stream.map_err(|_| Trouble::Closed)?, call).await.map_err(|_| Trouble::Lost)
}
