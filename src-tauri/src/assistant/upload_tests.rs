use super::*;
use konto_assistant::file::LARGEST_CONTENT;
use serde_json::json;

const PDF: &[u8] = b"%PDF-1.7 made up";

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("konto-upload-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn put(path: PathBuf, content: &[u8]) -> PathBuf {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, content).unwrap();
    path
}

#[test]
fn reads_documents_only() {
    let dir = folder("kinds");
    let konto = put(dir.join("konto/x.pdf"), PDF);
    let read = |path: &Path| open(path, konto.parent().unwrap());
    let good = put(dir.join("Receipt.PDF"), PDF);
    assert_eq!(read(&good).unwrap().1, PDF);
    assert!(read(&put(dir.join("key.pdf"), b"-----BEGIN PRIVATE KEY-----")).unwrap_err().contains("not what its name says"));
    assert!(read(&put(dir.join("notes.txt"), b"hello")).is_err());
    assert!(read(&put(dir.join("other.xml"), b"<a/>")).is_err());
    assert!(read(&dir).unwrap_err().contains("not a file"));
    assert!(read(Path::new("Receipt.PDF")).unwrap_err().contains("full path"));
    assert!(read(Path::new(r"\\server\share\a.pdf")).unwrap_err().contains("full path"));
    let mut large = PDF.to_vec();
    large.resize(LARGEST, 0);
    assert!(read(&put(dir.join("largest.pdf"), &large)).is_ok());
    large.push(0);
    assert!(read(&put(dir.join("larger.pdf"), &large)).unwrap_err().contains("10 MB"));
}

#[test]
fn stays_out_of_private_folders() {
    let dir = folder("private");
    let konto = dir.join("konto");
    for hidden in ["konto/x.pdf", ".ssh/x.pdf", "Library/Mail/x.pdf", "AppData/Roaming/x.pdf", ".x.pdf"] {
        let path = put(dir.join(hidden), PDF);
        assert!(open(&path, &konto).unwrap_err().contains("takes no files"), "{hidden}");
        #[cfg(unix)]
        {
            let link = dir.join("link.pdf");
            let _ = std::fs::remove_file(&link);
            std::os::unix::fs::symlink(&path, &link).unwrap();
            assert!(open(&link, &konto).unwrap_err().contains("takes no files"), "link to {hidden}");
        }
        let around = dir.join("open/..").join(hidden);
        std::fs::create_dir_all(dir.join("open")).unwrap();
        assert!(open(&around, &konto).is_err());
    }
    let synced = put(dir.join("Library/CloudStorage/Example/x.pdf"), PDF);
    assert!(open(&synced, &konto).is_ok());
    assert!(private(Path::new("/etc/x.pdf")) && private(Path::new("/private/etc/x.pdf")));
}

#[test]
fn takes_small_content() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let none = Path::new("/nowhere");
    let given = |name: &str, data: &[u8]| read(&json!({ "file_name": name, "content_base64": STANDARD.encode(data) }), none);
    assert_eq!(given("a.pdf", PDF).unwrap().unwrap().name, "a.pdf");
    assert!(given("../a.pdf", PDF).is_err() && given("a.png", PDF).is_err());
    assert!(given("a.pdf", &[PDF, &[0; LARGEST_CONTENT]].concat()).is_err());
    assert!(read(&json!({}), none).unwrap().is_none());
}

#[test]
fn network_places_are_refused() {
    for path in [r"\\server\share\a.pdf", "//server/share/a.pdf", r"/\server/share/a.pdf", r"\/server\share\a.pdf", r"\\?\UNC\server\share\a.pdf"] {
        assert!(is_network(Path::new(path)), "{path}");
    }
    for path in ["/Users/someone/a.pdf", r"C:\Users\someone\a.pdf", "C:/Users/someone/a.pdf"] {
        assert!(!is_network(Path::new(path)), "{path}");
    }
}
