//! What assistants such as Claude and ChatGPT can do in Konto (Model Context
//! Protocol). The desktop app and the server share it; they differ in how a call
//! arrives and in what a [`Desk`] can do.

mod act;
mod answer;
pub mod api;
mod arguments;
mod attachments;
pub mod catalogue;
mod checks;
mod with_file;
pub mod file;
mod filed;
mod journal_vat;
pub mod protocol;
pub mod run;
pub mod tools;
mod values;

use file::File;
use serde_json::Value;
use std::pin::Pin;

pub type Later<'a, T> = Pin<Box<dyn Future<Output = Result<T, String>> + Send + 'a>>;

/// Where the person works.
pub trait Desk: Send + Sync {
    /// Shows a page of Konto, or says where it is.
    fn show(&self, path: String) -> Result<Value, String>;
    /// Lets the person choose a file for `purpose`; nobody else can answer.
    fn choose<'a>(&'a self, purpose: &'a str, endings: &'a [&'a str]) -> Later<'a, File>;
}
