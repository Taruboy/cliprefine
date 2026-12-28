//! Protects secrets with Windows DPAPI, scoped to the current user.

use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
};

/// Output buffer that Windows allocates and we must free.
struct LocalBlob(CRYPT_INTEGER_BLOB);

impl LocalBlob {
    fn to_vec(&self) -> Vec<u8> {
        if self.0.pbData.is_null() {
            return Vec::new();
        }
        // SAFETY: Windows filled pbData with cbData bytes, and they live until drop.
        unsafe { std::slice::from_raw_parts(self.0.pbData, self.0.cbData as usize) }.to_vec()
    }
}

impl Drop for LocalBlob {
    fn drop(&mut self) {
        if !self.0.pbData.is_null() {
            // SAFETY: pbData came from CryptProtectData/CryptUnprotectData and is freed once.
            unsafe {
                let _ = LocalFree(HLOCAL(self.0.pbData.cast()));
            }
        }
    }
}

/// DPAPI only reads the input, although its signature takes a mutable pointer.
fn input_blob(data: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr().cast_mut(),
    }
}

pub fn protect(data: &[u8]) -> windows::core::Result<Vec<u8>> {
    let mut out = LocalBlob(CRYPT_INTEGER_BLOB::default());
    // SAFETY: both blobs outlive the call.
    unsafe {
        CryptProtectData(
            &input_blob(data),
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out.0,
        )?;
    }
    Ok(out.to_vec())
}

pub fn unprotect(data: &[u8]) -> windows::core::Result<Vec<u8>> {
    let mut out = LocalBlob(CRYPT_INTEGER_BLOB::default());
    // SAFETY: both blobs outlive the call.
    unsafe {
        CryptUnprotectData(
            &input_blob(data),
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out.0,
        )?;
    }
    Ok(out.to_vec())
}

pub fn random_key() -> Result<[u8; 32], getrandom::Error> {
    let mut key = [0; 32];
    getrandom::fill(&mut key)?;
    Ok(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protect_round_trips_and_hides_data() {
        let sealed = protect(b"PLAINTEXTMARKER").unwrap();
        assert!(!sealed.windows(15).any(|w| w == b"PLAINTEXTMARKER"));
        assert_eq!(unprotect(&sealed).unwrap(), b"PLAINTEXTMARKER");
    }

    #[test]
    fn unprotect_rejects_damaged_data() {
        let mut sealed = protect(b"secret").unwrap();
        let last = sealed.len() - 1;
        sealed[last] ^= 0xff;
        assert!(unprotect(&sealed).is_err());
        assert!(unprotect(&[]).is_err());
    }

    #[test]
    fn random_keys_differ() {
        assert_ne!(random_key().unwrap(), random_key().unwrap());
    }
}
