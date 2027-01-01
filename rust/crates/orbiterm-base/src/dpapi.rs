//! What Windows seals for the user who is signed in (DPAPI), and what Electron's safeStorage sealed with a key it keeps that way.

use aes_gcm::aead::Aead;
use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use std::path::Path;
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData};

fn run(input: &[u8], seal: bool) -> Option<Vec<u8>> {
    let blob = CRYPT_INTEGER_BLOB { cbData: u32::try_from(input.len()).ok()?, pbData: input.as_ptr().cast_mut() };
    let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
    // SAFETY: the in blob borrows `input` for the call and is only read; the out blob is Windows' own allocation, copied and freed.
    unsafe {
        let ok = if seal {
            CryptProtectData(&blob, std::ptr::null(), std::ptr::null(), std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        } else {
            CryptUnprotectData(&blob, std::ptr::null_mut(), std::ptr::null(), std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        };
        if ok == 0 || out.pbData.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        std::ptr::write_bytes(out.pbData, 0, out.cbData as usize);
        LocalFree(out.pbData.cast());
        Some(bytes)
    }
}

pub fn protect(data: &[u8]) -> Option<Vec<u8>> {
    run(data, true)
}

pub fn unprotect(data: &[u8]) -> Option<Vec<u8>> {
    run(data, false)
}

/// What an Electron app's safeStorage sealed: `v10`, a nonce and the bytes, under the key its `Local State` in `dir` holds sealed.
/// Without the prefix it is from before there was such a key: sealed by Windows itself.
pub fn safe_storage_open(dir: &Path, sealed: &[u8]) -> Option<Vec<u8>> {
    let Some(body) = sealed.strip_prefix(b"v10") else { return unprotect(sealed) };
    let state: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join("Local State")).ok()?).ok()?;
    let key = STANDARD.decode(state.get("os_crypt")?.get("encrypted_key")?.as_str()?).ok()?;
    let key = Aes256Gcm::new_from_slice(&unprotect(key.strip_prefix(b"DPAPI")?)?).ok()?;
    key.decrypt(Nonce::from_slice(body.get(..12)?), body.get(12..)?).ok()
}
