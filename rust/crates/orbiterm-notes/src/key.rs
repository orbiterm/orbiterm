//! The key the notes are sealed with, and where it is kept.

use crate::store::StoreError;
use crate::util;
use std::path::PathBuf;

/// Where the notes' key lives: this app's own (`KeyFile`), or the one of the app it takes the place of, which is only read.
pub trait KeySource: Send + Sync {
    /// The key, `None` when there is none yet.
    fn load(&self) -> Result<Option<[u8; 32]>, StoreError>;
    /// Keeps a new key, only if there is none yet (two copies of the app starting at once keep one key, not two). False when
    /// another one was there first.
    fn create(&self, _key: &[u8; 32]) -> Result<bool, StoreError> {
        Err(StoreError::ReadOnly)
    }
    /// Keeps the key of notes that come from elsewhere, in the place of one that opens nothing.
    fn replace(&self, _key: &[u8; 32]) -> Result<(), StoreError> {
        Err(StoreError::ReadOnly)
    }
}

/// The key in a file only this user can read: its 32 bytes, on Windows sealed by the system for this user.
pub struct KeyFile {
    pub path: PathBuf,
}

#[cfg(not(windows))]
fn seal_key(key: &[u8; 32]) -> Result<Vec<u8>, StoreError> {
    Ok(key.to_vec())
}

#[cfg(windows)]
fn seal_key(key: &[u8; 32]) -> Result<Vec<u8>, StoreError> {
    orbiterm_base::dpapi::protect(key).ok_or(StoreError::KeyProtect)
}

impl KeySource for KeyFile {
    fn load(&self) -> Result<Option<[u8; 32]>, StoreError> {
        match std::fs::read(&self.path) {
            Ok(b) => {
                // (32 bytes as they are: a trial of before the key was sealed.)
                #[cfg(windows)]
                let b = if b.len() == 32 { b } else { orbiterm_base::dpapi::unprotect(&b).ok_or(StoreError::KeyProtect)? };
                // A file that isn't a key is left as it is: a new key in its place would open none of the notes.
                <[u8; 32]>::try_from(b.as_slice()).map(Some).map_err(|_| StoreError::KeyFile)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    fn create(&self, key: &[u8; 32]) -> Result<bool, StoreError> {
        let dir = self.path.parent().ok_or(StoreError::KeyFile)?;
        orbiterm_base::paths::make_private(dir);
        let part = dir.join(format!(".{}.{}.part", self.path.file_name().and_then(|n| n.to_str()).unwrap_or("key"), util::new_id()));
        orbiterm_base::paths::write_private(&part, &seal_key(key)?)?;
        // A link gives the file its name only while the name is free; a rename would take the other one's place.
        let made = std::fs::hard_link(&part, &self.path);
        let _ = std::fs::remove_file(&part);
        match made {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
            Err(e) => Err(e.into()),
        }
    }

    fn replace(&self, key: &[u8; 32]) -> Result<(), StoreError> {
        orbiterm_base::paths::make_private(self.path.parent().ok_or(StoreError::KeyFile)?);
        Ok(orbiterm_base::paths::write_private(&self.path, &seal_key(key)?)?)
    }
}
