use super::*;

fn client(name: &str, content: Option<&str>) -> Client {
    let dir = std::env::temp_dir().join(format!("konto-clients-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(name);
    if let Some(content) = content {
        std::fs::write(&file, content).unwrap();
    }
    Client { file, signs: vec![dir], extra: r#"{"type": "local", "tools": ["*"]}"# }
}

fn text(client: &Client) -> String {
    std::fs::read_to_string(&client.file).unwrap()
}

#[test]
fn json_keeps_everything_else_to_the_letter() {
    let before = "{\n  \"zeta\": 1.10,\n  \"big\": 123456789012345678901234567890,\n  \"mcpServers\": {\n    \"other\": {\n      \"command\": \"x\",  \"env\": {\"KEY\": \"s\\u00e9cret\"}\n    }\n  },\n  \"alpha\": [1,2]\n}\n";
    let c = client("a.json", Some(before));
    c.add("/Apps/Konto", "/data/p.json").unwrap();
    assert!(c.has("/Apps/Konto", "/data/p.json") && !c.has("/Old/Konto", "/data/p.json"));
    let now = text(&c);
    assert!(now.contains(r#""tools":["*"]"#));
    for kept in ["1.10", "123456789012345678901234567890", "\"command\": \"x\",  \"env\": {\"KEY\": \"s\\u00e9cret\"}", "[1,2]"] {
        assert!(now.contains(kept), "{kept} in {now}");
    }
    assert!(now.find("zeta") < now.find("alpha"));
    // A second time changes the entry, not the copy from before.
    c.add("/New/Konto", "/data/p.json").unwrap();
    assert!(c.has("/New/Konto", "/data/p.json"));
    let copy = c.file.with_file_name("a.json.before-konto");
    assert_eq!(std::fs::read_to_string(copy).unwrap(), before);
    c.remove().unwrap();
    assert_eq!(text(&c), before);
}

#[test]
fn toml_keeps_comments_and_order() {
    let before = "# mine\nmodel = \"x\" # why\n\n[mcp_servers.other]\ncommand = \"y\"\n\n[tui]\ntheme = 'dark'\n";
    let c = client("b.toml", Some(before));
    c.add("C:\\Konto\\konto.exe", "p.json").unwrap();
    assert!(c.has("C:\\Konto\\konto.exe", "p.json"));
    assert!(text(&c).contains("# mine\nmodel = \"x\" # why") && text(&c).contains("[mcp_servers.konto]"));
    c.remove().unwrap();
    assert_eq!(text(&c), before);
}

#[test]
fn starts_a_file_that_is_missing() {
    for name in ["c.json", "c.toml"] {
        let c = client(name, None);
        c.add("/k", "p").unwrap();
        assert!(c.has("/k", "p"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&c.file).unwrap().permissions().mode() & 0o777, 0o600);
        }
    }
}

#[test]
fn leaves_alone_what_it_does_not_understand() {
    for (name, content) in [("d.json", "{ // comment\n}"), ("e.json", "{\"mcpServers\": []}"), ("d.toml", "= broken"), ("e.toml", "mcp_servers = 1")] {
        let c = client(name, Some(content));
        assert_eq!(c.add("/k", "p"), Err(Problem::Unreadable), "{name}");
        assert_eq!(text(&c), content);
    }
    let own = "{\"mcpServers\": {\"konto\": {\"command\": \"mine\", \"args\": []}}}";
    let c = client("f.json", Some(own));
    assert_eq!(c.add("/k", "p"), Err(Problem::Taken));
    c.remove().unwrap();
    assert_eq!(text(&c), own);
}
