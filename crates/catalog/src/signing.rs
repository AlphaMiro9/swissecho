//! Schlüssel erzeugen und Kataloge signieren. Der private Schlüssel kommt aus
//! der Umgebungsvariable SWISSECHO_SIGNING_KEY und gehört nie ins Repository.
use ed25519_dalek::{Signer, SigningKey};
use std::error::Error;
use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn keygen(path: &str) -> Result<(), Box<dyn Error>> {
    let mut seed = [0u8; 32];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut seed)?;
    let mut file = OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)?;
    writeln!(file, "{}", hex(&seed))?;
    println!("Öffentlicher Schlüssel: {}", hex(SigningKey::from_bytes(&seed).verifying_key().as_bytes()));
    Ok(())
}

pub fn sign(catalog: &str) -> Result<(), Box<dyn Error>> {
    let text = std::env::var("SWISSECHO_SIGNING_KEY")?;
    let text = text.trim();
    if text.len() != 64 || !text.is_ascii() {
        return Err("SWISSECHO_SIGNING_KEY muss 64 Hex-Zeichen haben".into());
    }
    let mut seed = [0u8; 32];
    for (i, byte) in seed.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[2 * i..2 * i + 2], 16)?;
    }
    let signature = SigningKey::from_bytes(&seed).sign(&std::fs::read(catalog)?);
    std::fs::write(format!("{catalog}.sig"), hex(&signature.to_bytes()))?;
    Ok(())
}
