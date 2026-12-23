//! Encryption of the backup files.
//!
//! A file is a header followed by frames. Every frame is one chunk of at most
//! [`CHUNK`] bytes under XChaCha20-Poly1305. The nonce holds a random prefix
//! of the file, the number of the frame and whether it is the last one (the
//! STREAM construction), so frames cannot be moved, dropped or added. The
//! header and the name of the file are authenticated with every frame: a file
//! that was put in the place of another one does not open.

use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305, XNonce,
    aead::{Aead, Payload},
};
use sha2::{Digest, Sha256};

use super::BackupError;

pub(super) const CHUNK: usize = 1024 * 1024;
const TAG: usize = 16;
const MAGIC: &[u8; 8] = b"CTNBKP\x00\x01";
const KEY_ID: usize = 4;
const PREFIX: usize = 19;
const HEADER: usize = MAGIC.len() + KEY_ID + PREFIX;

/// The key that backups are encrypted with. Whoever restores one needs it, so
/// a copy belongs outside the server.
#[derive(Clone)]
pub struct BackupKey {
    id: [u8; KEY_ID],
    cipher: XChaCha20Poly1305,
}

impl std::fmt::Debug for BackupKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "BackupKey({})", self.id())
    }
}

impl BackupKey {
    /// 64 hex digits, for example from `openssl rand -hex 32`. The error does
    /// not repeat the input.
    pub fn parse(raw: &str) -> Result<Self, BackupError> {
        let raw = raw.trim();
        if raw.len() != 64 || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(BackupError::Setup(
                "the backup key must be 64 hex digits, for example from `openssl rand -hex 32`"
                    .into(),
            ));
        }
        let mut key = [0u8; 32];
        for (byte, i) in key.iter_mut().zip((0..64).step_by(2)) {
            *byte = u8::from_str_radix(&raw[i..i + 2], 16).expect("hex digits");
        }
        let mut hash = Sha256::new();
        hash.update(b"contentera-backup-key-id");
        hash.update(key);
        let digest = hash.finalize();
        let mut id = [0u8; KEY_ID];
        id.copy_from_slice(&digest[..KEY_ID]);
        Ok(BackupKey {
            id,
            cipher: XChaCha20Poly1305::new(&key.into()),
        })
    }

    /// Tells keys apart without giving one away.
    pub fn id(&self) -> String {
        hex(&self.id)
    }
}

pub(super) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// What both directions keep track of.
struct Frames {
    cipher: XChaCha20Poly1305,
    /// Header and file name.
    aad: Vec<u8>,
    prefix: [u8; PREFIX],
    next: u32,
}

impl Frames {
    fn new(key: &BackupKey, header: &[u8], name: &str) -> Self {
        let mut prefix = [0u8; PREFIX];
        prefix.copy_from_slice(&header[HEADER - PREFIX..]);
        Frames {
            cipher: key.cipher.clone(),
            aad: [header, name.as_bytes()].concat(),
            prefix,
            next: 0,
        }
    }

    fn nonce(&mut self, last: bool) -> Result<XNonce, BackupError> {
        let mut nonce = [0u8; 24];
        nonce[..PREFIX].copy_from_slice(&self.prefix);
        nonce[PREFIX..23].copy_from_slice(&self.next.to_be_bytes());
        nonce[23] = last.into();
        self.next = self
            .next
            .checked_add(1)
            .ok_or_else(|| BackupError::Setup("the backup file is too large".into()))?;
        Ok(nonce.into())
    }
}

/// Encrypts one file.
pub(super) struct Sealer(Frames);

impl Sealer {
    /// The sealer, and the header that the file starts with.
    pub fn new(key: &BackupKey, name: &str) -> Result<(Self, Vec<u8>), BackupError> {
        let mut prefix = [0u8; PREFIX];
        getrandom::fill(&mut prefix)
            .map_err(|_| BackupError::Setup("no randomness available".into()))?;
        let header = [&MAGIC[..], &key.id, &prefix].concat();
        Ok((Sealer(Frames::new(key, &header, name)), header))
    }

    /// All chunks but the last one must be [`CHUNK`] bytes long.
    pub fn seal(&mut self, chunk: &[u8], last: bool) -> Result<Vec<u8>, BackupError> {
        debug_assert!(chunk.len() == CHUNK || (last && chunk.len() < CHUNK));
        let nonce = self.0.nonce(last)?;
        let payload = Payload {
            msg: chunk,
            aad: &self.0.aad,
        };
        self.0
            .cipher
            .encrypt(&nonce, payload)
            .map_err(|_| BackupError::Setup("the backup could not be encrypted".into()))
    }
}

/// Decrypts one file that arrives in pieces of any size.
pub(super) struct Opener<'a> {
    key: &'a BackupKey,
    name: &'a str,
    frames: Option<Frames>,
    waiting: Vec<u8>,
}

impl<'a> Opener<'a> {
    pub fn new(key: &'a BackupKey, name: &'a str) -> Self {
        Opener {
            key,
            name,
            frames: None,
            waiting: Vec::new(),
        }
    }

    /// The plain bytes that `piece` completes. They are genuine, but the file
    /// is only known to be whole after [`Self::finish`].
    pub fn push(&mut self, piece: &[u8]) -> Result<Vec<u8>, BackupError> {
        self.waiting.extend_from_slice(piece);
        if self.frames.is_none() {
            if self.waiting.len() < HEADER {
                return Ok(Vec::new());
            }
            self.frames = Some(self.start()?);
            self.waiting.drain(..HEADER);
        }
        // A frame is only known not to be the last one when more follows it.
        let mut plain = Vec::new();
        let mut used = 0;
        while self.waiting.len() - used > CHUNK + TAG {
            let frame = used..used + CHUNK + TAG;
            used = frame.end;
            plain.extend(self.open(frame, false)?);
        }
        self.waiting.drain(..used);
        Ok(plain)
    }

    /// The end of the file: the last plain bytes.
    pub fn finish(mut self) -> Result<Vec<u8>, BackupError> {
        self.open(0..self.waiting.len(), true)
    }

    fn start(&self) -> Result<Frames, BackupError> {
        let header = &self.waiting[..HEADER];
        if &header[..MAGIC.len()] != MAGIC {
            return Err(self.damaged("it is not a Contentera backup file"));
        }
        let id = &header[MAGIC.len()..MAGIC.len() + KEY_ID];
        if id != self.key.id {
            return Err(BackupError::WrongKey {
                needed: hex(id),
                given: self.key.id(),
            });
        }
        Ok(Frames::new(self.key, header, self.name))
    }

    fn open(&mut self, frame: std::ops::Range<usize>, last: bool) -> Result<Vec<u8>, BackupError> {
        let Some(frames) = &mut self.frames else {
            return Err(self.damaged("it is too short"));
        };
        let nonce = frames.nonce(last)?;
        let payload = Payload {
            msg: &self.waiting[frame],
            aad: &frames.aad,
        };
        frames
            .cipher
            .decrypt(&nonce, payload)
            .map_err(|_| self.damaged("it was changed or cut off"))
    }

    fn damaged(&self, why: &str) -> BackupError {
        BackupError::Damaged(format!("{}: {why}", self.name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(digit: &str) -> BackupKey {
        BackupKey::parse(&digit.repeat(64)).unwrap()
    }

    fn sealed(data: &[u8], name: &str) -> Vec<u8> {
        let (mut sealer, mut file) = Sealer::new(&key("a"), name).unwrap();
        let mut chunks = data.chunks(CHUNK).peekable();
        if chunks.peek().is_none() {
            file.extend(sealer.seal(&[], true).unwrap());
        }
        while let Some(chunk) = chunks.next() {
            file.extend(sealer.seal(chunk, chunks.peek().is_none()).unwrap());
        }
        file
    }

    fn opened(file: &[u8], key: &BackupKey, name: &str) -> Result<Vec<u8>, BackupError> {
        let mut opener = Opener::new(key, name);
        let mut plain = Vec::new();
        for piece in file.chunks(70_001) {
            plain.extend(opener.push(piece)?);
        }
        plain.extend(opener.finish()?);
        Ok(plain)
    }

    #[test]
    fn a_file_of_any_size_comes_back() {
        for size in [0, 1, CHUNK - 1, CHUNK, CHUNK + 1, 2 * CHUNK] {
            let data: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
            let back = opened(&sealed(&data, "a"), &key("a"), "a").unwrap();
            assert!(back == data, "{size} bytes");
        }
    }

    #[test]
    fn a_changed_file_does_not_open() {
        let data = vec![7u8; 2 * CHUNK + 5];
        let file = sealed(&data, "a");
        let frame = CHUNK + TAG;
        let damaged = |f: &[u8]| matches!(opened(f, &key("a"), "a"), Err(BackupError::Damaged(_)));

        let mut flipped = file.clone();
        flipped[HEADER + 10] ^= 1;
        assert!(damaged(&flipped));
        // Cut off, in a frame, exactly between two frames and in the header.
        assert!(damaged(&file[..file.len() - 1]));
        assert!(damaged(&file[..HEADER + 2 * frame]));
        assert!(damaged(&file[..HEADER]));
        assert!(damaged(&file[..5]));
        // Two frames in the wrong order.
        let mut swapped = file[..HEADER].to_vec();
        swapped.extend(&file[HEADER + frame..HEADER + 2 * frame]);
        swapped.extend(&file[HEADER..HEADER + frame]);
        swapped.extend(&file[HEADER + 2 * frame..]);
        assert!(damaged(&swapped));
        // Another file in its place.
        assert!(matches!(
            opened(&file, &key("a"), "b"),
            Err(BackupError::Damaged(_))
        ));
    }

    #[test]
    fn another_key_is_named_as_the_reason() {
        let err = opened(&sealed(b"x", "a"), &key("b"), "a").unwrap_err();
        assert!(matches!(err, BackupError::WrongKey { .. }), "{err}");
    }

    #[test]
    fn a_key_is_64_hex_digits_and_never_shown() {
        assert!(BackupKey::parse(&format!(" {}\n", "0f".repeat(32))).is_ok());
        for bad in ["", "abc", &"g".repeat(64), &"é".repeat(32)] {
            let err = BackupKey::parse(bad).unwrap_err().to_string();
            assert!(bad.is_empty() || !err.contains(bad));
        }
        assert!(!format!("{:?}", key("a")).contains("aaaa"));
    }
}
