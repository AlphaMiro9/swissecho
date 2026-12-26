//! Legt ab, was bleiben soll. Eine Datei ist immer ganz alt oder ganz neu, auch wenn der Strom ausfällt.
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, channel};
use std::thread::JoinHandle;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

/// Steigt, wenn eine ältere App die Dateien nicht mehr verstünde.
const VERSION: u32 = 1;

enum Job {
    Write(String, Vec<u8>),
    Remove(String),
}

/// Schreibt in einem eigenen Faden und der Reihe nach, damit Löschen das letzte Wort hat und nichts ruckelt.
pub struct Store {
    folder: PathBuf,
    jobs: Option<Sender<Job>>,
    thread: Option<JoinHandle<()>>,
}

/// Was in einer Datei stand.
#[derive(Debug, PartialEq, Eq)]
pub enum Loaded<T> {
    Found(T),
    Missing,
    /// Unlesbar; die Datei liegt jetzt daneben und geht nicht verloren.
    Broken,
}

/// Schreibt neben das Ziel und tauscht dann aus.
pub fn write(path: &Path, data: &[u8]) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let part = path.with_added_extension("neu");
    let mut file = File::create(&part)?;
    file.write_all(data)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&part, path)
}

impl Store {
    pub fn new(folder: PathBuf) -> Self {
        let (jobs, inbox) = channel();
        let to = folder.clone();
        let thread = std::thread::spawn(move || {
            for job in inbox {
                let (name, done) = match job {
                    Job::Write(name, data) => (name.clone(), write(&to.join(name), &data)),
                    Job::Remove(name) => (name.clone(), std::fs::remove_file(to.join(name))),
                };
                if let Err(e) = done.or_else(|e| if e.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(e) }) {
                    tracing::error!("{name}: {e}");
                }
            }
        });
        Store { folder, jobs: Some(jobs), thread: Some(thread) }
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.folder.join(name)
    }

    pub fn load<T: DeserializeOwned>(&self, name: &str) -> Loaded<T> {
        let path = self.path(name);
        let text = match std::fs::read(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Loaded::Missing,
            Err(e) => {
                tracing::error!("{name}: {e}");
                return Loaded::Broken;
            }
        };
        let read = || {
            let mut file: Value = serde_json::from_slice(&text).ok()?;
            // Was eine neuere Version schrieb, verstünden wir nur halb.
            (file["version"].as_u64()? <= VERSION.into()).then(|| serde_json::from_value(file["data"].take()).ok())?
        };
        if let Some(value) = read() {
            return Loaded::Found(value);
        }
        tracing::error!("{name} ist unlesbar und liegt jetzt daneben");
        let _ = std::fs::rename(&path, path.with_added_extension("kaputt"));
        Loaded::Broken
    }

    pub fn save(&self, name: &str, value: &impl Serialize) {
        let file = json!({ "version": VERSION, "data": value });
        self.send(Job::Write(name.into(), file.to_string().into_bytes()));
    }

    pub fn remove(&self, name: &str) {
        self.send(Job::Remove(name.into()));
    }

    fn send(&self, job: Job) {
        // Der Faden endet erst mit dem Speicher.
        let _ = self.jobs.as_ref().map(|jobs| jobs.send(job));
    }
}

impl Drop for Store {
    /// Wartet, bis alles geschrieben ist.
    fn drop(&mut self) {
        self.jobs = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("swissecho-{name}-{}", std::process::id()))
    }

    #[test]
    fn the_last_word_counts() {
        let folder = folder("ablage");
        let store = Store::new(folder.clone());
        assert_eq!(Loaded::<Vec<u32>>::Missing, store.load("a.json"));
        store.save("a.json", &vec![1]);
        store.save("a.json", &vec![2]);
        store.save("weg.json", &1);
        store.remove("weg.json");
        store.remove("nie.json");
        drop(store);
        let store = Store::new(folder.clone());
        assert_eq!(Loaded::Found(vec![2]), store.load("a.json"));
        assert_eq!(1, std::fs::read_dir(&folder).unwrap().count());
        drop(store);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn broken_and_newer_files_are_kept_aside() {
        let folder = folder("kaputt");
        let store = Store::new(folder.clone());
        for broken in ["", "{\"version\":1,\"da", "{\"version\":99,\"data\":[1]}", "{\"version\":1,\"data\":\"x\"}"] {
            write(&store.path("a.json"), broken.as_bytes()).unwrap();
            assert_eq!(Loaded::<Vec<u32>>::Broken, store.load("a.json"), "{broken}");
            assert_eq!(broken.as_bytes(), std::fs::read(store.path("a.json.kaputt")).unwrap());
            assert_eq!(Loaded::<Vec<u32>>::Missing, store.load("a.json"));
        }
        drop(store);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
