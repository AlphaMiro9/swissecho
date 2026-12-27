//! Geladene Folgen und Aufnahmen gehen als Datei von Gerät zu Gerät. Beide nennen, was sie haben, und holen sich, was ihnen fehlt.
use std::io::{Read, Write};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use iroh::endpoint::{Connection, RecvStream, SendStream};
use swissecho_core::sync::Parcel;
use tokio::task::block_in_place;
use tokio::time::{Instant, sleep, timeout};

use crate::Host;
use crate::wire::{Failure, WHOLE, receive, send};

pub const PROTOCOL: &[u8] = b"swissecho/dateien/1";
const PATIENCE: Duration = Duration::from_secs(30);
const PIECE: usize = 64 << 10;
/// Mehr Dateien nennt niemand.
const MOST: usize = 5_000;

/// Ob es gerade ohne Relay geht.
pub fn straight(line: &Connection) -> bool {
    without_relay(line.paths().iter().map(|path| (path.is_selected(), path.is_ip())))
}

/// Jeder Weg sagt, ob er gewählt ist und ob er direkt geht. Die Wahl steht manchmal erst nach Sekunden fest;
/// kennt die Leitung nur direkte Wege, kann aber schon vorher nichts über ein Relay gehen.
fn without_relay(paths: impl Iterator<Item = (bool, bool)>) -> bool {
    let paths: Vec<_> = paths.collect();
    paths.contains(&(true, true)) || (!paths.is_empty() && paths.iter().all(|(_, ip)| *ip))
}

/// Ob die Geräte direkt miteinander reden. Über ein Relay gehen keine Dateien: Es gehört allen.
pub async fn direct(line: &Connection) -> bool {
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        if straight(line) {
            return true;
        }
        if Instant::now() > until || line.close_reason().is_some() {
            return false;
        }
        sleep(Duration::from_millis(100)).await;
    }
}

/// Endet, sobald beide haben, was sie wollten. `go` sagt, ob das Netz noch gratis ist.
pub async fn trade(line: &Connection, host: &Arc<dyn Host>, part: &Path, caller: bool, go: impl Fn() -> bool) -> Result<(), Failure> {
    let mine = block_in_place(|| host.files());
    let (mut tx, mut rx) = if caller { line.open_bi().await? } else { timeout(PATIENCE, line.accept_bi()).await?? };
    // Wer anruft, schreibt zuerst: Erst damit erfährt das andere Gerät von der Leitung.
    let theirs: Vec<Parcel> = if caller {
        send(&mut tx, &mine).await?;
        receive(&mut rx, WHOLE).await?
    } else {
        let theirs = receive(&mut rx, WHOLE).await?;
        send(&mut tx, &mine).await?;
        theirs
    };
    if theirs.len() > MOST {
        return Err("zu viele Dateien".into());
    }
    let wanted = block_in_place(|| host.missing(theirs));
    let give = async {
        loop {
            let (mut tx, mut rx) = line.accept_bi().await?;
            let key: String = receive(&mut rx, 8 << 10).await?;
            if key.is_empty() {
                return Ok::<_, Failure>(());
            }
            // Nur was angeboten war.
            let Some(parcel) = mine.iter().find(|p| p.key() == key) else { continue };
            if let Some(mut file) = block_in_place(|| host.open(parcel)) {
                give(&mut tx, &mut file, &go).await?;
            }
        }
    };
    let take = async {
        for parcel in wanted {
            let (mut tx, mut rx) = line.open_bi().await?;
            send(&mut tx, &parcel.key()).await?;
            tx.finish()?;
            let done = take(&mut rx, part, parcel.size, &go).await;
            match done {
                Ok(true) => block_in_place(|| host.receive(parcel, part)),
                Ok(false) => tracing::info!("Datei unvollständig"),
                Err(e) => {
                    let _ = std::fs::remove_file(part);
                    return Err(e);
                }
            }
            let _ = std::fs::remove_file(part);
        }
        let (mut tx, rx) = line.open_bi().await?;
        send(&mut tx, &"").await?;
        tx.finish()?;
        drop(rx);
        Ok::<_, Failure>(())
    };
    tokio::try_join!(give, take)?;
    Ok(())
}

async fn give(tx: &mut SendStream, file: &mut std::fs::File, go: &impl Fn() -> bool) -> Result<(), Failure> {
    let mut piece = vec![0; PIECE];
    loop {
        if !go() {
            return Err("das Netz kostet nun Daten".into());
        }
        let n = block_in_place(|| file.read(&mut piece))?;
        if n == 0 {
            break;
        }
        timeout(PATIENCE, tx.write_all(&piece[..n])).await??;
    }
    Ok(tx.finish()?)
}

/// Ob die Datei ganz angekommen ist. Mehr als angekündigt liest niemand.
async fn take(rx: &mut RecvStream, part: &Path, size: u64, go: &impl Fn() -> bool) -> Result<bool, Failure> {
    let mut file = block_in_place(|| std::fs::File::create(part))?;
    let mut piece = vec![0; PIECE];
    let mut got = 0;
    while let Some(n) = timeout(PATIENCE, rx.read(&mut piece)).await?? {
        got += n as u64;
        if got > size {
            return Ok(false);
        }
        if !go() {
            return Err("das Netz kostet nun Daten".into());
        }
        block_in_place(|| file.write_all(&piece[..n]))?;
    }
    block_in_place(|| file.sync_all())?;
    Ok(got == size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_direct_way_counts_before_it_is_chosen() {
        let way = |paths: &[(bool, bool)]| without_relay(paths.iter().copied());
        assert!(way(&[(false, true)]));
        assert!(way(&[(true, true), (false, false)]));
        assert!(!way(&[(false, true), (true, false)]), "über das Relay");
        assert!(!way(&[(false, true), (false, false)]), "noch offen");
        assert!(!way(&[]));
    }
}
