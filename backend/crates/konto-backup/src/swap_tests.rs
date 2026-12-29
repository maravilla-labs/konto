#![allow(clippy::unwrap_used)]
use super::*;

/// A data directory where every item says whether it is old or restored.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("konto-swap-{}-{name}", std::process::id()));
        files::remove(&dir).unwrap();
        let d = Self(dir);
        d.put("maravilla.db", "old");
        d.put("maravilla.db-wal", "old");
        d.put("uploads/a", "old");
        d.put("keystore.json", "old");
        d.put("restore-staging/maravilla.db", "new");
        d.put("restore-staging/uploads/b", "new");
        d.put("restore-staging/keystore.json", "new");
        request(&d.0).unwrap();
        d
    }

    fn put(&self, name: &str, text: &str) {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn get(&self, name: &str) -> Option<String> {
        fs::read_to_string(self.0.join(name)).ok()
    }

    fn assert_old(&self, when: &str) {
        for item in ["maravilla.db", "maravilla.db-wal", "uploads/a", "keystore.json"] {
            assert_eq!(self.get(item).as_deref(), Some("old"), "{item} {when}");
        }
        assert_eq!(self.get("uploads/b"), None, "{when}");
        assert!(!is_pending(&self.0), "{when}");
    }

    fn assert_new(&self, when: &str) {
        for item in ["maravilla.db", "uploads/b", "keystore.json"] {
            assert_eq!(self.get(item).as_deref(), Some("new"), "{item} {when}");
        }
        assert_eq!(self.get("maravilla.db-wal"), None, "{when}");
        assert_eq!(self.get("uploads/a"), None, "{when}");
    }

    fn journal(&self) -> Journal {
        Journal::load(&self.0).unwrap().unwrap()
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = files::remove(&self.0);
    }
}

/// Renames `n` times, then fails like a killed process.
fn stop_after(n: usize) -> impl FnMut(&Path, &Path) -> io::Result<()> {
    let mut left = n;
    move |from, to| {
        if left == 0 {
            return Err(io::Error::other("stopped"));
        }
        left -= 1;
        fs::rename(from, to)
    }
}

/// db + wal + new db, and two renames each for uploads and keystore.
const APPLY_STEPS: usize = 7;

#[test]
fn an_interrupted_swap_continues() {
    for n in 0..=APPLY_STEPS {
        let d = Dir::new(&format!("resume-{n}"));
        let done = apply(&d.0, d.journal(), &mut stop_after(n)).is_ok();
        assert_eq!(done, n == APPLY_STEPS);
        on_start(&d.0).unwrap();
        d.assert_new(&format!("after {n} steps"));
        // The former data is complete until the app has started, and after it.
        started(&d.0, &Dek::from_bytes([1; 32]), None).unwrap();
        on_start(&d.0).unwrap();
        let kept = fs::read_dir(&d.0)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .find(|name| name.starts_with(PREVIOUS_PREFIX))
            .unwrap();
        for item in ["maravilla.db", "maravilla.db-wal", "uploads/a", "keystore.json"] {
            assert_eq!(d.get(&format!("{kept}/{item}")).as_deref(), Some("old"));
        }
        assert!(!d.0.join(STAGING_DIR).exists());
    }
}

#[test]
fn a_swap_can_be_undone_at_every_step_even_if_undoing_is_interrupted() {
    for n in 0..=APPLY_STEPS {
        for m in 0..=APPLY_STEPS {
            let d = Dir::new(&format!("undo-{n}-{m}"));
            let _ = apply(&d.0, d.journal(), &mut stop_after(n));
            if n == APPLY_STEPS {
                d.put("maravilla.db-wal", "new"); // written by the restored app
            }
            let _ = rollback(&d.0, d.journal(), &mut stop_after(m));
            on_start(&d.0).unwrap();
            d.assert_old(&format!("after {n} steps and {m} back"));
        }
    }
}

#[test]
fn repeated_failed_starts_bring_the_former_data_back() {
    let d = Dir::new("attempts");
    on_start(&d.0).unwrap();
    for _ in 0..MAX_ATTEMPTS {
        starting(&d.0).unwrap();
        d.assert_new("while trying");
    }
    assert!(starting(&d.0).is_err());
    d.assert_old("after giving up");
    starting(&d.0).unwrap();
}

#[test]
fn former_data_is_removed_after_thirty_days_and_nothing_else() {
    let d = Dir::new("prune");
    files::remove(&d.0.join(JOURNAL)).unwrap();
    let day = 86_400;
    d.put("before-restore-0/x", "");
    d.put(&format!("before-restore-{}/x", 20 * day), "");
    d.put("before-restore-notes/x", "");
    prune(&d.0, 31 * day);
    assert!(!d.0.join("before-restore-0").exists());
    assert!(d.0.join(format!("before-restore-{}", 20 * day)).exists());
    assert!(d.0.join("before-restore-notes").exists());
    d.assert_old("after pruning");
}

#[test]
fn public_files_are_checked_again_before_they_are_written() {
    let d = Dir::new("publish");
    let key = Dek::from_bytes([1; 32]);
    let public = d.0.join("restore-staging/public");
    fs::create_dir_all(public.join("avatars")).unwrap();
    for name in ["logo.png", "logo.html", "index.html", "avatars/a.png"] {
        fs::write(public.join(name), aead::seal(key.as_bytes(), b"new").unwrap()).unwrap();
    }
    d.put("served/logo.png", "old");
    d.put("outside/keep", "");
    #[cfg(unix)]
    std::os::unix::fs::symlink(d.0.join("outside"), d.0.join("served/avatars")).unwrap();
    on_start(&d.0).unwrap();
    let previous = d.journal().previous;
    started(&d.0, &key, Some(&d.0.join("served"))).unwrap();

    let served = fs::read(d.0.join("served/logo.png")).unwrap();
    assert_eq!(aead::open(key.as_bytes(), &served).unwrap(), b"new");
    assert_eq!(d.get("served/logo.html"), None);
    assert_eq!(d.get("served/index.html"), None);
    #[cfg(unix)]
    assert_eq!(d.get("outside/a.png"), None);
    let saved = d.0.join(format!("{PREVIOUS_PREFIX}{previous}/public/logo.png"));
    assert_eq!(aead::open(key.as_bytes(), &fs::read(saved).unwrap()).unwrap(), b"old");
}
