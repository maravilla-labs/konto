//! Carries out a tool call inside the app: checks who asks and which books are
//! meant, then works as the user who connected the assistant.

use konto_assistant::api::Books;
use konto_assistant::run::{changes, failed, prepare};
use konto_common::enums::UserRole;
use serde_json::Value;

use super::channel::Call;
use super::pages::{self, Screens};
use super::{hosted, store};
use crate::session::{self, State};
use crate::{cloud, commands, server};

pub const NOT_CONNECTED: &str = "This assistant is not connected to Konto (any more). \
The user can connect it in Konto under Settings > Assistants.";

const NOT_THESE: &str = "This assistant is connected to Konto, but not for the books that are open now, so nothing \
was read or changed. The user can allow it in Konto under Settings > Assistants.";

pub async fn call(mut call: Call) -> Value {
    tracing::info!("{} calls {}", call.kind, call.tool);
    let books = match admit(&mut call).await {
        Ok(books) => books,
        Err(e) => return failed(&e),
    };
    let answer = books.call(&call.tool, &call.arguments, call.file).await;
    if changes(&call.tool) {
        pages::changed();
    }
    answer
}

async fn admit(call: &mut Call) -> Result<Books, String> {
    let (_, dir) = server::context()?;
    let (State::Running(running), Some(dek)) = (session::state(), session::unlocked_dek()) else {
        return Err("Konto is open but locked or still starting. Ask the user to unlock it, then try again.".into());
    };
    let entry = store::check(dir, &dek, &call.kind, &call.secret).ok_or(NOT_CONNECTED)?;
    prepare(&call.tool, &mut call.arguments)?;
    let http = reqwest::Client::builder().no_proxy().build().map_err(|e| e.to_string())?;
    // Always the books the user looks at, and only if allowed for those.
    let shown = cloud::shown();
    let allowed = entry.person(shown.as_deref()).ok_or(NOT_THESE)?;
    let books = if shown.is_some() {
        let hosted = hosted::on_screen(&http).await?;
        // Switched meanwhile, or somebody else has signed in.
        if shown.as_ref() != Some(&hosted.handle) || hosted.person.id != allowed.id {
            return Err(NOT_THESE.into());
        }
        let (base, token, user) = (hosted.base, hosted.token, hosted.person.name);
        Books { http, base, token, user, company: String::new(), desk: Box::new(Screens), place: "in Maravilla Cloud".into() }
    } else if cloud::moved(dir) {
        return Err("The books on this computer were copied to Maravilla Cloud and rest here, so nothing was read \
                    or changed. The user can switch to Maravilla Cloud in Konto.".into());
    } else {
        // The server looks up the role itself and ignores the one given here.
        let token = running.jwt.create_access_token(&allowed.id, "", UserRole::Auditor);
        let (base, token) = (format!("http://127.0.0.1:{}/api/v1", commands::local_port()), token.map_err(|e| e.to_string())?);
        Books { http, base, token, user: allowed.name, company: String::new(), desk: Box::new(Screens), place: "on this computer".into() }
    };
    books.named().await
}
