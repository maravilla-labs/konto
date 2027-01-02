//! Looks over a PDF from a stranger before it is parsed. Everything is counted
//! from the bytes, so nothing is built from a file that is refused.

use std::io::Read;

use flate2::read::{DeflateDecoder, ZlibDecoder};
use konto_common::error::AppError;

/// What all streams of the file would unpack to, together.
const UNPACKED_IN_ALL: u64 = 48 * 1024 * 1024;
const MOST_STREAMS: usize = 600;
/// Objects, entries of the cross reference, and objects packed into streams.
const MOST_OBJECTS: u64 = 20_000;

fn refuse(why: &str) -> AppError {
    AppError::Validation(why.into())
}

fn too_many() -> AppError {
    refuse("This PDF has too many parts for an invoice")
}

/// PDF names may write any character as `#xx`.
fn unescaped(data: &[u8]) -> Vec<u8> {
    let hex = |b: Option<&u8>| b.and_then(|b| char::from(*b).to_digit(16));
    let mut out = Vec::with_capacity(data.len());
    let mut at = 0;
    while let Some(&byte) = data.get(at) {
        match (byte, hex(data.get(at + 1)), hex(data.get(at + 2))) {
            (b'#', Some(high), Some(low)) => {
                out.push((high * 16 + low) as u8);
                at += 3;
            }
            _ => {
                out.push(byte);
                at += 1;
            }
        }
    }
    out
}

fn find<'a>(data: &'a [u8], word: &'a [u8]) -> impl Iterator<Item = usize> + 'a {
    data.windows(word.len()).enumerate().filter(move |(_, w)| *w == word).map(|(at, _)| at)
}

/// The count at the start of `data`. `Err` if it is too large or points at
/// another object; `Ok(0)` if no number stands there.
fn count(data: &[u8]) -> Result<u64, AppError> {
    let rest = data.trim_ascii_start();
    let digits = rest.iter().take_while(|b| b.is_ascii_digit()).count();
    if digits == 0 {
        return Ok(0);
    }
    let value = std::str::from_utf8(&rest[..digits]).ok().and_then(|d| d.parse().ok()).ok_or_else(too_many)?;
    let mut next = rest[digits..].split(u8::is_ascii_whitespace).filter(|w| !w.is_empty());
    let reference = next.next().is_some_and(|w| w.iter().all(u8::is_ascii_digit))
        && next.next().is_some_and(|w| w.starts_with(b"R"));
    if reference || value > MOST_OBJECTS {
        return Err(too_many());
    }
    Ok(value)
}

/// Where a key stands, not one that merely begins like it (`/Indexed`).
fn keys<'a>(data: &'a [u8], key: &'a [u8]) -> impl Iterator<Item = &'a [u8]> + 'a {
    find(data, key)
        .map(move |at| &data[at + key.len()..])
        .filter(|after| !after.first().is_some_and(u8::is_ascii_alphanumeric))
}

/// `/Size` and `/Index` of a cross reference announce how much a reader sets up.
fn check_sizes(dictionary: &[u8]) -> Result<(), AppError> {
    for after in keys(dictionary, b"/Size") {
        count(after)?;
    }
    for after in keys(dictionary, b"/Index") {
        let Some(list) = after.trim_ascii_start().strip_prefix(b"[") else { return Err(too_many()) };
        let list = list.split(|b| *b == b']').next().unwrap_or_default();
        for value in list.split(u8::is_ascii_whitespace).filter(|w| !w.is_empty()) {
            count(value)?;
        }
    }
    Ok(())
}

/// Objects written plainly, entries of cross reference tables, and trailers.
fn check_counts(names: &[u8]) -> Result<(), AppError> {
    let plain = find(names, b" obj").count() as u64;
    let entries = (find(names, b" 00000 n").count() + find(names, b" 00000 f").count()) as u64;
    if plain > MOST_OBJECTS || entries > MOST_OBJECTS {
        return Err(too_many());
    }
    for at in find(names, b"trailer") {
        let rest = &names[at..];
        let end = find(rest, b"startxref").next().unwrap_or(rest.len());
        check_sizes(&rest[..end])?;
    }
    Ok(())
}

fn unpacked(reader: impl Read, most: u64) -> u64 {
    // A broken stream counts with what it gave before it broke.
    let mut taken = reader.take(most + 1);
    let mut buffer = [0u8; 8192];
    let mut total = 0;
    while let Ok(read @ 1..) = taken.read(&mut buffer) {
        total += read as u64;
    }
    total
}

pub fn check(data: &[u8]) -> Result<(), AppError> {
    let names = unescaped(data);
    if find(&names, b"/Encrypt").next().is_some() {
        return Err(refuse("This PDF is encrypted"));
    }
    check_counts(&names)?;
    let mut streams = 0;
    let mut packed = 0;
    let mut budget = UNPACKED_IN_ALL;
    for at in find(data, b"stream") {
        if data[..at].ends_with(b"end") {
            continue;
        }
        let after = &data[at + 6..];
        let spaces = after.iter().take_while(|b| **b == b' ').count();
        let body = match &after[spaces..] {
            [b'\r', b'\n', body @ ..] | [b'\n', body @ ..] | [b'\r', body @ ..] => body,
            _ => continue,
        };
        streams += 1;
        if streams > MOST_STREAMS {
            return Err(too_many());
        }
        let start = data[..at].windows(4).rposition(|w| w == b" obj").unwrap_or(0);
        packed += check_structure(&unescaped(&data[start..at]))?;
        if packed > MOST_OBJECTS {
            return Err(too_many());
        }
        let size = unpacked(ZlibDecoder::new(body), budget).max(unpacked(DeflateDecoder::new(body), budget));
        budget = budget.checked_sub(size).ok_or_else(|| refuse("This PDF unpacks to too much for an invoice"))?;
    }
    Ok(())
}

/// The structure streams are unpacked while the file loads. They may use one
/// plain filter only, so that what is counted here is what will be built.
fn check_structure(dictionary: &[u8]) -> Result<u64, AppError> {
    let has = |key: &[u8]| keys(dictionary, key).next().is_some();
    // A cross reference stream is known by `/W`, whatever it calls itself.
    if !(has(b"/ObjStm") || has(b"/XRef") || has(b"/W")) {
        return Ok(0);
    }
    check_sizes(dictionary)?;
    let mut packed = 0;
    for after in keys(dictionary, b"/N") {
        packed += count(after)?;
    }
    let plain = |value: &[u8]| match value.strip_prefix(b"[") {
        Some(list) => list
            .trim_ascii_start()
            .strip_prefix(b"/FlateDecode")
            .is_some_and(|rest| rest.trim_ascii_start().starts_with(b"]")),
        None => value.starts_with(b"/FlateDecode"),
    };
    let mut filters = find(dictionary, b"/Filter").map(|at| dictionary[at + 7..].trim_ascii_start());
    match (filters.next(), filters.next()) {
        (None, _) => Ok(packed),
        (Some(value), None) if plain(value) => Ok(packed),
        _ => Err(refuse("This PDF is packed in a way that is not accepted")),
    }
}
