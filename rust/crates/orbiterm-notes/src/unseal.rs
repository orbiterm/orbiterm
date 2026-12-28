//! The notes' key as today's Windows app keeps it: `notes.key`, sealed by Electron's safeStorage. That is AES-256-GCM (`v10`, the
//! nonce, the sealed text) with a key of its own, which `Local State` in the same folder holds sealed by Windows for this user
//! (DPAPI). Only read: neither file is ever written.

use crate::store::{KeySource, StoreError};
use aes_gcm::aead::Aead;
use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use std::path::PathBuf;
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Cryptography::{CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};

pub struct SafeStorageKey {
    /// The app's data folder, with `notes.key` and `Local State` in it.
    pub dir: PathBuf,
}

/// What Windows sealed for this user, opened.
fn unprotect(sealed: &[u8]) -> Option<Vec<u8>> {
    let blob = CRYPT_INTEGER_BLOB { cbData: u32::try_from(sealed.len()).ok()?, pbData: sealed.as_ptr().cast_mut() };
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: `blob` points at `sealed`, which outlives the call and is only read; `out` is filled by it and freed below.
    unsafe {
        if CryptUnprotectData(&blob, std::ptr::null_mut(), std::ptr::null(), std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out) == 0
            || out.pbData.is_null()
        {
            return None;
        }
        let plain = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        std::ptr::write_bytes(out.pbData, 0, out.cbData as usize);
        LocalFree(out.pbData.cast());
        Some(plain)
    }
}

impl SafeStorageKey {
    fn safe_storage(&self) -> Result<Aes256Gcm, StoreError> {
        let state = std::fs::read(self.dir.join("Local State")).map_err(|_| StoreError::KeyProtect)?;
        let state: serde_json::Value = serde_json::from_slice(&state).map_err(|_| StoreError::KeyProtect)?;
        let sealed = state.get("os_crypt").and_then(|o| o.get("encrypted_key")).and_then(serde_json::Value::as_str).ok_or(StoreError::KeyProtect)?;
        let sealed = STANDARD.decode(sealed).map_err(|_| StoreError::KeyProtect)?;
        let key = sealed.strip_prefix(b"DPAPI").and_then(unprotect).ok_or(StoreError::KeyProtect)?;
        Aes256Gcm::new_from_slice(&key).map_err(|_| StoreError::KeyProtect)
    }
}

impl KeySource for SafeStorageKey {
    fn load(&self) -> Result<Option<[u8; 32]>, StoreError> {
        let file = match std::fs::read(self.dir.join("notes.key")) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        // Without the prefix it is from before safeStorage had a key of its own: sealed by Windows itself.
        let text = match file.strip_prefix(b"v10") {
            Some(body) if body.len() > 28 => self.safe_storage()?.decrypt(Nonce::from_slice(&body[..12]), &body[12..]).map_err(|_| StoreError::KeyProtect)?,
            Some(_) => return Err(StoreError::KeyDamaged),
            None => unprotect(&file).ok_or(StoreError::KeyProtect)?,
        };
        let key = STANDARD.decode(text.trim_ascii()).map_err(|_| StoreError::KeyDamaged)?;
        <[u8; 32]>::try_from(key.as_slice()).map(Some).map_err(|_| StoreError::KeyDamaged)
    }

    fn create(&self, _key: &[u8; 32]) -> Result<bool, StoreError> {
        Err(StoreError::ReadOnly)
    }
}
