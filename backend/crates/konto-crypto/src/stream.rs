//! Chunked authenticated encryption for data too large to hold in memory.
//!
//! This is the STREAM construction over AES-256-GCM: fixed-size chunks, each
//! sealed under a nonce made of a random prefix, the chunk number and a "last
//! chunk" flag. Reordering, dropping, truncating at a chunk boundary, appending
//! and altering data therefore all fail authentication. A key must be used for
//! one stream only.

use aes_gcm::aead::stream::{DecryptorBE32, EncryptorBE32};
use aes_gcm::aead::KeyInit;
use aes_gcm::{Aes256Gcm, Key};
use std::io::{self, Read, Write};
use zeroize::Zeroizing;

use crate::dek::Dek;

/// Plaintext bytes per chunk.
pub const CHUNK: usize = 1 << 20;
const TAG: usize = 16;
/// Length of the random nonce prefix.
pub const NONCE_PREFIX: usize = 7;

fn auth_error() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "encrypted stream is damaged or incomplete")
}

/// Encrypting writer. [`finish`](Self::finish) must be called: a stream without
/// its last chunk does not decrypt.
pub struct StreamWriter<W: Write> {
    inner: W,
    cipher: Option<EncryptorBE32<Aes256Gcm>>,
    aad: Vec<u8>,
    buf: Zeroizing<Vec<u8>>,
}

impl<W: Write> StreamWriter<W> {
    /// `aad` is authenticated with every chunk but not written.
    pub fn new(inner: W, key: &Dek, nonce: &[u8; NONCE_PREFIX], aad: Vec<u8>) -> Self {
        let aead = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(key.as_bytes()));
        Self {
            inner,
            cipher: Some(EncryptorBE32::from_aead(aead, nonce.into())),
            aad,
            buf: Zeroizing::new(Vec::with_capacity(CHUNK + TAG)),
        }
    }

    /// Seal the last chunk and return the inner writer.
    pub fn finish(mut self) -> io::Result<W> {
        let cipher = self.cipher.take().ok_or_else(auth_error)?;
        cipher
            .encrypt_last_in_place(&self.aad, &mut *self.buf)
            .map_err(|_| io::Error::other("encryption failed"))?;
        self.inner.write_all(&self.buf)?;
        self.inner.flush()?;
        Ok(self.inner)
    }
}

impl<W: Write> Write for StreamWriter<W> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if data.is_empty() {
            return Ok(0);
        }
        // A full buffer is sealed only once more data arrives, so that the last
        // chunk is always the one `finish` seals.
        if self.buf.len() == CHUNK {
            let cipher = self.cipher.as_mut().ok_or_else(auth_error)?;
            cipher
                .encrypt_next_in_place(&self.aad, &mut *self.buf)
                .map_err(|_| io::Error::other("encryption failed"))?;
            self.inner.write_all(&self.buf)?;
            self.buf.clear();
        }
        let n = data.len().min(CHUNK - self.buf.len());
        self.buf.extend_from_slice(&data[..n]);
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// Decrypting reader. Only authenticated plaintext is ever returned, and end of
/// file is reported only after the genuine last chunk.
pub struct StreamReader<R: Read> {
    inner: R,
    cipher: Option<DecryptorBE32<Aes256Gcm>>,
    aad: Vec<u8>,
    /// Ciphertext read ahead, needed to know whether a chunk is the last one.
    next: Vec<u8>,
    buf: Zeroizing<Vec<u8>>,
    pos: usize,
}

impl<R: Read> StreamReader<R> {
    pub fn new(mut inner: R, key: &Dek, nonce: &[u8; NONCE_PREFIX], aad: Vec<u8>) -> io::Result<Self> {
        let aead = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(key.as_bytes()));
        let next = read_chunk(&mut inner)?;
        Ok(Self {
            inner,
            cipher: Some(DecryptorBE32::from_aead(aead, nonce.into())),
            aad,
            next,
            buf: Zeroizing::new(Vec::new()),
            pos: 0,
        })
    }

    fn advance(&mut self) -> io::Result<()> {
        let following = if self.next.len() == CHUNK + TAG {
            read_chunk(&mut self.inner)?
        } else {
            Vec::new()
        };
        // The cipher is put back only on success, so a failed stream stays failed.
        let mut cipher = self.cipher.take().ok_or_else(auth_error)?;
        self.buf = Zeroizing::new(std::mem::replace(&mut self.next, following));
        self.pos = 0;
        let result = if self.next.is_empty() {
            cipher.decrypt_last_in_place(&self.aad, &mut *self.buf)
        } else {
            let r = cipher.decrypt_next_in_place(&self.aad, &mut *self.buf);
            if r.is_ok() {
                self.cipher = Some(cipher);
            }
            r
        };
        result.map_err(|_| {
            self.buf.clear();
            self.next = vec![0]; // not a valid chunk: later reads fail too
            self.cipher = None;
            auth_error()
        })
    }
}

fn read_chunk(inner: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut out = Vec::with_capacity(CHUNK + TAG);
    inner.take((CHUNK + TAG) as u64).read_to_end(&mut out)?;
    Ok(out)
}

impl<R: Read> Read for StreamReader<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        while self.pos == self.buf.len() {
            if self.cipher.is_none() {
                // Finished cleanly, or failed earlier.
                return if self.next.is_empty() { Ok(0) } else { Err(auth_error()) };
            }
            self.advance()?;
        }
        let n = out.len().min(self.buf.len() - self.pos);
        out[..n].copy_from_slice(&self.buf[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const NONCE: [u8; NONCE_PREFIX] = [9; NONCE_PREFIX];

    fn seal(data: &[u8]) -> Vec<u8> {
        let key = Dek::from_bytes([1; 32]);
        let mut w = StreamWriter::new(Vec::new(), &key, &NONCE, b"head".to_vec());
        w.write_all(data).unwrap();
        w.finish().unwrap()
    }

    fn open(blob: &[u8], aad: &[u8]) -> io::Result<Vec<u8>> {
        let key = Dek::from_bytes([1; 32]);
        let mut out = Vec::new();
        StreamReader::new(blob, &key, &NONCE, aad.to_vec())?.read_to_end(&mut out)?;
        Ok(out)
    }

    #[test]
    fn round_trips_at_chunk_boundaries() {
        for len in [0, 1, CHUNK - 1, CHUNK, CHUNK + 1, 2 * CHUNK, 2 * CHUNK + 5] {
            let data: Vec<u8> = (0..len).map(|i| (i % 251) as u8).collect();
            assert_eq!(open(&seal(&data), b"head").unwrap(), data, "length {len}");
        }
    }

    #[test]
    fn detects_every_kind_of_damage() {
        const C: usize = CHUNK + TAG;
        let blob = seal(&vec![7; 3 * CHUNK]);
        assert!(open(&blob, b"other").is_err(), "header not bound");
        assert!(open(&[], b"head").is_err(), "empty");
        for cut in [1, C, 2 * C, blob.len() - 1] {
            assert!(open(&blob[..cut], b"head").is_err(), "cut at {cut}");
        }
        let mut swapped = blob[C..2 * C].to_vec();
        swapped.extend_from_slice(&blob[..C]);
        swapped.extend_from_slice(&blob[2 * C..]);
        assert!(open(&swapped, b"head").is_err(), "reordered");
        let mut longer = blob.clone();
        longer.push(0);
        assert!(open(&longer, b"head").is_err(), "appended");
        let mut flipped = blob.clone();
        flipped[C + 10] ^= 1;
        assert!(open(&flipped, b"head").is_err(), "flipped");
    }

    #[test]
    fn a_failed_stream_never_reports_a_clean_end() {
        let mut blob = seal(&[7; 100]);
        blob[5] ^= 1;
        let key = Dek::from_bytes([1; 32]);
        let mut r = StreamReader::new(&blob[..], &key, &NONCE, b"head".to_vec()).unwrap();
        let mut b = [0; 10];
        assert!(r.read(&mut b).is_err());
        assert!(r.read(&mut b).is_err());
    }
}
