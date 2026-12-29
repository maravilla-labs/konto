use std::path::Path;

/// The company logo for PDFs. `logo_url` comes from the database and only
/// selects a file in the uploads folder; it is never used as a path.
pub(crate) fn load(logo_url: Option<&str>) -> Option<Vec<u8>> {
    load_from(Path::new("uploads"), logo_url)
}

fn load_from(uploads: &Path, logo_url: Option<&str>) -> Option<Vec<u8>> {
    let named = logo_url
        .map(|url| url.trim_start_matches('/'))
        .and_then(|url| url.strip_prefix("uploads/"))
        .filter(|name| name.starts_with("logo.") && !name.contains(['/', '\\', ':', '\0']));
    named.and_then(|name| read_png(uploads, name)).or_else(|| read_png(uploads, "logo.png"))
}

/// The templates embed the logo as `logo.png`; other content would make PDF
/// generation fail. Links are not followed out of the folder.
fn read_png(uploads: &Path, name: &str) -> Option<Vec<u8>> {
    let path = uploads.join(name);
    if !std::fs::symlink_metadata(&path).ok()?.is_file() {
        return None;
    }
    std::fs::read(path).ok().filter(|data| data.starts_with(b"\x89PNG\r\n\x1a\n"))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn only_logos_in_the_uploads_folder_are_read() {
        let base = std::env::temp_dir().join(format!("konto-logo-{}", std::process::id()));
        let uploads = base.join("uploads");
        std::fs::create_dir_all(&uploads).unwrap();
        let png = |text: &str| [b"\x89PNG\r\n\x1a\n", text.as_bytes()].concat();
        std::fs::write(base.join("secret.png"), png("secret")).unwrap();
        std::fs::write(uploads.join("logo.PNG2"), png("named")).unwrap();
        std::fs::write(uploads.join("logo.jpg"), b"\xFF\xD8\xFF").unwrap();

        assert_eq!(load_from(&uploads, Some("/uploads/logo.PNG2")), Some(png("named")));
        let absolute = base.join("secret.png");
        let outside = [absolute.to_str().unwrap(), "/uploads/../secret.png", "/uploads/logo./../../secret.png"];
        for url in outside {
            assert_eq!(load_from(&uploads, Some(url)), None, "{url}");
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&absolute, uploads.join("logo.link")).unwrap();
            assert_eq!(load_from(&uploads, Some("/uploads/logo.link")), None);
        }
        // Anything unusable falls back to the default file.
        std::fs::write(uploads.join("logo.png"), png("default")).unwrap();
        for url in [None, Some("/uploads/logo.jpg"), Some("/etc/passwd")] {
            assert_eq!(load_from(&uploads, url), Some(png("default")));
        }
        std::fs::remove_dir_all(&base).unwrap();
    }
}
