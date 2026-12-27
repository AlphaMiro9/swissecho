//! Beide Geräte spielen zugleich: Der Computer schickt Ton und Zeitmarken, das Handy spielt mit.
//! Nur auf direktem Weg; über ein Relay ginge es weder pünktlich noch gehörte es sich.
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use iroh::endpoint::{Connection, RecvStream};
use serde::{Deserialize, Serialize};
use swissecho_core::duet::{Clock, Follower, Now, Piece, Wish};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::time::{sleep, timeout};

use crate::files::straight;
use crate::wire::{Failure, GREETING, receive, send};

pub const PROTOCOL: &[u8] = b"swissecho/duett/1";
/// So lange darf das andere Gerät schweigen. Es meldet sich viel öfter.
const SILENCE: Duration = Duration::from_secs(6);
/// Ton, der so lange auf die Leitung wartet, käme zu spät. Ihn trotzdem zu schicken, verstopfte sie nur weiter.
const STALE: Duration = Duration::from_millis(500);
/// So viele Bytes sind höchstens unterwegs, etwa eine Dreiviertelsekunde Ton. Was darüber geht, wartet dort, wo es noch
/// verworfen werden kann, und nicht im Router.
const UNDERWAY: u32 = 128 << 10;
/// Ein Stück Ton ist kleiner.
const PIECE: usize = 256 << 10;
/// Beginnt eine Nachricht, die kein Ton ist; siehe [`Piece::write`].
const SAID: u8 = 255;

/// Was während des gemeinsamen Spielens gesagt wird.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Said {
    Wish(Wish),
    Now(Now),
}

/// Was die App davon erfährt.
#[derive(Clone, Debug)]
pub enum News {
    /// Es kann losgehen.
    Begun(Arc<Duet>),
    Said(Said),
    /// Es kam nicht zustande. So heisst das andere Gerät.
    Failed(String),
    /// Das gemeinsame Spielen ist vorbei.
    Ended(String),
}

#[derive(Serialize, Deserialize)]
struct Opening {
    leads: bool,
}

pub struct Duet {
    pub name: String,
    /// Ob dieses Gerät den Ton liefert.
    pub leads: bool,
    /// Ob das andere Gerät angefangen hat.
    pub invited: bool,
    line: Connection,
    since: Instant,
    say: UnboundedSender<Said>,
    sound: UnboundedSender<(Instant, Piece)>,
    /// So viele Millisekunden früher spielt das andere Gerät.
    shift: AtomicI32,
    /// Ob es gerade ohne Relay geht.
    direct: AtomicBool,
    clock: Mutex<Clock>,
    ear: Mutex<Follower>,
}

impl std::fmt::Debug for Duet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Duet").field("name", &self.name).field("leads", &self.leads).finish_non_exhaustive()
    }
}

/// Die Enden, aus denen die Leitung gespeist wird.
pub struct Ends {
    say: UnboundedReceiver<Said>,
    sound: UnboundedReceiver<(Instant, Piece)>,
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(|e| e.into_inner())
}

impl Duet {
    pub fn new(line: Connection, name: String, leads: bool, invited: bool) -> (Arc<Self>, Ends) {
        let (say, said) = unbounded_channel();
        let (sound, sounds) = unbounded_channel();
        let duet = Duet { name, leads, invited, shift: AtomicI32::new(0), direct: AtomicBool::new(true), line, since: Instant::now(), say, sound, clock: Mutex::default(), ear: Mutex::default() };
        (Arc::new(duet), Ends { say: said, sound: sounds })
    }

    /// Ab hier zählt [`Duet::time`].
    pub fn since(&self) -> Instant {
        self.since
    }

    /// Mikrosekunden auf der Uhr dieses Geräts, ab dem Anfang.
    pub fn time(&self) -> i64 {
        self.since.elapsed().as_micros() as i64
    }

    pub fn say(&self, what: Said) {
        // Nach dem Ende hört niemand mehr zu; das meldet `News::Ended`.
        let _ = self.say.send(what);
    }

    /// Schickt Ton. Wartet nie: Der Faden der Wiedergabe ruft das.
    pub fn send(&self, piece: Piece) {
        let piece = match piece {
            Piece::Anchor(frame, time) => Piece::Anchor(frame, time - i64::from(self.shift.load(Ordering::Relaxed)) * 1000),
            other => other,
        };
        let _ = self.sound.send((Instant::now(), piece));
    }

    pub fn shift(&self, millis: i32) {
        self.shift.store(millis, Ordering::Relaxed);
    }

    /// Werte je Sekunde, sobald der Computer spielt; sonst 0.
    pub fn rate(&self) -> u32 {
        lock(&self.ear).rate()
    }

    /// Ton, dessen Anfang in `ahead` Mikrosekunden zu hören sein wird.
    pub fn fill(&self, out: &mut [i16], ahead: i64) {
        let due = lock(&self.clock).ahead().map(|theirs| self.time() + ahead + theirs);
        lock(&self.ear).fill(out, due);
    }

    /// Hört auf. Das andere Gerät spielt für sich weiter.
    pub fn end(&self) {
        self.line.close(0_u32.into(), b"");
    }
}

pub async fn open(line: &Connection, leads: bool) -> Result<(), Failure> {
    let mut tx = line.open_uni().await?;
    send(&mut tx, &Opening { leads }).await?;
    Ok(tx.finish()?)
}

/// Ob dieses Gerät den Ton liefern soll.
pub async fn opened(line: &Connection) -> Result<bool, Failure> {
    let mut rx = timeout(SILENCE, line.accept_uni()).await??;
    let theirs: Opening = receive(&mut rx, GREETING).await?;
    Ok(!theirs.leads)
}

/// Hält das Gespräch am Laufen, bis eine Seite aufhört. `go` sagt, ob das Netz noch gratis ist.
pub async fn talk(duet: &Duet, mut ends: Ends, hear: impl Fn(Said), go: impl Fn() -> bool) -> Result<(), Failure> {
    let line = &duet.line;
    line.set_receive_window(UNDERWAY.into());
    let speak = async {
        let mut tx = line.open_uni().await?;
        loop {
            let data = tokio::select! {
                biased;
                Some(what) = ends.say.recv() => [&[SAID], serde_json::to_vec(&what)?.as_slice()].concat(),
                Some((since, piece)) = ends.sound.recv() => {
                    if late(&piece, since.elapsed(), duet.direct.load(Ordering::Relaxed)) {
                        continue;
                    }
                    piece.write()
                }
                else => return Ok::<_, Failure>(()),
            };
            tx.write_all(&(data.len() as u32).to_be_bytes()).await?;
            tx.write_all(&data).await?;
        }
    };
    let listen = async {
        let mut rx = line.accept_uni().await?;
        loop {
            let data = next(&mut rx).await?;
            match data.split_first() {
                Some((&SAID, said)) => hear(serde_json::from_slice(said)?),
                // Wer führt, nimmt keinen Ton an.
                _ if duet.leads => return Err::<(), Failure>("unerwartet".into()),
                _ => lock(&duet.ear).take(Piece::read(&data).ok_or("kein Ton")?),
            }
        }
    };
    let beat = async {
        // Wer mitspielt, fragt nach der Uhrzeit: am Anfang oft, danach nur noch gegen das Auseinanderlaufen.
        if duet.leads {
            loop {
                let asked = timeout(SILENCE, line.read_datagram()).await??;
                if !go() {
                    return Err::<(), Failure>("das Netz kostet nun Daten".into());
                }
                let direct = straight(line);
                duet.direct.store(direct, Ordering::Relaxed);
                if !direct && !crate::files::direct(line).await {
                    return Err("nur noch über Umwege erreichbar".into());
                }
                let answer: Vec<u8> = asked.iter().copied().take(8).chain(duet.time().to_le_bytes()).collect();
                line.send_datagram(answer.into())?;
            }
        }
        let ask = async {
            let mut count = 0_u32;
            loop {
                if !go() {
                    return Err::<(), Failure>("das Netz kostet nun Daten".into());
                }
                line.send_datagram(duet.time().to_le_bytes().to_vec().into())?;
                count = count.saturating_add(1);
                sleep(Duration::from_millis(if count < 20 { 50 } else { 500 })).await;
            }
        };
        let hear = async {
            loop {
                let answer = timeout(SILENCE, line.read_datagram()).await??;
                let ([asked, theirs], []) = answer.as_chunks::<8>() else { return Err::<(), Failure>("keine Uhrzeit".into()) };
                let now = duet.time();
                lock(&duet.clock).hear(i64::from_le_bytes(*asked), i64::from_le_bytes(*theirs), now);
            }
        };
        tokio::try_join!(ask, hear).map(|_| ())
    };
    tokio::try_join!(speak, listen, beat).map(|_| ())
}

/// Ob dieser Ton nicht mehr hinüber soll. Alles andere muss immer ankommen, sonst weiss das andere Gerät nicht, was gilt.
fn late(piece: &Piece, waited: Duration, direct: bool) -> bool {
    matches!(piece, Piece::Sound(..)) && (waited > STALE || !direct)
}

/// Wartet, so lange es braucht: Ob das andere Gerät noch da ist, zeigt die Uhrzeit.
async fn next(from: &mut RecvStream) -> Result<Vec<u8>, Failure> {
    let mut length = [0; 4];
    from.read_exact(&mut length).await?;
    let length = u32::from_be_bytes(length) as usize;
    if length > PIECE {
        return Err("zu gross".into());
    }
    let mut data = vec![0; length];
    from.read_exact(&mut data).await?;
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_sound_never_clogs_the_line() {
        let sound = Piece::Sound(0, vec![0; 4]);
        assert!(!late(&sound, Duration::from_millis(100), true));
        assert!(late(&sound, Duration::from_millis(900), true));
        assert!(late(&sound, Duration::ZERO, false), "über das Relay");
        for piece in [Piece::Start(48_000), Piece::Anchor(0, 0), Piece::Gain(0.5), Piece::Clear] {
            assert!(!late(&piece, Duration::from_secs(5), false));
        }
    }
}
