//! The XML a ZUGFeRD or Factur-X invoice carries inside its PDF.

use konto_common::error::AppError;
use lopdf::{Document, LoadOptions, Object};

use super::LARGEST_XML;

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

/// Streams a PDF is made of. The few it takes to read the file are unpacked
/// while loading, each within this bound; together with the number of streams it
/// keeps a small file from filling the memory.
const LARGEST_STRUCTURE: usize = 1024 * 1024;
const MOST_STREAMS: usize = 600;

fn refuse(why: &str) -> AppError {
    AppError::Validation(why.into())
}

pub fn embedded_invoice(data: &[u8]) -> Result<Vec<u8>, AppError> {
    let streams = data.windows(9).filter(|w| w == b"endstream").count();
    if streams > MOST_STREAMS {
        return Err(refuse("This PDF has too many parts for an invoice"));
    }
    // A broken file must not take the program down with it.
    std::panic::catch_unwind(|| extract(data)).unwrap_or_else(|_| Err(refuse("This PDF cannot be read")))
}

fn extract(data: &[u8]) -> Result<Vec<u8>, AppError> {
    let none = || refuse("This PDF holds no e-invoice");
    let too_large = || refuse("The e-invoice inside this PDF is too large");
    let options = LoadOptions::with_max_decompressed_size(LARGEST_STRUCTURE);
    let document = Document::load_mem_with_options(data, options).map_err(|_| refuse("This PDF cannot be read"))?;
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
            return match stream.dict.has(b"Filter") {
                true => stream.decompressed_content_with_limit(LARGEST_XML).map_err(|_| too_large()),
                false if stream.content.len() <= LARGEST_XML => Ok(stream.content.clone()),
                false => Err(too_large()),
            };
        }
    }
    Err(none())
}
