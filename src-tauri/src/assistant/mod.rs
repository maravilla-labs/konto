//! Assistants such as Claude and Codex can work with the books on this computer.
//! The assistant starts this program with `--mcp`; that process passes each call
//! to the running app, which checks it and carries it out.

mod api;
mod attachments;
mod bridge;
mod channel;
mod clients;
mod files;
mod pages;
mod run;
mod store;
mod tools;
mod upload;

pub use pages::{assistant_take_page, set_choose_text};
#[doc(hidden)]
pub use pages::__cmd__assistant_take_page;

use konto_core::services::auth_service::AuthService;
use konto_core::services::user_service::UserService;
use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::AppHandle;

use crate::backup::{self, Failure};
use crate::session::{self, State};
use crate::{cloud, server, tray};
use clients::Problem;

/// Whether an assistant started this process. It then never opens a window.
pub fn serve_if_asked() -> bool {
    let mut args = std::env::args_os().skip(1);
    if args.next().is_none_or(|flag| flag != clients::FLAG) {
        return false;
    }
    match args.next() {
        Some(pass) => bridge::main(PathBuf::from(pass)),
        None => eprintln!("Konto: {} needs a file", clients::FLAG),
    }
    true
}

pub fn start(app: &AppHandle, rt: &tokio::runtime::Runtime, data: &Path) {
    pages::init(app);
    let dir = store::dir(data);
    rt.spawn(async move {
        if let Err(e) = channel::listen(&dir).await {
            tracing::error!("Assistants cannot reach Konto: {e}");
        }
    });
}

pub fn any_connected(data: &Path) -> bool {
    store::any(data)
}

#[derive(Serialize)]
pub struct Assistant {
    kind: &'static str,
    installed: bool,
    /// `off`, `on`, or `broken` if the entry was changed or Konto has moved.
    state: &'static str,
    user: Option<String>,
}

fn program() -> Result<String, Failure> {
    let program = std::env::current_exe().map_err(Failure::internal)?;
    let program = program.to_string_lossy().into_owned();
    // Opened from the download, macOS runs it from a place that vanishes.
    if program.contains("/AppTranslocation/") || program.starts_with("/Volumes/") {
        return Err(Failure { code: "move_app", detail: program });
    }
    Ok(program)
}

fn dek() -> Result<konto_crypto::Dek, Failure> {
    session::unlocked_dek().ok_or_else(|| Failure::internal("the database is locked"))
}

fn client(kind: &str) -> Result<clients::Client, Failure> {
    clients::client(kind).ok_or_else(|| Failure::internal("unknown assistant"))
}

impl From<Problem> for Failure {
    fn from(problem: Problem) -> Self {
        match problem {
            Problem::Unreadable => Failure { code: "config", detail: String::new() },
            Problem::Taken => Failure { code: "taken", detail: String::new() },
            Problem::Write(detail) => Failure::internal(detail),
        }
    }
}

#[tauri::command]
pub fn assistant_list() -> Result<Vec<Assistant>, Failure> {
    let (_, data) = server::context().map_err(Failure::internal)?;
    let entries = store::list(data, &dek()?);
    let program = program().unwrap_or_default();
    Ok(clients::ALL.into_iter().filter_map(|kind| {
        let client = clients::client(kind)?;
        let entry = entries.iter().find(|e| e.kind == kind);
        let pass = store::pass_file(data, kind);
        let state = match entry {
            None => "off",
            Some(_) if pass.exists() && client.has(&program, &pass.to_string_lossy()) => "on",
            Some(_) => "broken",
        };
        Some(Assistant { kind, installed: client.installed(), state, user: entry.map(|e| e.user_name.clone()) })
    }).collect())
}

/// The assistant works as the user of `token` from now on.
#[tauri::command]
pub async fn assistant_connect(app: AppHandle, token: Option<String>, kind: String) -> Result<(), Failure> {
    backup::blocking(move || {
        let (rt, data) = server::context().map_err(Failure::internal)?;
        let State::Running(running) = session::state() else {
            return Err(Failure::internal("the database is not open"));
        };
        if cloud::shows_hosted() || cloud::moved(data) {
            return Err(Failure::internal("these are not the books on this computer"));
        }
        let claims = running.jwt.verify_token(token.as_deref().unwrap_or_default())?;
        let claims = rt.block_on(AuthService::current_claims(&running.db, claims))?;
        let (user, _) = rt.block_on(UserService::get_by_id(&running.db, &claims.sub))?;
        let (dek, program, client) = (dek()?, program()?, client(&kind)?);
        store::add(data, &dek, &kind, claims.sub, user.full_name).map_err(Failure::internal)?;
        if let Err(e) = client.add(&program, &store::pass_file(data, &kind).to_string_lossy()) {
            // Without the entry the pass is of no use to anybody.
            let _ = store::remove(data, &dek, &kind);
            return Err(e.into());
        }
        tray::refresh(&app);
        Ok(())
    })
    .await
}

/// Anybody at this computer may take access away.
#[tauri::command]
pub async fn assistant_disconnect(app: AppHandle, kind: String) -> Result<(), Failure> {
    backup::blocking(move || {
        let (_, data) = server::context().map_err(Failure::internal)?;
        let client = client(&kind)?;
        // First the access, which must end even if the file cannot be changed.
        store::remove(data, &dek()?, &kind).map_err(Failure::internal)?;
        tray::refresh(&app);
        Ok(client.remove()?)
    })
    .await
}
