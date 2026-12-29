//! Which assistants may use the books, and as whom. Each has a secret of its
//! own, in a file only the owner of this computer account can read; the app
//! keeps just its hash, sealed with the data key so nobody can add an entry.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use konto_crypto::{Dek, aead};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const LIST: &str = "assistants.sealed";

/// Reading, changing and writing the list is one step.
static CHANGE: Mutex<()> = Mutex::new(());

/// Whom an assistant works as.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Person {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Entry {
    /// A name from `known.rs`.
    pub kind: String,
    /// For the books on this computer; empty if not allowed there.
    user_id: String,
    user_name: String,
    /// For hosted books, by handle.
    #[serde(default)]
    hosted: BTreeMap<String, Person>,
    hash: String,
}

impl Entry {
    /// `None` if the assistant may not use the books at `place`: the handle of a
    /// hosted Konto, or `None` for this computer.
    pub fn person(&self, place: Option<&str>) -> Option<Person> {
        match place {
            Some(handle) => self.hosted.get(handle).cloned(),
            None if self.user_id.is_empty() => None,
            None => Some(Person { id: self.user_id.clone(), name: self.user_name.clone() }),
        }
    }

    fn set(&mut self, place: Option<&str>, person: Option<Person>) {
        match (place, person) {
            (Some(handle), Some(person)) => drop(self.hosted.insert(handle.into(), person)),
            (Some(handle), None) => drop(self.hosted.remove(handle)),
            (None, person) => {
                (self.user_id, self.user_name) = person.map(|p| (p.id, p.name)).unwrap_or_default();
            }
        }
    }

    fn unused(&self) -> bool {
        self.user_id.is_empty() && self.hosted.is_empty()
    }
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

/// Lets an assistant use the books at `place` as `person`. It keeps what it was
/// allowed before; its former secret ends.
pub fn add(data: &Path, dek: &Dek, kind: &str, place: Option<&str>, person: Person) -> Result<(), String> {
    let _change = CHANGE.lock();
    let secret = Dek::generate().map_err(|e| e.to_string())?.to_hex();
    let mut all = list(data, dek);
    let known = all.iter().position(|e| e.kind == kind).map(|at| all.remove(at));
    let new = || Entry { kind: kind.into(), user_id: String::new(), user_name: String::new(), hosted: BTreeMap::new(), hash: String::new() };
    let mut entry = known.unwrap_or_else(new);
    entry.set(place, Some(person));
    entry.hash = hash(&secret);
    all.push(entry);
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

/// Ends the access of all assistants, or of `kind`, to the books at `place`.
/// Returns those that have none left.
pub fn withdraw(data: &Path, dek: &Dek, kind: Option<&str>, place: Option<&str>) -> Result<Vec<String>, String> {
    let _change = CHANGE.lock();
    let mut all = list(data, dek);
    all.iter_mut().filter(|e| kind.is_none_or(|kind| e.kind == kind)).for_each(|e| e.set(place, None));
    save(data, dek, &all)?;
    Ok(all.into_iter().filter(Entry::unused).map(|e| e.kind).collect())
}

/// Whether any assistant is connected; also answers while the books are locked.
pub fn any(data: &Path) -> bool {
    super::known::kinds().any(|kind| pass_file(data, kind).exists())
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

        let person = |id: &str| Person { id: id.into(), name: "Ada".into() };
        let of = |secret: &str, place| check(&data, &dek, "codex", secret).and_then(|e| e.person(place));

        add(&data, &dek, "codex", None, person("u1")).unwrap();
        let first = secret();
        assert_eq!(of(&first, None), Some(person("u1")));
        assert!(check(&data, &dek, "claude-code", &first).is_none());
        assert!(check(&data, &dek, "codex", "wrong").is_none());
        assert!(check(&data, &Dek::generate().unwrap(), "codex", &first).is_none());

        // Each set of books is allowed separately.
        assert_eq!(of(&first, Some("acme")), None);
        add(&data, &dek, "codex", Some("acme"), person("u2")).unwrap();
        assert!(check(&data, &dek, "codex", &first).is_none());
        let second = secret();
        assert_eq!((of(&second, None), of(&second, Some("acme"))), (Some(person("u1")), Some(person("u2"))));
        assert_eq!(of(&second, Some("other")), None);

        assert!(withdraw(&data, &dek, None, Some("acme")).unwrap().is_empty());
        assert_eq!((of(&second, None), of(&second, Some("acme"))), (Some(person("u1")), None));
        assert_eq!(withdraw(&data, &dek, Some("codex"), None).unwrap(), ["codex"]);

        remove(&data, &dek, "codex").unwrap();
        assert!(check(&data, &dek, "codex", &second).is_none() && !any(&data));
        std::fs::remove_dir_all(&data).unwrap();
    }

    #[test]
    fn reads_the_list_of_earlier_versions() {
        let old = r#"{ "kind": "codex", "user_id": "u1", "user_name": "Ada", "hash": "x" }"#;
        let entry: Entry = serde_json::from_str(old).unwrap();
        assert_eq!(entry.person(None).unwrap().id, "u1");
        assert_eq!(entry.person(Some("acme")), None);
    }
}
