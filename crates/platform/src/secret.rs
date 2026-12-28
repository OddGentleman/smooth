//! Things that must not lie around readable, such as a key. Windows encrypts them for this user on
//! this computer; a copy of the file is worth nothing elsewhere.
use std::path::Path;
use windows::core::*;
use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::Cryptography::*;

/// Whatever else asks Windows to open it does not get it by accident.
const SALT: &[u8] = b"Smooth";

fn blob(b: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB { cbData: b.len() as u32, pbData: b.as_ptr() as *mut u8 }
}
fn through(f: impl FnOnce(&mut CRYPT_INTEGER_BLOB) -> Result<()>) -> Result<Vec<u8>> {
    unsafe {
        let mut out = CRYPT_INTEGER_BLOB::default();
        f(&mut out)?;
        let bytes = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
        let v = bytes.to_vec();
        // The memory goes back to Windows, the secret does not.
        bytes.iter_mut().for_each(|b| std::ptr::write_volatile(b, 0));
        let _ = LocalFree(Some(HLOCAL(out.pbData as _)));
        Ok(v)
    }
}

pub fn save(path: &Path, text: &str) -> std::io::Result<()> {
    let sealed = through(|out| unsafe { CryptProtectData(&blob(text.as_bytes()), None, Some(&blob(SALT)), None, None, CRYPTPROTECT_UI_FORBIDDEN, out) })?;
    smooth_core::store::write_atomic(path, &sealed)
}
/// `None` also when it was written by somebody else.
pub fn load(path: &Path) -> Option<String> {
    let sealed = std::fs::read(path).ok().filter(|b| !b.is_empty())?;
    let open = through(|out| unsafe { CryptUnprotectData(&blob(&sealed), None, Some(&blob(SALT)), None, None, CRYPTPROTECT_UI_FORBIDDEN, out) }).ok()?;
    String::from_utf8(open).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_secret_comes_back_and_cannot_be_read_from_the_file() {
        let p = std::env::temp_dir().join(format!("smooth-secret-{}", std::process::id()));
        assert_eq!(load(&p), None);
        save(&p, "not-a-real-key-żółć").unwrap();
        assert_eq!(load(&p).as_deref(), Some("not-a-real-key-żółć"));
        let raw = std::fs::read(&p).unwrap();
        assert!(!raw.windows(8).any(|w| w == b"not-a-re"));
        std::fs::write(&p, "something else").unwrap();
        assert_eq!(load(&p), None);
        let _ = std::fs::remove_file(p);
    }
}
