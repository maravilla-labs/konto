//! Stored file keys come from the database and must stay in the base folder.
#![allow(clippy::unwrap_used)]

use konto_core::services::storage::local::LocalStorage;
use konto_core::services::storage::StorageService;

#[tokio::test]
async fn keys_cannot_leave_the_storage_folder() {
    let base = std::env::temp_dir().join(format!("konto-storage-{}", std::process::id()));
    let folder = base.join("uploads");
    std::fs::create_dir_all(&folder).unwrap();
    let secret = base.join("secret.txt");
    std::fs::write(&secret, "secret").unwrap();
    let storage = LocalStorage::new(&folder);

    let absolute = secret.to_str().unwrap();
    for key in [absolute, "../secret.txt", "a/../../secret.txt", "./../secret.txt", "", "a\\..\\b"] {
        assert!(storage.download(key).await.is_err(), "download {key}");
        assert!(storage.upload(key, b"x", "text/plain").await.is_err(), "upload {key}");
        assert!(storage.delete(key).await.is_err(), "delete {key}");
    }
    assert_eq!(std::fs::read(&secret).unwrap(), b"secret");

    let key = "expense-receipts/e1/r1.pdf";
    storage.upload(key, b"data", "application/pdf").await.unwrap();
    assert_eq!(storage.download(key).await.unwrap(), b"data");
    storage.delete(key).await.unwrap();
    assert!(storage.download(key).await.is_err());
    std::fs::remove_dir_all(&base).unwrap();
}
