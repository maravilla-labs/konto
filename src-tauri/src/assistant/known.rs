//! The assistants Konto can connect: where each keeps its servers, how to tell
//! that it is there, and what it wants in an entry besides command and arguments.
//! Paths and formats are the ones the makers document.

use std::path::{Path, PathBuf};

use super::clients::Client;

struct Known {
    kind: &'static str,
    /// Inside the home folder; `{claude}` and `{config}` differ by system.
    file: &'static str,
    /// One of these exists if the assistant is installed.
    signs: &'static [&'static str],
    /// Further members of the entry, as JSON.
    extra: &'static str,
}

const KNOWN: [Known; 8] = [
    Known { kind: "claude-desktop", file: "{claude}/claude_desktop_config.json", signs: &["{claude}"], extra: "{}" },
    Known { kind: "claude-code", file: ".claude.json", signs: &[".claude"], extra: r#"{"type": "stdio"}"# },
    // The ChatGPT app reads the settings of Codex, but may not have made them yet.
    Known { kind: "codex", file: ".codex/config.toml", signs: &[".codex", "/Applications/ChatGPT.app"], extra: "{}" },
    Known { kind: "gemini-cli", file: ".gemini/settings.json", signs: &[], extra: "{}" },
    Known {
        kind: "antigravity",
        file: ".gemini/config/mcp_config.json",
        signs: &[".gemini/config", ".gemini/antigravity", ".gemini/antigravity-cli", "/Applications/Antigravity.app"],
        extra: "{}",
    },
    // VS Code and the Copilot CLI share it.
    Known {
        kind: "copilot",
        file: ".copilot/mcp-config.json",
        signs: &[".copilot", ".vscode", "/Applications/Visual Studio Code.app"],
        extra: r#"{"type": "local", "tools": ["*"]}"#,
    },
    Known { kind: "cursor", file: ".cursor/mcp.json", signs: &[".cursor", "/Applications/Cursor.app"], extra: "{}" },
    Known {
        kind: "windsurf",
        file: "{config}/devin/mcp_config.json",
        signs: &["{config}/devin", ".codeium/windsurf", "/Applications/Windsurf.app"],
        extra: "{}",
    },
];

/// Any other assistant: the user copies the entry, Konto changes no file.
pub const OTHER: &str = "other";

pub fn kinds() -> impl Iterator<Item = &'static str> {
    KNOWN.iter().map(|known| known.kind).chain([OTHER])
}

/// `None` for an unknown name and for `other`, which has no file.
pub fn client(kind: &str) -> Option<Client> {
    let known = KNOWN.iter().find(|known| known.kind == kind)?;
    let home = home()?;
    let mut signs: Vec<PathBuf> = known.signs.iter().map(|sign| place(&home, sign)).collect();
    let file = place(&home, known.file);
    signs.push(file.clone());
    Some(Client { file, signs, extra: known.extra })
}

/// Another folder only for tests.
fn home() -> Option<PathBuf> {
    std::env::var_os("KONTO_ASSISTANT_HOME").map(PathBuf::from).or_else(std::env::home_dir)
}

fn place(home: &Path, path: &str) -> PathBuf {
    if let Some(rest) = path.strip_prefix("{claude}") {
        return claude_dir(home).join(rest.trim_start_matches('/'));
    }
    let config = if cfg!(target_os = "windows") { "AppData/Roaming" } else { ".config" };
    // A path from the root stays as it is.
    home.join(path.replace("{config}", config))
}

#[cfg(target_os = "macos")]
fn claude_dir(home: &Path) -> PathBuf {
    home.join("Library/Application Support/Claude")
}

#[cfg(target_os = "windows")]
fn claude_dir(home: &Path) -> PathBuf {
    // Installed as a Windows package, it sees a folder of its own instead.
    let packages = std::fs::read_dir(home.join("AppData/Local/Packages")).into_iter().flatten().flatten();
    packages
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("Claude_"))
        .map(|entry| entry.path().join("LocalCache/Roaming/Claude"))
        .find(|dir| dir.exists())
        .unwrap_or_else(|| home.join("AppData/Roaming/Claude"))
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn claude_dir(home: &Path) -> PathBuf {
    home.join(".config/Claude")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_sound() {
        for known in &KNOWN {
            assert!(serde_json::from_str::<serde_json::Map<_, _>>(known.extra).is_ok(), "{}", known.kind);
        }
        let home = Path::new("/h");
        assert_eq!(place(home, ".cursor/mcp.json"), Path::new("/h/.cursor/mcp.json"));
        assert_eq!(place(home, "/Applications/X.app"), Path::new("/Applications/X.app"));
        #[cfg(unix)]
        assert_eq!(place(home, "{config}/devin"), Path::new("/h/.config/devin"));
        assert!(client(OTHER).is_none() && client("../x").is_none());
    }
}
