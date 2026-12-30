//! API keys, kept beside the app's own settings and never in the notes folder.
//! Windows encrypts them for this user account; elsewhere they last until the app closes.
use mrkdwn_core::store::private_folder;
use std::{collections::BTreeMap, fs, io, path::{Path, PathBuf}};

#[derive(Default)]
pub struct Keys {
    file: PathBuf,
    /// Service id to key, encrypted and in hex.
    kept: BTreeMap<String, String>,
}

impl Keys {
    pub fn load(data: &Path) -> Keys {
        let file = private_folder(data).join("keys.json");
        let kept = fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Keys { file, kept }
    }

    pub fn has(&self, id: &str) -> bool {
        self.kept.contains_key(id)
    }

    /// Empty when there is none, or when another user's Windows made it.
    pub fn get(&self, id: &str) -> String {
        let read = |hex: &String| {
            let bytes: Option<Vec<u8>> = (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok()).collect();
            String::from_utf8(protect(&bytes?, false)?).ok()
        };
        self.kept.get(id).and_then(read).unwrap_or_default()
    }

    /// Keeps a key, or with an empty one forgets it.
    pub fn set(&mut self, id: &str, key: &str) -> io::Result<()> {
        if key.is_empty() {
            self.kept.remove(id);
        } else {
            let locked = protect(key.as_bytes(), true).ok_or(io::Error::other("Windows could not encrypt it"))?;
            self.kept.insert(id.into(), locked.iter().map(|b| format!("{b:02x}")).collect());
        }
        if cfg!(windows) {
            fs::create_dir_all(self.file.parent().unwrap_or(Path::new("")))?;
            fs::write(&self.file, serde_json::to_vec_pretty(&self.kept)?)?;
        }
        Ok(())
    }
}

#[cfg(not(windows))]
fn protect(bytes: &[u8], _: bool) -> Option<Vec<u8>> {
    Some(bytes.into())
}

/// Locks bytes to this Windows account, or unlocks them.
#[cfg(windows)]
fn protect(bytes: &[u8], lock: bool) -> Option<Vec<u8>> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};
    let input = CRYPT_INTEGER_BLOB { cbData: bytes.len() as u32, pbData: bytes.as_ptr() as *mut u8 };
    let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
    // SAFETY: `input` lives through the call and is only read. Windows fills
    // `out` with a block of its own, which is copied and then given back.
    unsafe {
        let done = if lock {
            CryptProtectData(&input, null(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        } else {
            CryptUnprotectData(&input, null_mut(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        };
        if done == 0 || out.pbData.is_null() {
            return None;
        }
        let result = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData.cast());
        Some(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_come_back_and_are_not_readable() {
        let data = std::env::temp_dir().join(format!("mrkdwn-keys-{}", std::process::id()));
        let mut keys = Keys::load(&data);
        keys.set("openai", "sk-secret-é").unwrap();
        assert_eq!(keys.get("openai"), "sk-secret-é");
        if cfg!(windows) {
            let file = fs::read_to_string(private_folder(&data).join("keys.json")).unwrap();
            let plain: String = "sk-secret".bytes().map(|b| format!("{b:02x}")).collect();
            assert!(!file.contains(&plain) && !file.contains("sk-secret"));
            assert_eq!(Keys::load(&data).get("openai"), "sk-secret-é");
        }
        keys.set("openai", "").unwrap();
        assert!(!keys.has("openai") && keys.get("openai").is_empty());
        fs::remove_dir_all(&data).ok();
    }
}
