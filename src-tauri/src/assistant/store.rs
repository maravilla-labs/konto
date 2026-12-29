//! Which assistants may use the books, and as whom. Each has a secret of its
//! own, in a file only the owner of this computer account can read; the app
//! keeps just its hash, sealed with the data key so nobody can add an entry.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use konto_crypto::{Dek, aead};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const LIST: &str = "assistants.sealed";

/// Reading, changing and writing the list is one step.
static CHANGE: Mutex<()> = Mutex::new(());

#[derive(Clone, Serialize, Deserialize)]
pub struct Entry {
    /// `claude-code`, `claude-desktop` or `codex`.
    pub kind: String,
    pub user_id: String,
    pub user_name: String,
    hash: String,
}

/// What the assistant's own process reads to reach the app.
#[derive(Serialize, Deserialize)]
pub struct Pass {
    pub kind: String,
    pub secret: String,
}

/// Holds the passes and the address of the running app.
pub fn dir(data: &Path) -> PathBuf {
    data.join("assistants")
}

pub fn pass_file(data: &Path, kind: &str) -> PathBuf {
    dir(data).join(format!("{kind}.json"))
}

fn hash(secret: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(secret.as_bytes()))
}

pub fn list(data: &Path, dek: &Dek) -> Vec<Entry> {
    let read = || {
        let sealed = std::fs::read(data.join(LIST)).ok()?;
        serde_json::from_slice(&aead::open(dek.as_bytes(), &sealed).ok()?).ok()
    };
    read().unwrap_or_default()
}

fn save(data: &Path, dek: &Dek, list: &[Entry]) -> Result<(), String> {
    let plain = serde_json::to_vec(list).map_err(|e| e.to_string())?;
    let sealed = aead::seal(dek.as_bytes(), &plain).map_err(|e| e.to_string())?;
    super::files::write(&data.join(LIST), &sealed).map_err(|e| e.to_string())
}

/// Lets an assistant in, as `user`. A former secret of the same assistant ends.
pub fn add(data: &Path, dek: &Dek, kind: &str, user_id: String, user_name: String) -> Result<(), String> {
    let _change = CHANGE.lock();
    let secret = Dek::generate().map_err(|e| e.to_string())?.to_hex();
    let mut all = list(data, dek);
    all.retain(|e| e.kind != kind);
    all.push(Entry { kind: kind.into(), user_id, user_name, hash: hash(&secret) });
    save(data, dek, &all)?;
    let pass = serde_json::to_vec(&Pass { kind: kind.into(), secret }).map_err(|e| e.to_string())?;
    super::files::private_dir(&dir(data)).map_err(|e| e.to_string())?;
    super::files::write(&pass_file(data, kind), &pass).map_err(|e| e.to_string())
}

/// Works at once, also for an assistant that is running.
pub fn remove(data: &Path, dek: &Dek, kind: &str) -> Result<(), String> {
    let _change = CHANGE.lock();
    let mut all = list(data, dek);
    all.retain(|e| e.kind != kind);
    save(data, dek, &all)?;
    match std::fs::remove_file(pass_file(data, kind)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}

/// Whether any assistant is connected; also answers while the books are locked.
pub fn any(data: &Path) -> bool {
    super::clients::ALL.iter().any(|kind| pass_file(data, kind).exists())
}

pub fn check(data: &Path, dek: &Dek, kind: &str, secret: &str) -> Option<Entry> {
    // Comparing hashes: the time it takes says nothing about the secret.
    let given = hash(secret);
    list(data, dek).into_iter().find(|e| e.kind == kind && e.hash == given)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_counts_until_removed_or_replaced() {
        let data = std::env::temp_dir().join(format!("konto-store-{}", std::process::id()));
        std::fs::create_dir_all(&data).unwrap();
        let dek = Dek::generate().unwrap();
        let secret = || serde_json::from_slice::<Pass>(&std::fs::read(pass_file(&data, "codex")).unwrap()).unwrap().secret;

        add(&data, &dek, "codex", "u1".into(), "Ada".into()).unwrap();
        let first = secret();
        assert_eq!(check(&data, &dek, "codex", &first).unwrap().user_id, "u1");
        assert!(check(&data, &dek, "claude-code", &first).is_none());
        assert!(check(&data, &dek, "codex", "wrong").is_none());
        assert!(check(&data, &Dek::generate().unwrap(), "codex", &first).is_none());

        add(&data, &dek, "codex", "u2".into(), "Bob".into()).unwrap();
        assert!(check(&data, &dek, "codex", &first).is_none());
        assert_eq!(check(&data, &dek, "codex", &secret()).unwrap().user_id, "u2");

        let second = secret();
        remove(&data, &dek, "codex").unwrap();
        assert!(check(&data, &dek, "codex", &second).is_none() && !any(&data));
        std::fs::remove_dir_all(&data).unwrap();
    }
}
