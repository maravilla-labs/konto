//! A small XML document in memory, for reading files from banks.
use konto_common::error::AppError;
use quick_xml::events::{BytesStart, Event};
use quick_xml::reader::Reader;

/// Deeper than any real statement; stops a file made to exhaust the stack.
const DEEPEST: usize = 60;

#[derive(Debug, Default, Clone)]
pub struct Node {
    pub name: String,
    pub text: String,
    /// The `Ccy` of an amount.
    pub currency: Option<String>,
    pub children: Vec<Node>,
}

fn invalid(what: impl std::fmt::Display) -> AppError {
    AppError::Validation(format!("The file is not a valid XML file: {what}"))
}

fn node(start: &BytesStart) -> Node {
    let currency = start.attributes().flatten().find(|a| a.key.local_name().as_ref() == b"Ccy");
    Node {
        name: String::from_utf8_lossy(start.local_name().as_ref()).into_owned(),
        currency: currency.map(|a| String::from_utf8_lossy(&a.value).into_owned()),
        ..Node::default()
    }
}

impl Node {
    pub fn read(xml: &str) -> Result<Node, AppError> {
        let mut reader = Reader::from_str(xml.trim_start_matches('\u{feff}'));
        reader.config_mut().trim_text(true);
        let mut open = vec![Node::default()];
        loop {
            match reader.read_event().map_err(invalid)? {
                Event::Start(e) if open.len() > DEEPEST => return Err(invalid(format!("too deep at {:?}", e.name()))),
                Event::Start(e) => open.push(node(&e)),
                Event::Empty(e) => {
                    if let Some(parent) = open.last_mut() {
                        parent.children.push(node(&e));
                    }
                }
                Event::End(_) => {
                    let done = open.pop().unwrap_or_default();
                    open.last_mut().ok_or_else(|| invalid("it ends too early"))?.children.push(done);
                }
                Event::Text(e) => {
                    if let Some(current) = open.last_mut() {
                        current.text.push_str(&e.unescape().map_err(invalid)?);
                    }
                }
                Event::CData(e) => {
                    if let Some(current) = open.last_mut() {
                        current.text.push_str(&String::from_utf8_lossy(&e));
                    }
                }
                Event::Eof => break,
                _ => {}
            }
        }
        if open.len() != 1 {
            return Err(invalid("it is cut off"));
        }
        Ok(open.remove(0))
    }

    pub fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Node> {
        self.children.iter().filter(move |child| child.name == name)
    }

    /// The first element at a path below this one, such as `Acct/Id/IBAN`.
    pub fn at(&self, path: &str) -> Option<&Node> {
        path.split('/').try_fold(self, |node, name| node.children.iter().find(|c| c.name == name))
    }

    pub fn text(&self, path: &str) -> Option<String> {
        self.at(path).map(|n| n.text.trim().to_string()).filter(|t| !t.is_empty())
    }

    /// Every element with this name, at any depth.
    pub fn find<'a>(&'a self, name: &str, found: &mut Vec<&'a Node>) {
        for child in &self.children {
            if child.name == name {
                found.push(child);
            } else {
                child.find(name, found);
            }
        }
    }

    /// Calls `each` with the path and text of every element that has a text.
    pub fn texts(&self, path: &str, each: &mut impl FnMut(&str, &str)) {
        for child in &self.children {
            let path = format!("{path}|{}", child.name);
            child.texts(&path, each);
            if !child.text.is_empty() {
                each(&path, &child.text);
            }
        }
    }
}
