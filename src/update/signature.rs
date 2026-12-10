use crate::i18n::tr;
use ring::signature::{ECDSA_P256_SHA256_FIXED, UnparsedPublicKey};

const P256_SPKI_PREFIX: [u8; 26] = [
    0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08, 0x2a,
    0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00,
];

pub(super) fn configured_public_key() -> Option<&'static str> {
    option_env!("PAPERSAIL_UPDATE_PUBKEY").filter(|value| !value.is_empty())
}

pub(super) fn validate_public_key(public_key_b64: &str) -> Result<(), String> {
    extract_public_key_point(public_key_b64).map(|_| ())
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

fn extract_public_key_point(public_key_b64: &str) -> Result<[u8; 65], String> {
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
    let mut out = [0u8; 65];
    out.copy_from_slice(point);
    Ok(out)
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
    let point = extract_public_key_point(public_key_b64)?;
    let verifier = UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, &point);
    verifier
        .verify(manifest_bytes, &sig)
        .map_err(|_| tr("更新清单签名校验失败，已拒绝安装。").into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::rand::SystemRandom;
    use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair};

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
        let rng = SystemRandom::new();
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        let key_pair =
            EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8.as_ref(), &rng)
                .unwrap();

        let sec1 = key_pair.public_key().as_ref();
        assert_eq!(sec1.len(), 65);

        let mut spki = Vec::with_capacity(P256_SPKI_PREFIX.len() + 65);
        spki.extend_from_slice(&P256_SPKI_PREFIX);
        spki.extend_from_slice(sec1);

        let sig = key_pair.sign(&rng, payload).unwrap();
        assert_eq!(sig.as_ref().len(), 64);

        (
            encode_base64(sec1),
            encode_base64(&spki),
            encode_base64(sig.as_ref()),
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
