//! Adds Konto to the settings of an assistant and takes it out again. The rest
//! of the file stays as it is, to the letter where the format allows it, and a
//! copy from before is kept next to it.

use indexmap::IndexMap;
use serde_json::value::RawValue;
use std::path::{Path, PathBuf};

const NAME: &str = "konto";
/// Tells an entry of ours from one people wrote themselves.
pub const FLAG: &str = "--mcp";

pub struct Client {
    pub file: PathBuf,
    /// One of these exists if the assistant is installed.
    pub signs: Vec<PathBuf>,
    /// Further members of the entry, as JSON.
    pub extra: &'static str,
}

#[derive(Debug, PartialEq)]
pub enum Problem {
    /// The file cannot be understood, so it is not touched.
    Unreadable,
    /// Another server of that name is there.
    Taken,
    Write(String),
}

impl Client {
    fn toml(&self) -> bool {
        self.file.extension().is_some_and(|e| e == "toml")
    }

    pub fn installed(&self) -> bool {
        self.signs.iter().any(|sign| sign.exists())
    }

    fn read(&self) -> Result<String, Problem> {
        match std::fs::read_to_string(&self.file) {
            Ok(text) => Ok(text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
            Err(_) => Err(Problem::Unreadable),
        }
    }

    /// Whether the assistant starts exactly this program with this pass.
    pub fn has(&self, program: &str, pass: &str) -> bool {
        let entry = self.read().and_then(|text| if self.toml() { toml_entry(&text) } else { json_entry(&text) });
        matches!(entry, Ok(Some((command, args))) if command == program && args == [FLAG, pass])
    }

    pub fn add(&self, program: &str, pass: &str) -> Result<(), Problem> {
        self.change(Some((program, pass)))
    }

    pub fn remove(&self) -> Result<(), Problem> {
        self.change(None)
    }

    fn change(&self, entry: Option<(&str, &str)>) -> Result<(), Problem> {
        let before = self.read()?;
        let known = if self.toml() { toml_entry(&before)? } else { json_entry(&before)? };
        let ours = known.as_ref().is_some_and(|(_, args)| args.first().is_some_and(|a| a == FLAG));
        match (entry, known.is_some()) {
            (None, _) if !ours => return Ok(()),
            (Some(_), true) if !ours => return Err(Problem::Taken),
            _ => {}
        }
        let after = if self.toml() { toml_change(&before, entry)? } else { json_change(&before, entry, self.extra)? };
        let write = |path: &Path, text: &str| {
            super::files::write(path, text.as_bytes()).map_err(|e| Problem::Write(e.to_string()))
        };
        // The copy shows the file as it was before Konto came.
        if !ours && !before.is_empty() {
            let mut copy = self.file.clone().into_os_string();
            copy.push(".before-konto");
            write(Path::new(&copy), &before)?;
        }
        if let Some(dir) = self.file.parent() {
            std::fs::create_dir_all(dir).map_err(|e| Problem::Write(e.to_string()))?;
        }
        write(&self.file, &after)
    }
}

/// To copy into the settings of an assistant Konto does not know.
pub fn snippet(program: &str, pass: &str) -> String {
    let entry = serde_json::json!({ "mcpServers": { NAME: { "command": program, "args": [FLAG, pass] } } });
    serde_json::to_string_pretty(&entry).unwrap_or_default()
}

type Entry = Option<(String, Vec<String>)>;
type Members = IndexMap<String, Box<RawValue>>;

fn members(text: &str) -> Result<Members, Problem> {
    if text.trim().is_empty() {
        return Ok(Members::new());
    }
    serde_json::from_str(text).map_err(|_| Problem::Unreadable)
}

fn servers(all: &Members) -> Result<Members, Problem> {
    all.get("mcpServers").map_or_else(|| Ok(Members::new()), |raw| members(raw.get()))
}

fn json_entry(text: &str) -> Result<Entry, Problem> {
    let servers = servers(&members(text)?)?;
    let Some(entry) = servers.get(NAME) else { return Ok(None) };
    let entry: serde_json::Value = serde_json::from_str(entry.get()).map_err(|_| Problem::Unreadable)?;
    let args = entry["args"].as_array().into_iter().flatten().filter_map(|a| a.as_str()).map(str::to_string);
    Ok(Some((entry["command"].as_str().unwrap_or_default().to_string(), args.collect())))
}

/// Every other value keeps its exact text.
fn json_change(text: &str, entry: Option<(&str, &str)>, extra: &str) -> Result<String, Problem> {
    let unreadable = |_| Problem::Unreadable;
    let mut all = members(text)?;
    let mut servers = servers(&all)?;
    match entry {
        Some((program, pass)) => {
            let mut entry: serde_json::Value = serde_json::from_str(extra).map_err(unreadable)?;
            entry["command"] = program.into();
            entry["args"] = serde_json::json!([FLAG, pass]);
            servers.insert(NAME.into(), RawValue::from_string(entry.to_string()).map_err(unreadable)?);
        }
        None => drop(servers.shift_remove(NAME)),
    }
    all.insert("mcpServers".into(), RawValue::from_string(object(&servers, "  ")).map_err(unreadable)?);
    Ok(object(&all, "") + "\n")
}

fn object(members: &Members, indent: &str) -> String {
    if members.is_empty() {
        return "{}".into();
    }
    let line = |(name, value): (&String, &Box<RawValue>)| {
        format!("{indent}  {}: {}", serde_json::Value::from(name.as_str()), value.get())
    };
    format!("{{\n{}\n{indent}}}", members.iter().map(line).collect::<Vec<_>>().join(",\n"))
}

fn toml(text: &str) -> Result<toml_edit::DocumentMut, Problem> {
    text.parse().map_err(|_| Problem::Unreadable)
}

fn toml_entry(text: &str) -> Result<Entry, Problem> {
    let all = toml(text)?;
    let Some(entry) = all.get("mcp_servers").and_then(|s| s.get(NAME)) else { return Ok(None) };
    let args = entry.get("args").and_then(|a| a.as_array()).into_iter().flatten();
    let args = args.filter_map(|a| a.as_str()).map(str::to_string).collect();
    let command = entry.get("command").and_then(|c| c.as_str()).unwrap_or_default();
    Ok(Some((command.to_string(), args)))
}

fn toml_change(text: &str, entry: Option<(&str, &str)>) -> Result<String, Problem> {
    let mut all = toml(text)?;
    let servers = all.entry("mcp_servers").or_insert_with(|| {
        let mut table = toml_edit::Table::new();
        table.set_implicit(true);
        table.into()
    });
    let servers = servers.as_table_like_mut().ok_or(Problem::Unreadable)?;
    match entry {
        Some((program, pass)) => {
            let mut table = toml_edit::Table::new();
            table["command"] = toml_edit::value(program);
            table["args"] = toml_edit::value(toml_edit::Array::from_iter([FLAG, pass]));
            servers.insert(NAME, table.into());
        }
        None => drop(servers.remove(NAME)),
    }
    Ok(all.to_string())
}

#[cfg(test)]
#[path = "clients_tests.rs"]
mod tests;
