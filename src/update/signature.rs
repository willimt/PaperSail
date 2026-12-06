use crate::i18n::tr;
use sha2::{Digest, Sha256};
use windows::Win32::Security::Cryptography::{
    BCRYPT_ALG_HANDLE, BCRYPT_ECCKEY_BLOB, BCRYPT_ECCPUBLIC_BLOB, BCRYPT_ECDSA_P256_ALGORITHM,
    BCRYPT_ECDSA_PUBLIC_P256_MAGIC, BCRYPT_FLAGS, BCRYPT_KEY_HANDLE,
    BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS, BCryptCloseAlgorithmProvider, BCryptDestroyKey,
    BCryptImportKeyPair, BCryptOpenAlgorithmProvider, BCryptVerifySignature,
};
use windows::core::PCWSTR;

const P256_SPKI_PREFIX: [u8; 26] = [
    0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08, 0x2a,
    0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00,
];

pub(super) fn configured_public_key() -> Option<&'static str> {
    option_env!("PAPERSAIL_UPDATE_PUBKEY").filter(|value| !value.is_empty())
}

pub(super) fn validate_public_key(public_key_b64: &str) -> Result<(), String> {
    ecc_public_blob(public_key_b64).map(|_| ())
}

struct AlgHandle(BCRYPT_ALG_HANDLE);
impl Drop for AlgHandle {
    fn drop(&mut self) {
        unsafe {
            let _ = BCryptCloseAlgorithmProvider(self.0, 0);
        }
    }
}

struct KeyHandle(BCRYPT_KEY_HANDLE);
impl Drop for KeyHandle {
    fn drop(&mut self) {
        unsafe {
            let _ = BCryptDestroyKey(self.0);
        }
    }
}

fn decode_base64(input: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut acc = 0u32;
    let mut bits = 0u8;
    let mut padding = 0u8;
    let mut count = 0usize;
    for byte in input.bytes() {
        if byte.is_ascii_whitespace() {
            continue;
        }
        count += 1;
        if byte == b'=' {
            padding += 1;
            if padding > 2 {
                return Err(tr("更新签名格式无效").into());
            }
            continue;
        }
        if padding > 0 {
            return Err(tr("更新签名格式无效").into());
        }
        let val = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return Err(tr("更新签名格式无效").into()),
        };
        acc = (acc << 6) | u32::from(val);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    if count == 0 || !count.is_multiple_of(4) {
        return Err(tr("更新签名格式无效").into());
    }
    Ok(out)
}

fn ecc_public_blob(public_key_b64: &str) -> Result<[u8; 72], String> {
    let raw = decode_base64(public_key_b64)?;
    let point = if raw.len() == 65 {
        raw.as_slice()
    } else if raw.len() == P256_SPKI_PREFIX.len() + 65 && raw.starts_with(&P256_SPKI_PREFIX) {
        &raw[P256_SPKI_PREFIX.len()..]
    } else {
        return Err(tr("更新签名公钥无效").into());
    };
    if point[0] != 0x04 {
        return Err(tr("更新签名公钥无效").into());
    }
    let header = BCRYPT_ECCKEY_BLOB {
        dwMagic: BCRYPT_ECDSA_PUBLIC_P256_MAGIC,
        cbKey: 32,
    };
    let mut blob = [0u8; 72];
    blob[..4].copy_from_slice(&header.dwMagic.to_le_bytes());
    blob[4..8].copy_from_slice(&header.cbKey.to_le_bytes());
    blob[8..].copy_from_slice(&point[1..]);
    Ok(blob)
}

pub(super) fn verify_manifest(
    manifest_bytes: &[u8],
    sig_bytes: &[u8],
    public_key_b64: &str,
) -> Result<(), String> {
    let sig_text = std::str::from_utf8(sig_bytes).map_err(|_| tr("更新签名格式无效"))?;
    let sig = decode_base64(sig_text)?;
    if sig.len() != 64 {
        return Err(tr("更新签名校验失败").into());
    }
    let blob = ecc_public_blob(public_key_b64)?;
    let digest = Sha256::digest(manifest_bytes);

    let mut alg = BCRYPT_ALG_HANDLE::default();
    unsafe {
        BCryptOpenAlgorithmProvider(
            &mut alg,
            BCRYPT_ECDSA_P256_ALGORITHM,
            PCWSTR::null(),
            BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS(0),
        )
        .ok()
        .map_err(|_| tr("无法初始化更新签名校验"))?;
    }
    let alg = AlgHandle(alg);

    let mut key = BCRYPT_KEY_HANDLE::default();
    unsafe {
        BCryptImportKeyPair(alg.0, None, BCRYPT_ECCPUBLIC_BLOB, &mut key, &blob, 0)
            .ok()
            .map_err(|_| tr("更新签名公钥无效"))?;
    }
    let key = KeyHandle(key);

    let status = unsafe { BCryptVerifySignature(key.0, None, &digest, &sig, BCRYPT_FLAGS(0)) };
    if status.is_err() {
        return Err(tr("更新清单签名校验失败，已拒绝安装。").into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Security::Cryptography::{
        BCryptExportKey, BCryptFinalizeKeyPair, BCryptGenerateKeyPair, BCryptSignHash,
    };

    fn encode_base64(bytes: &[u8]) -> String {
        const TABLE: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let b0 = u32::from(chunk[0]);
            let b1 = u32::from(*chunk.get(1).unwrap_or(&0));
            let b2 = u32::from(*chunk.get(2).unwrap_or(&0));
            let n = (b0 << 16) | (b1 << 8) | b2;
            out.push(TABLE[((n >> 18) & 63) as usize] as char);
            out.push(TABLE[((n >> 12) & 63) as usize] as char);
            out.push(if chunk.len() > 1 {
                TABLE[((n >> 6) & 63) as usize] as char
            } else {
                '='
            });
            out.push(if chunk.len() > 2 {
                TABLE[(n & 63) as usize] as char
            } else {
                '='
            });
        }
        out
    }

    fn generate_and_sign(payload: &[u8]) -> (String, String, String) {
        let mut alg = BCRYPT_ALG_HANDLE::default();
        unsafe {
            BCryptOpenAlgorithmProvider(
                &mut alg,
                BCRYPT_ECDSA_P256_ALGORITHM,
                PCWSTR::null(),
                BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS(0),
            )
            .ok()
            .unwrap();
        }
        let alg = AlgHandle(alg);

        let mut key = BCRYPT_KEY_HANDLE::default();
        unsafe {
            BCryptGenerateKeyPair(alg.0, &mut key, 256, 0).ok().unwrap();
            BCryptFinalizeKeyPair(key, 0).ok().unwrap();
        }
        let key = KeyHandle(key);

        let mut blob = [0u8; 72];
        let mut exported = 0u32;
        unsafe {
            BCryptExportKey(
                key.0,
                None,
                BCRYPT_ECCPUBLIC_BLOB,
                Some(&mut blob),
                &mut exported,
                0,
            )
            .ok()
            .unwrap();
        }
        assert_eq!(exported, 72);

        let mut sec1 = [0u8; 65];
        sec1[0] = 0x04;
        sec1[1..].copy_from_slice(&blob[8..]);

        let mut spki = Vec::with_capacity(P256_SPKI_PREFIX.len() + 65);
        spki.extend_from_slice(&P256_SPKI_PREFIX);
        spki.extend_from_slice(&sec1);

        let digest = Sha256::digest(payload);
        let mut sig = [0u8; 64];
        let mut sig_len = 0u32;
        unsafe {
            BCryptSignHash(
                key.0,
                None,
                &digest,
                Some(&mut sig),
                &mut sig_len,
                BCRYPT_FLAGS(0),
            )
            .ok()
            .unwrap();
        }
        assert_eq!(sig_len, 64);

        (
            encode_base64(&sec1),
            encode_base64(&spki),
            encode_base64(&sig),
        )
    }

    #[test]
    fn ecdsa_p256_manifest_signature_round_trips_and_rejects_tampering() {
        let manifest = br#"{"format":2,"product":"PaperSail","version":"1.6.0"}"#;
        let (sec1_b64, spki_b64, sig_b64) = generate_and_sign(manifest);

        verify_manifest(manifest, sig_b64.as_bytes(), &sec1_b64).unwrap();
        verify_manifest(manifest, sig_b64.as_bytes(), &spki_b64).unwrap();

        let mut tampered_manifest = manifest.to_vec();
        tampered_manifest[0] = b' ';
        assert!(verify_manifest(&tampered_manifest, sig_b64.as_bytes(), &sec1_b64).is_err());

        let mut tampered_sig = sig_b64.clone().into_bytes();
        tampered_sig[0] = if tampered_sig[0] == b'A' { b'B' } else { b'A' };
        assert!(verify_manifest(manifest, &tampered_sig, &sec1_b64).is_err());

        let (other_key, _, _) = generate_and_sign(manifest);
        assert!(verify_manifest(manifest, sig_b64.as_bytes(), &other_key).is_err());

        // Non-empty malformed keys must fail closed rather than validating cleanly.
        assert!(validate_public_key("not-valid-key!").is_err());
        assert!(validate_public_key("   ").is_err());
        assert!(verify_manifest(manifest, sig_b64.as_bytes(), "bad-key").is_err());
    }
}
