//! Finds the XML a ZUGFeRD or Factur-X invoice carries inside its PDF.
//!
//! The PDF is not parsed: no objects, dictionaries or cross references, so
//! nothing the file claims about itself is believed. An attached file is always
//! a stream of its own, plain or deflated, and that is all that is looked at.
//! Whatever is packed another way is not found, and the sender's XML file is
//! asked for instead.
//!
//! The work is bounded by three numbers: the streams looked at, the bytes of
//! theirs read, and the bytes unpacked from all of them together.

use std::io::Read;

use flate2::read::ZlibDecoder;
use konto_common::error::AppError;

use super::LARGEST_XML;

const MOST_STREAMS: usize = 2000;
const UNPACKED_IN_ALL: usize = 24 * 1024 * 1024;
/// Enough to tell XML from pictures, fonts and page content.
const GLANCE: usize = 512;
/// What the root of an invoice, in either syntax, is recognised by.
const MARKS: [&[u8]; 3] = [b"CrossIndustryInvoice", b"xsd:Invoice-2", b"xsd:CreditNote-2"];

fn refuse(why: &str) -> AppError {
    AppError::Validation(why.into())
}

fn position(data: &[u8], word: &[u8]) -> Option<usize> {
    data.windows(word.len()).position(|w| w == word)
}

/// The bytes of each stream: after the keyword and its line end, up to the next
/// `endstream`.
fn streams(data: &[u8]) -> impl Iterator<Item = Option<&[u8]>> {
    data.windows(6).enumerate().filter_map(move |(at, word)| {
        if word != b"stream" || data[..at].ends_with(b"end") {
            return None;
        }
        let after = &data[at + 6..];
        let spaces = after.iter().take_while(|b| **b == b' ').count();
        let body = match &after[spaces..] {
            [b'\r', b'\n', body @ ..] | [b'\n', body @ ..] | [b'\r', body @ ..] => body,
            _ => return None,
        };
        Some(position(body, b"endstream").map(|end| &body[..end]))
    })
}

fn starts_like_xml(data: &[u8]) -> bool {
    let data = data.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(data);
    data.trim_ascii_start().starts_with(b"<")
}

fn deflated(body: &[u8]) -> bool {
    matches!(body, [first @ 0x78, second, ..] if (u16::from(*first) * 256 + u16::from(*second)) % 31 == 0)
}

/// The XML in a stream, if it starts like XML. Never holds more than the largest
/// XML file, and counts everything it unpacks against `budget`.
fn xml_in(body: &[u8], budget: &mut usize) -> Result<Option<Vec<u8>>, AppError> {
    let mut content: Box<dyn Read + '_> = match deflated(body) {
        true => Box::new(ZlibDecoder::new(body)),
        false => Box::new(body),
    };
    let mut out = Vec::new();
    // A stream that turns out broken is not an invoice.
    if content.by_ref().take(GLANCE as u64).read_to_end(&mut out).is_err() || !starts_like_xml(&out) {
        *budget = budget.checked_sub(out.len()).ok_or_else(too_much)?;
        return Ok(None);
    }
    let most = (LARGEST_XML + 1 - out.len()).min(*budget);
    let whole = content.take(most as u64).read_to_end(&mut out).is_ok();
    *budget = budget.checked_sub(out.len()).ok_or_else(too_much)?;
    if out.len() > LARGEST_XML {
        return Err(refuse("The e-invoice inside this PDF is too large"));
    }
    let marked = MARKS.iter().any(|mark| position(&out, mark).is_some());
    Ok((whole && marked).then_some(out))
}

fn too_much() -> AppError {
    refuse("This PDF unpacks to too much for an invoice")
}

pub fn embedded_invoice(data: &[u8]) -> Result<Vec<u8>, AppError> {
    let too_many = || refuse("This PDF has too many parts for an invoice");
    let mut budget = UNPACKED_IN_ALL;
    // Streams of a real file do not overlap, so together they are no longer than it.
    let mut unread = data.len();
    let mut found: Option<Vec<u8>> = None;
    for (count, body) in streams(data).enumerate() {
        let body = body.filter(|_| count < MOST_STREAMS).ok_or_else(too_many)?;
        unread = unread.checked_sub(body.len()).ok_or_else(too_many)?;
        let Some(xml) = xml_in(body, &mut budget)? else { continue };
        let xml = xml.trim_ascii_end();
        match &found {
            Some(first) if first != xml => {
                return Err(refuse("This PDF holds more than one e-invoice. Use the XML file"));
            }
            _ => found = Some(xml.to_vec()),
        }
    }
    found.ok_or(AppError::Refused {
        code: "einvoice_no_xml",
        message: "No e-invoice could be read from this PDF. Ask the sender for the XML file.".into(),
    })
}
