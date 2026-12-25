//! Prüft heruntergeladene Kataloge gegen den öffentlichen Schlüssel der App.
use ed25519_dalek::{Signature, VerifyingKey};

fn unhex<const N: usize>(text: &str) -> Option<[u8; N]> {
    let text = text.trim();
    if text.len() != 2 * N || !text.is_ascii() {
        return None;
    }
    let mut out = [0; N];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(out)
}

/// `signature` und `public_key` sind hexadezimal.
pub fn verify(data: &[u8], signature: &str, public_key: &str) -> bool {
    let (Some(signature), Some(key)) = (unhex::<64>(signature), unhex::<32>(public_key)) else {
        return false;
    };
    VerifyingKey::from_bytes(&key)
        .is_ok_and(|k| k.verify_strict(data, &Signature::from_bytes(&signature)).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn accepts_only_untouched_signed_data() {
        let key = SigningKey::from_bytes(&[7; 32]);
        let public = hex(key.verifying_key().as_bytes());
        let signature = hex(&key.sign(b"katalog").to_bytes());
        assert!(verify(b"katalog", &signature, &public));
        assert!(!verify(b"katalog!", &signature, &public));
        assert!(!verify(b"katalog", "00", &public));
        assert!(!verify(b"katalog", &signature, ""));
    }
}
