//! A small XML tree. Namespace prefixes are dropped: both e-invoice syntaxes use
//! element names that are unique without them. Entities beyond the XML ones are
//! not resolved and document types are refused.

use konto_common::error::AppError;
use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;

#[derive(Debug, Default)]
pub struct Node {
    pub name: String,
    pub attributes: Vec<(String, String)>,
    pub text: String,
    pub children: Vec<Node>,
}

/// Deeper than any invoice; keeps a hostile file from exhausting the stack.
const DEEPEST: usize = 40;
/// Bounds the memory of the tree; thousands of invoice lines fit.
const MOST_ELEMENTS: usize = 200_000;
/// No element of an invoice comes near these.
const MOST_ATTRIBUTES: usize = 32;
const ATTRIBUTES_IN_ALL: usize = 200_000;

fn broken() -> AppError {
    AppError::Validation("This file is not readable XML".into())
}

fn local(name: &[u8]) -> String {
    let name = String::from_utf8_lossy(name);
    name.rsplit(':').next().unwrap_or_default().to_string()
}

fn element(start: &BytesStart, total: &mut usize) -> Result<Node, AppError> {
    // Without the check for repeated names, which takes quadratic time.
    let attributes: Vec<_> = start
        .attributes()
        .with_checks(false)
        .flatten()
        .take(MOST_ATTRIBUTES + 1)
        .map(|a| (local(a.key.as_ref()), a.unescape_value().unwrap_or_default().into_owned()))
        .collect();
    *total += attributes.len();
    if attributes.len() > MOST_ATTRIBUTES || *total > ATTRIBUTES_IN_ALL {
        return Err(broken());
    }
    Ok(Node { name: local(start.name().as_ref()), attributes, ..Default::default() })
}

pub fn parse(data: &[u8]) -> Result<Node, AppError> {
    let text = std::str::from_utf8(data).map_err(|_| broken())?;
    let mut reader = Reader::from_str(text.trim_start_matches('\u{feff}'));
    let mut open = vec![Node::default()];
    let mut elements = 0;
    let mut attributes = 0;
    loop {
        let event = reader.read_event().map_err(|_| broken())?;
        elements += usize::from(matches!(event, Event::Start(_) | Event::Empty(_)));
        if elements > MOST_ELEMENTS {
            return Err(broken());
        }
        match event {
            Event::Start(start) => {
                if open.len() > DEEPEST {
                    return Err(broken());
                }
                open.push(element(&start, &mut attributes)?);
            }
            Event::Empty(start) => {
                let node = element(&start, &mut attributes)?;
                open.last_mut().ok_or_else(broken)?.children.push(node);
            }
            Event::End(_) => {
                let done = open.pop().ok_or_else(broken)?;
                open.last_mut().ok_or_else(broken)?.children.push(done);
            }
            Event::Text(t) => open.last_mut().ok_or_else(broken)?.text.push_str(&t.unescape().map_err(|_| broken())?),
            Event::CData(t) => open.last_mut().ok_or_else(broken)?.text.push_str(&String::from_utf8_lossy(&t)),
            Event::DocType(_) => return Err(broken()),
            Event::Eof => break,
            _ => {}
        }
    }
    open.pop().filter(|_| open.is_empty()).and_then(|root| root.children.into_iter().next()).ok_or_else(broken)
}

impl Node {
    /// All elements at a path such as `TaxTotal/TaxSubtotal`.
    pub fn all(&self, path: &str) -> Vec<&Node> {
        path.split('/').fold(vec![self], |nodes, step| {
            nodes.iter().flat_map(|n| n.children.iter().filter(move |c| c.name == step)).collect()
        })
    }

    pub fn first(&self, path: &str) -> Option<&Node> {
        self.all(path).into_iter().next()
    }

    pub fn value(&self) -> Option<String> {
        Some(self.text.trim()).filter(|t| !t.is_empty()).map(str::to_string)
    }

    pub fn get(&self, path: &str) -> Option<String> {
        self.all(path).into_iter().find_map(Node::value)
    }

    pub fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }
}
