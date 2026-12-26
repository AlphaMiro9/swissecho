//! Speichert, was zu hören ist, genau so, wie der Sender es schickt.
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

use swissecho_audio::Kind;

use crate::tape::Tape;

/// So viel auf einmal; häufiger zu schreiben brächte nichts.
const PART: u64 = 32 << 10;

pub struct Recording {
    file: File,
    path: PathBuf,
    kind: Kind,
    /// Bis hierher ist geschrieben.
    at: u64,
    written: u64,
    pub seconds: f64,
    /// Sekunde des Vorrats, bis zu der `seconds` zählt.
    pub last: f64,
}

/// Zeichen, die in Dateinamen Ärger machen, fallen weg.
fn name(station: &str) -> String {
    let clean: String = station.chars().map(|c| if c.is_control() || "\\/:*?\"<>|".contains(c) { ' ' } else { c }).collect();
    let words = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    // Ein Punkt vorn versteckt die Datei unter Linux, einer hinten stört Windows.
    let short: String = words.trim_matches('.').chars().take(60).collect();
    if short.trim().is_empty() { "Radio".into() } else { short.trim().into() }
}

impl Recording {
    pub fn start(folder: &Path, station: &str, kind: Kind, at: u64, now: f64) -> std::io::Result<Self> {
        std::fs::create_dir_all(folder)?;
        let time = jiff::ZonedDateTime::now().strftime("%Y-%m-%d %H.%M.%S");
        let path = folder.join(format!("{} {time}.{}", name(station), kind.extension()));
        Ok(Recording { file: File::create_new(&path)?, path, kind, at, written: 0, seconds: 0.0, last: now })
    }

    /// Schreibt bis zur gehörten Stelle `to`; mit `all` auch den letzten kleinen Rest.
    pub fn follow(&mut self, tape: &Tape, to: u64, all: bool) -> Result<(), String> {
        if to <= self.at || !all && to - self.at < PART {
            return Ok(());
        }
        // Eine Datei hat ein einziges Format.
        if tape.kind().is_some_and(|kind| kind != self.kind) {
            return Err("Der Sender wechselt das Format".into());
        }
        let part = tape.copy(self.at, to).map_err(|e| e.to_string())?;
        self.file.write_all(&part).map_err(|e| e.to_string())?;
        self.written += part.len() as u64;
        self.at = to;
        Ok(())
    }

    /// Nach einem Sprung geht es an der neuen Stelle weiter.
    pub fn jump(&mut self, to: u64) {
        self.at = to;
    }

    /// Der Pfad der Aufnahme oder nichts, wenn sie leer blieb.
    pub fn finish(self) -> Option<PathBuf> {
        drop(self.file);
        if self.written > 0 {
            return Some(self.path);
        }
        let _ = std::fs::remove_file(&self.path);
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_work_on_every_system() {
        assert_eq!("AC DC Radio", name("AC/DC:  Radio?"));
        assert_eq!("Radio", name(" .. "));
        assert_eq!("Radio", name("???"));
        assert_eq!(60, name(&"ü".repeat(99)).chars().count());
    }
}
