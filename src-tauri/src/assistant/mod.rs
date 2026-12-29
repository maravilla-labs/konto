//! Assistants such as Claude and Codex can work with the books on this computer.
//! The assistant starts this program with `--mcp`; that process passes each call
//! to the running app, which checks it and carries it out.

mod api;
mod attachments;
mod bridge;
mod channel;
mod checks;
mod clients;
mod files;
mod known;
mod pages;
mod run;
mod store;
mod tools;
mod trial;
mod values;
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
    /// The settings Konto changes; `None` if the user does that.
    file: Option<String>,
    /// What the assistant will start, shown before anything is changed.
    command: [String; 3],
    snippet: String,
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

/// `None` if the user enters Konto there themselves.
fn client(kind: &str) -> Result<Option<clients::Client>, Failure> {
    match known::client(kind) {
        None if kind != known::OTHER => Err(Failure::internal("unknown assistant")),
        client => Ok(client),
    }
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
    let mut all: Vec<_> = known::kinds().map(|kind| {
        let client = known::client(kind);
        let entry = entries.iter().find(|e| e.kind == kind);
        let pass = store::pass_file(data, kind);
        let path = pass.to_string_lossy();
        let there = pass.exists() && client.as_ref().is_none_or(|c| c.has(&program, &path));
        let state = match entry {
            None => "off",
            Some(_) if there => "on",
            Some(_) => "broken",
        };
        Assistant {
            kind,
            installed: client.as_ref().is_none_or(|c| c.installed()),
            state,
            user: entry.map(|e| e.user_name.clone()),
            file: client.map(|c| c.file.to_string_lossy().into_owned()),
            command: [program.clone(), clients::FLAG.into(), path.to_string()],
            snippet: clients::snippet(&program, &path),
        }
    }).collect();
    // First what is on this computer, last what the user enters by hand.
    all.sort_by_key(|a| (a.kind == known::OTHER, !a.installed && a.state == "off"));
    Ok(all)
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
        let pass = store::pass_file(data, &kind).to_string_lossy().into_owned();
        let attempt = || -> Result<(), Failure> {
            if let Some(client) = &client {
                client.add(&program, &pass)?;
            }
            rt.block_on(trial::run(&program, &pass)).map_err(|detail| Failure { code: "trial", detail })?;
            // An assistant that is running may have written its file again.
            if client.as_ref().is_some_and(|c| !c.has(&program, &pass)) {
                return Err(Failure { code: "lost", detail: String::new() });
            }
            Ok(())
        };
        let added = attempt();
        if added.is_err() {
            // Leave nothing behind that does not work.
            let _ = client.map(|c| c.remove());
            let _ = store::remove(data, &dek, &kind);
        }
        tray::refresh(&app);
        added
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
        Ok(client.map_or(Ok(()), |c| c.remove())?)
    })
    .await
}
