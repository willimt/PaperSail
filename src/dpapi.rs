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

pub(crate) fn protect(data: &[u8], entropy_bytes: &[u8], encode: bool) -> Result<Vec<u8>, String> {
    use std::ptr::{null, null_mut};
    let len = u32::try_from(data.len()).map_err(|_| tr("数据超出加密大小限制"))?;
    let entropy_len = u32::try_from(entropy_bytes.len()).map_err(|_| tr("数据超出加密大小限制"))?;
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
}
