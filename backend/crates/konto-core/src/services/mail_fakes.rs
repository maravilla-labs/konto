//! Email providers and a mail server for tests, on this computer only.
#![allow(clippy::unwrap_used)]

use std::cell::RefCell;
use std::sync::{Arc, Mutex};

use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

use super::mail_provider::Provider;

thread_local! {
    /// Every test has its own thread and its own provider.
    pub static BASE: RefCell<String> = const { RefCell::new(String::new()) };
}

pub fn base(_: Provider) -> String {
    BASE.with_borrow(Clone::clone)
}

pub type Seen = Arc<Mutex<Vec<String>>>;

/// Gives these answers one after the other; status 0 hangs up without one.
pub async fn provider(answers: Vec<(u16, Value)>) -> Seen {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    BASE.set(format!("http://{}", listener.local_addr().unwrap()));
    let seen = Seen::default();
    let requests = seen.clone();
    tokio::spawn(async move {
        for (status, answer) in answers {
            let mut stream = BufReader::new(listener.accept().await.unwrap().0);
            let (mut head, mut length) = (String::new(), 0);
            while !head.ends_with("\r\n\r\n") {
                let start = head.len();
                stream.read_line(&mut head).await.unwrap();
                if let Some(n) = head[start..].to_lowercase().strip_prefix("content-length:") {
                    length = n.trim().parse().unwrap();
                }
            }
            let mut body = vec![0; length];
            stream.read_exact(&mut body).await.unwrap();
            requests.lock().unwrap().push(head + &String::from_utf8(body).unwrap());
            if status > 0 {
                let answer = answer.to_string();
                let head = format!(
                    "HTTP/1.1 {status} X\r\nLocation: http://127.0.0.1:1/\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
                    answer.len()
                );
                stream.write_all((head + &answer).as_bytes()).await.unwrap();
            }
        }
    });
    seen
}

/// Answers a command that starts with `refused` with `code`.
pub async fn mail_server(refused: &'static str, code: u16) -> (i32, Seen) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port().into();
    let seen = Seen::default();
    let lines = seen.clone();
    tokio::spawn(async move {
        loop {
            let mut stream = BufReader::new(listener.accept().await.unwrap().0);
            stream.write_all(b"220 test\r\n").await.unwrap();
            let (mut line, mut data) = (String::new(), false);
            while { line.clear(); stream.read_line(&mut line).await.unwrap_or(0) > 0 } {
                lines.lock().unwrap().push(line.clone());
                let answer = match line.trim_end() {
                    "." => { data = false; "250 ok\r\n".into() }
                    _ if data => continue,
                    l if !refused.is_empty() && l.starts_with(refused) => format!("{code} no\r\n"),
                    l if l.starts_with("EHLO") => "250-test\r\n250 AUTH PLAIN\r\n".into(),
                    l if l.starts_with("AUTH") => "235 ok\r\n".into(),
                    "DATA" => { data = true; "354 go\r\n".into() }
                    _ => "250 ok\r\n".into(),
                };
                if stream.write_all(answer.as_bytes()).await.is_err() { break }
            }
        }
    });
    (port, seen)
}
