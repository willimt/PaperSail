#[cfg(windows)]
mod platform {
    use crate::i18n::tr;
    use std::ffi::c_void;

    #[repr(C)]
    struct Blob {
        len: u32,
        data: *mut u8,
    }

    #[link(name = "crypt32")]
    unsafe extern "system" {
        fn CryptProtectData(
            input: *const Blob,
            description: *const u16,
            entropy: *const Blob,
            reserved: *const c_void,
            prompt: *const c_void,
            flags: u32,
            out: *mut Blob,
        ) -> i32;
        fn CryptUnprotectData(
            input: *const Blob,
            description: *mut *mut u16,
            entropy: *const Blob,
            reserved: *const c_void,
            prompt: *const c_void,
            flags: u32,
            out: *mut Blob,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LocalFree(ptr: *mut c_void) -> *mut c_void;
    }

    pub(super) fn protect(
        data: &[u8],
        entropy_bytes: &[u8],
        encode: bool,
    ) -> Result<Vec<u8>, String> {
        use std::ptr::{null, null_mut};
        let len = u32::try_from(data.len()).map_err(|_| tr("数据超出加密大小限制"))?;
        let entropy_len =
            u32::try_from(entropy_bytes.len()).map_err(|_| tr("数据超出加密大小限制"))?;
        let src = Blob {
            len,
            data: data.as_ptr().cast_mut(),
        };
        let entropy = Blob {
            len: entropy_len,
            data: entropy_bytes.as_ptr().cast_mut(),
        };
        let mut dest = Blob {
            len: 0,
            data: null_mut(),
        };
        let ok = unsafe {
            if encode {
                CryptProtectData(&src, null(), &entropy, null(), null(), 1, &mut dest)
            } else {
                CryptUnprotectData(&src, null_mut(), &entropy, null(), null(), 1, &mut dest)
            }
        };
        if ok == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let bytes = if dest.len == 0 {
            Vec::new()
        } else if dest.data.is_null() {
            return Err(tr("系统返回了空的加密缓冲区。").into());
        } else {
            unsafe { std::slice::from_raw_parts(dest.data, dest.len as usize).to_vec() }
        };
        if !dest.data.is_null() {
            unsafe {
                LocalFree(dest.data.cast());
            }
        }
        Ok(bytes)
    }
}

#[cfg(not(windows))]
mod platform {
    use crate::i18n::tr;
    use ring::{
        aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey},
        rand::{SecureRandom, SystemRandom},
    };
    use std::fs::{self, OpenOptions};
    use std::io::Write;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    use std::path::{Path, PathBuf};
    use std::sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    };

    const MAGIC: &[u8; 8] = b"PSAEAD01";
    const NONCE_LEN: usize = 12;

    static CACHED_MASTER_KEY: Mutex<Option<[u8; 32]>> = Mutex::new(None);
    static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

    #[cfg(target_os = "macos")]
    fn os_keychain_master_key() -> Option<[u8; 32]> {
        use std::ffi::CStr;
        unsafe extern "C" {
            fn papersail_macos_keychain_get_or_create(
                service: *const std::ffi::c_char,
                account: *const std::ffi::c_char,
                out_key: *mut u8,
                out_err: *mut *mut std::ffi::c_char,
            ) -> std::ffi::c_int;
            fn papersail_macos_free_str(ptr: *mut std::ffi::c_char);
        }
        let mut key = [0u8; 32];
        let mut err: *mut std::ffi::c_char = std::ptr::null_mut();
        let rc = unsafe {
            papersail_macos_keychain_get_or_create(
                c"com.papersail.reader".as_ptr(),
                c"master-key-v1".as_ptr(),
                key.as_mut_ptr(),
                &mut err,
            )
        };
        if !err.is_null() {
            unsafe {
                let _ = CStr::from_ptr(err);
                papersail_macos_free_str(err);
            }
        }
        (rc == 0).then_some(key)
    }

    #[cfg(target_os = "linux")]
    fn decode_hex_32(text: &str) -> Option<[u8; 32]> {
        let s = text.trim();
        if s.len() != 64 {
            return None;
        }
        let mut out = [0u8; 32];
        for (idx, pair) in s.as_bytes().as_chunks::<2>().0.iter().enumerate() {
            let pair_str = std::str::from_utf8(pair).ok()?;
            out[idx] = u8::from_str_radix(pair_str, 16).ok()?;
        }
        Some(out)
    }

    #[cfg(target_os = "linux")]
    fn encode_hex_32(key: &[u8; 32]) -> String {
        let mut out = String::with_capacity(64);
        for b in key {
            use std::fmt::Write as _;
            let _ = write!(out, "{b:02x}");
        }
        out
    }

    #[cfg(target_os = "linux")]
    fn os_keychain_master_key() -> Option<[u8; 32]> {
        use std::process::{Command, Stdio};
        if let Ok(output) = Command::new("secret-tool")
            .args(["lookup", "service", "papersail", "account", "master-key-v1"])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            && output.status.success()
            && let Ok(text) = std::str::from_utf8(&output.stdout)
            && let Some(key) = decode_hex_32(text)
        {
            return Some(key);
        }

        let mut key = [0u8; 32];
        SystemRandom::new().fill(&mut key).ok()?;
        let hex = encode_hex_32(&key);
        let mut child = Command::new("secret-tool")
            .args([
                "store",
                "--label=PaperSail Master Key",
                "service",
                "papersail",
                "account",
                "master-key-v1",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(hex.as_bytes()).ok()?;
        }
        let status = child.wait().ok()?;
        status.success().then_some(key)
    }

    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    fn os_keychain_master_key() -> Option<[u8; 32]> {
        None
    }

    fn key_file_path() -> Result<PathBuf, String> {
        let dir = crate::preferences::data_dir()?;
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(0o700));
        Ok(dir.join(".master.key"))
    }

    fn read_existing_file_key(path: &Path) -> Option<[u8; 32]> {
        let existing = fs::read(path).ok()?;
        if existing.len() != 32 {
            return None;
        }
        let mut key = [0u8; 32];
        key.copy_from_slice(&existing);
        Some(key)
    }

    pub(super) fn load_or_create_file_key_at(path: &Path) -> Result<[u8; 32], String> {
        if let Some(existing) = read_existing_file_key(path) {
            return Ok(existing);
        }
        let mut key = [0u8; 32];
        SystemRandom::new()
            .fill(&mut key)
            .map_err(|_| tr("无法生成本地加密密钥").to_owned())?;
        let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let tmp = path.with_extension(format!("key.part.{}.{seq}", std::process::id()));
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&tmp)
            .map_err(|e| e.to_string())?;
        let write_res = (|| -> std::io::Result<()> {
            file.write_all(&key)?;
            file.sync_all()
        })();
        drop(file);
        if let Err(err) = write_res {
            let _ = fs::remove_file(&tmp);
            return Err(err.to_string());
        }
        match fs::hard_link(&tmp, path) {
            Ok(()) => {
                let _ = fs::remove_file(&tmp);
                Ok(key)
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                if let Some(existing) = read_existing_file_key(path) {
                    let _ = fs::remove_file(&tmp);
                    return Ok(existing);
                }
                let res = fs::rename(&tmp, path);
                let _ = fs::remove_file(&tmp);
                res.map(|()| key).map_err(|err| err.to_string())
            }
            Err(_) => match OpenOptions::new()
                .create_new(true)
                .write(true)
                .mode(0o600)
                .open(path)
            {
                Ok(mut direct) => {
                    let _ = fs::remove_file(&tmp);
                    direct.write_all(&key).map_err(|e| e.to_string())?;
                    direct.sync_all().map_err(|e| e.to_string())?;
                    Ok(key)
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    if let Some(existing) = read_existing_file_key(path) {
                        let _ = fs::remove_file(&tmp);
                        return Ok(existing);
                    }
                    let res = fs::rename(&tmp, path);
                    let _ = fs::remove_file(&tmp);
                    res.map(|()| key).map_err(|err| err.to_string())
                }
                Err(e) => {
                    let _ = fs::remove_file(&tmp);
                    Err(e.to_string())
                }
            },
        }
    }

    fn load_or_create_file_key() -> Result<[u8; 32], String> {
        let path = key_file_path()?;
        load_or_create_file_key_at(&path)
    }

    fn master_key() -> Result<[u8; 32], String> {
        let mut guard = CACHED_MASTER_KEY.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(key) = *guard {
            return Ok(key);
        }
        if let Ok(path) = key_file_path()
            && let Some(existing) = read_existing_file_key(&path)
        {
            *guard = Some(existing);
            return Ok(existing);
        }
        let key = if let Some(k) = os_keychain_master_key() {
            k
        } else {
            load_or_create_file_key()?
        };
        *guard = Some(key);
        Ok(key)
    }

    pub(super) fn protect(
        data: &[u8],
        entropy_bytes: &[u8],
        encode: bool,
    ) -> Result<Vec<u8>, String> {
        let key_bytes = master_key()?;
        let unbound = UnboundKey::new(&CHACHA20_POLY1305, &key_bytes)
            .map_err(|_| tr("无法初始化本地加密密钥").to_owned())?;
        let key = LessSafeKey::new(unbound);

        if encode {
            let mut nonce_bytes = [0u8; NONCE_LEN];
            SystemRandom::new()
                .fill(&mut nonce_bytes)
                .map_err(|_| tr("无法生成加密随机数").to_owned())?;
            let nonce = Nonce::assume_unique_for_key(nonce_bytes);
            let mut in_out = data.to_vec();
            key.seal_in_place_append_tag(nonce, Aad::from(entropy_bytes), &mut in_out)
                .map_err(|_| tr("本地加密失败").to_owned())?;
            let mut out = Vec::with_capacity(MAGIC.len() + NONCE_LEN + in_out.len());
            out.extend_from_slice(MAGIC);
            out.extend_from_slice(&nonce_bytes);
            out.extend_from_slice(&in_out);
            Ok(out)
        } else {
            let header = MAGIC.len() + NONCE_LEN;
            if data.len() < header || &data[..MAGIC.len()] != MAGIC {
                return Err(tr("本地加密数据格式无效").into());
            }
            let nonce_bytes: [u8; NONCE_LEN] = data[MAGIC.len()..header]
                .try_into()
                .map_err(|_| tr("本地加密数据格式无效").to_owned())?;
            let nonce = Nonce::assume_unique_for_key(nonce_bytes);
            let mut in_out = data[header..].to_vec();
            let plain = key
                .open_in_place(nonce, Aad::from(entropy_bytes), &mut in_out)
                .map_err(|_| tr("本地解密失败").to_owned())?;
            Ok(plain.to_vec())
        }
    }
}

pub(crate) fn protect(data: &[u8], entropy_bytes: &[u8], encode: bool) -> Result<Vec<u8>, String> {
    platform::protect(data, entropy_bytes, encode)
}

pub(crate) fn encrypt(data: &[u8], entropy: &[u8]) -> Result<Vec<u8>, String> {
    protect(data, entropy, true)
}

pub(crate) fn decrypt(data: &[u8], entropy: &[u8]) -> Result<Vec<u8>, String> {
    protect(data, entropy, false)
}

#[cfg(test)]
mod tests {
    use super::{decrypt, encrypt};

    #[test]
    fn dpapi_round_trips_and_rejects_wrong_entropy() {
        let secret = b"sk-test-1234567890";
        let encrypted = encrypt(secret, b"entropy-a").unwrap();
        assert_ne!(encrypted.as_slice(), secret);
        assert_eq!(decrypt(&encrypted, b"entropy-a").unwrap(), secret);
        assert!(decrypt(&encrypted, b"entropy-b").is_err());

        let empty_encrypted = encrypt(b"", b"entropy-a").unwrap();
        assert_eq!(decrypt(&empty_encrypted, b"entropy-a").unwrap(), b"");
    }

    #[cfg(not(windows))]
    #[test]
    fn file_key_creation_is_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".master.key");
        let first = super::platform::load_or_create_file_key_at(&path).unwrap();
        let second = super::platform::load_or_create_file_key_at(&path).unwrap();
        assert_eq!(first, second);
    }
}
