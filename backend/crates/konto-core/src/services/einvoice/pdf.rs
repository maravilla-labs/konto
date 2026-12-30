//! The XML a ZUGFeRD or Factur-X invoice carries inside its PDF.

use konto_common::error::AppError;
use lopdf::{Document, Object};

/// Names the standards give the attachment.
const NAMES: [&str; 3] = ["factur-x.xml", "zugferd-invoice.xml", "xrechnung.xml"];

fn text(object: &Object) -> Option<String> {
    let Object::String(bytes, _) = object else { return None };
    Some(match bytes.strip_prefix(&[0xfe, 0xff]) {
        Some(wide) => {
            let units: Vec<u16> = wide.chunks_exact(2).map(|p| u16::from_be_bytes([p[0], p[1]])).collect();
            String::from_utf16_lossy(&units)
        }
        None => String::from_utf8_lossy(bytes).into_owned(),
    })
}

pub fn embedded_invoice(data: &[u8]) -> Result<Vec<u8>, AppError> {
    let none = || AppError::Validation("This PDF holds no e-invoice".into());
    let document = Document::load_mem(data).map_err(|_| AppError::Validation("This PDF cannot be read".into()))?;
    for object in document.objects.values() {
        let Ok(spec) = object.as_dict() else { continue };
        let name = [b"UF".as_slice(), b"F"].iter().find_map(|key| spec.get(key).ok().and_then(text));
        let is_invoice = name.is_some_and(|n| NAMES.contains(&n.to_ascii_lowercase().as_str()));
        if !is_invoice {
            continue;
        }
        let resolve = |o: &Object| document.dereference(o).map(|(_, o)| o.clone()).ok();
        let file = spec.get(b"EF").ok().and_then(resolve);
        let stream = file.as_ref().and_then(|f| f.as_dict().ok()).and_then(|f| f.get(b"F").ok()).and_then(resolve);
        if let Some(Object::Stream(stream)) = stream {
            let content = match stream.dict.has(b"Filter") {
                true => stream.decompressed_content().map_err(|_| none())?,
                false => stream.content.clone(),
            };
            return Ok(content);
        }
    }
    Err(none())
}
