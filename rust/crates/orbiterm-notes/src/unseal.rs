//! The notes' key as today's Windows app keeps it: `notes.key`, sealed by Electron's safeStorage. Only read, never written.

use crate::key::KeySource;
use crate::store::StoreError;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use std::path::PathBuf;

pub struct SafeStorageKey {
    /// The app's data folder, with `notes.key` and `Local State` in it.
    pub dir: PathBuf,
}

impl KeySource for SafeStorageKey {
    fn load(&self) -> Result<Option<[u8; 32]>, StoreError> {
        let file = match std::fs::read(self.dir.join("notes.key")) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let text = orbiterm_base::dpapi::safe_storage_open(&self.dir, &file).ok_or(StoreError::KeyProtect)?;
        let key = STANDARD.decode(text.trim_ascii()).map_err(|_| StoreError::KeyDamaged)?;
        <[u8; 32]>::try_from(key.as_slice()).map(Some).map_err(|_| StoreError::KeyDamaged)
    }
}
