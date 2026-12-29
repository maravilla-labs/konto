use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use chrono::{DateTime, Utc};
use konto_crypto::password::{unwrap_dek, wrap_dek, KdfParams};
use konto_crypto::stream::{StreamReader, StreamWriter, NONCE_PREFIX};
use konto_crypto::{CryptoError, Dek};
use rand::TryRngCore;
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::Path;
use zeroize::Zeroizing;

use crate::error::{BackupError, Result};

const MAGIC: &[u8; 8] = b"KONTOBAK";
const VERSION: u16 = 1;
const MAX_HEADER: u32 = 4096;
const MAX_MANIFEST: u32 = 64 * 1024;
/// Uploaded files are held in memory one at a time; the app accepts 10 MB.
pub(crate) const MAX_FILE: u64 = 256 * 1024 * 1024;

/// Readable without the password; holds nothing about the contents.
#[derive(Serialize, Deserialize)]
struct Header {
    kdf: KdfParams,
    wrapped_key: String,
    nonce: String,
}

/// First record of the encrypted stream.
#[derive(Serialize, Deserialize)]
pub(crate) struct Manifest {
    pub created_at: DateTime<Utc>,
    pub app_version: String,
    pub company: Option<String>,
    /// Key of the SQLCipher snapshot in this backup (hex).
    pub db_key: Zeroizing<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Database = 1,
    /// A file from the encrypted uploads directory.
    Upload = 2,
    /// A file from the directory served as `/uploads` (logo, avatars).
    Public = 3,
    End = 4,
}

pub(crate) type Writer = StreamWriter<BufWriter<File>>;
pub(crate) type Reader = StreamReader<BufReader<File>>;

fn damaged(what: &str) -> BackupError {
    BackupError::Damaged(what.to_string())
}

fn json(value: &impl Serialize) -> Result<Zeroizing<Vec<u8>>> {
    serde_json::to_vec(value).map(Zeroizing::new).map_err(|e| BackupError::Io(e.into()))
}

pub(crate) fn begin(file: File, password: &str, manifest: &Manifest) -> Result<Writer> {
    let key = Dek::generate()?;
    let mut nonce = [0u8; NONCE_PREFIX];
    rand::rngs::OsRng
        .try_fill_bytes(&mut nonce)
        .map_err(|e| CryptoError::InvalidKeyMaterial(format!("rng failure: {e}")))?;
    let kdf = KdfParams::new_random()?;
    let wrapped_key = STANDARD.encode(wrap_dek(&key, password, &kdf)?);
    let header = json(&Header { kdf, wrapped_key, nonce: STANDARD.encode(nonce) })?;

    let mut prefix = MAGIC.to_vec();
    prefix.extend_from_slice(&VERSION.to_le_bytes());
    prefix.extend_from_slice(&(header.len() as u32).to_le_bytes());
    prefix.extend_from_slice(&header);
    let mut out = BufWriter::new(file);
    out.write_all(&prefix)?;

    let mut out = StreamWriter::new(out, &key, &nonce, prefix);
    let manifest = json(manifest)?;
    out.write_all(&(manifest.len() as u32).to_le_bytes())?;
    out.write_all(&manifest)?;
    Ok(out)
}

/// Check the password and read the manifest. Everything after it is still
/// unread, so this alone does not show that the backup is complete.
pub(crate) fn open(path: &Path, password: &str) -> Result<(Reader, Manifest)> {
    let mut file = BufReader::new(File::open(path).map_err(BackupError::Io)?);
    let mut fixed = [0u8; 14];
    file.read_exact(&mut fixed).map_err(|_| BackupError::NotABackup)?;
    if &fixed[..8] != MAGIC {
        return Err(BackupError::NotABackup);
    }
    if u16::from_le_bytes([fixed[8], fixed[9]]) != VERSION {
        return Err(BackupError::TooNew);
    }
    let len = u32::from_le_bytes([fixed[10], fixed[11], fixed[12], fixed[13]]);
    if len > MAX_HEADER {
        return Err(damaged("header size"));
    }
    let mut prefix = fixed.to_vec();
    prefix.resize(14 + len as usize, 0);
    file.read_exact(&mut prefix[14..])?;

    let header: Header = serde_json::from_slice(&prefix[14..]).map_err(|_| damaged("header"))?;
    header.kdf.check_untrusted().map_err(|_| damaged("key derivation parameters"))?;
    let wrapped = STANDARD.decode(&header.wrapped_key).map_err(|_| damaged("header"))?;
    let nonce: [u8; NONCE_PREFIX] = STANDARD
        .decode(&header.nonce)
        .ok()
        .and_then(|n| n.try_into().ok())
        .ok_or_else(|| damaged("header"))?;
    let key = unwrap_dek(&wrapped, password, &header.kdf)?;

    let mut reader = StreamReader::new(file, &key, &nonce, prefix)?;
    let len = u32::from_le_bytes(read_array(&mut reader)?);
    if len > MAX_MANIFEST {
        return Err(damaged("manifest size"));
    }
    let mut manifest = Zeroizing::new(vec![0; len as usize]);
    reader.read_exact(&mut manifest)?;
    let manifest = serde_json::from_slice(&manifest).map_err(|_| damaged("manifest"))?;
    Ok((reader, manifest))
}

fn read_array<const N: usize>(reader: &mut impl Read) -> Result<[u8; N]> {
    let mut out = [0; N];
    reader.read_exact(&mut out)?;
    Ok(out)
}

/// Write one record. `data` must yield exactly `size` bytes.
pub(crate) fn write_entry(
    out: &mut Writer,
    kind: Kind,
    path: &str,
    size: u64,
    data: &mut impl Read,
) -> Result<()> {
    let path_len = u16::try_from(path.len()).map_err(|_| damaged("path too long"))?;
    out.write_all(&[kind as u8])?;
    out.write_all(&path_len.to_le_bytes())?;
    out.write_all(path.as_bytes())?;
    out.write_all(&size.to_le_bytes())?;
    if std::io::copy(&mut data.take(size), out)? != size {
        return Err(damaged("a file changed while it was being read"));
    }
    Ok(())
}

/// Read every record to the authenticated end of the stream. `visit` gets the
/// kind, path, size and a reader limited to the record. Returns the number of
/// records before the end marker.
pub(crate) fn read_entries(
    mut reader: Reader,
    mut visit: impl FnMut(Kind, &str, u64, &mut dyn Read) -> Result<()>,
) -> Result<u64> {
    let mut count = 0u64;
    loop {
        let [kind] = read_array(&mut reader)?;
        let path_len = u16::from_le_bytes(read_array(&mut reader)?);
        let mut path = vec![0; path_len as usize];
        reader.read_exact(&mut path)?;
        let path = String::from_utf8(path).map_err(|_| damaged("file name"))?;
        let size = u64::from_le_bytes(read_array(&mut reader)?);
        let kind = match kind {
            1 => Kind::Database,
            2 => Kind::Upload,
            3 => Kind::Public,
            4 => Kind::End,
            _ => return Err(damaged("unknown record")),
        };
        if kind == Kind::End {
            // The end marker carries the record count in its size field.
            if size != count {
                return Err(damaged("record count"));
            }
            if reader.read(&mut [0])? != 0 {
                return Err(damaged("data after the end"));
            }
            return Ok(count);
        }
        let mut data = (&mut reader).take(size);
        visit(kind, &path, size, &mut data)?;
        if data.limit() != 0 {
            return Err(damaged("record size"));
        }
        count += 1;
    }
}

pub(crate) fn finish(mut out: Writer, count: u64) -> Result<File> {
    out.write_all(&[Kind::End as u8, 0, 0])?;
    out.write_all(&count.to_le_bytes())?;
    let file = out.finish()?.into_inner().map_err(|e| BackupError::Io(e.into_error()))?;
    file.sync_all()?;
    Ok(file)
}
