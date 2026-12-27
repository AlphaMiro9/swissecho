//! Was über die Leitung geht: JSON mit vorangestellter Länge.
use std::time::Duration;

use iroh::endpoint::{RecvStream, SendStream};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use swissecho_core::sync::{Choice, Entries};

/// Grösser ist kein Bestand.
const LARGEST: usize = 8 << 20;
const PATIENCE: Duration = Duration::from_secs(45);

/// Womit sich ein Gerät vorstellt.
#[derive(Debug, Serialize, Deserialize)]
pub struct Hello {
    pub name: String,
    /// Wo es künftig zu finden ist.
    pub places: Vec<String>,
    /// Ob es das andere noch nie oder lange nicht mehr getroffen hat.
    pub first: bool,
    pub shelves: Vec<u64>,
    /// Nur beim Verbinden: die Zahl aus dem QR-Code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secret: Option<String>,
    /// Fehlt bei Apps vor 1.2.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choice: Option<Choice>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Answer {
    pub hello: Hello,
    pub entries: Entries,
}

/// Was die angerufene Seite mit den Einträgen gemacht hat.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Verdict {
    Done,
    Clock,
    Broken,
}

pub type Failure = Box<dyn std::error::Error + Send + Sync>;

pub async fn send(to: &mut SendStream, message: &impl Serialize) -> Result<(), Failure> {
    let data = serde_json::to_vec(message)?;
    let whole = [&(data.len() as u32).to_be_bytes()[..], &data].concat();
    Ok(tokio::time::timeout(PATIENCE, to.write_all(&whole)).await??)
}

pub async fn receive<T: DeserializeOwned>(from: &mut RecvStream, limit: usize) -> Result<T, Failure> {
    let read = async {
        let mut length = [0; 4];
        from.read_exact(&mut length).await?;
        let length = u32::from_be_bytes(length) as usize;
        if length > limit.min(LARGEST) {
            return Err("zu gross".into());
        }
        let mut data = vec![0; length];
        from.read_exact(&mut data).await?;
        Ok::<_, Failure>(serde_json::from_slice(&data)?)
    };
    tokio::time::timeout(PATIENCE, read).await?
}

/// Eine Vorstellung ist klein; mehr liest niemand von jemandem, den er noch nicht kennt.
pub const GREETING: usize = 16 << 10;
pub const WHOLE: usize = LARGEST;
