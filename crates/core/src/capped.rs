//! Grenzen für alles, was fremde Server schicken.
use std::io::{Error, Read, Result};
use std::time::{Duration, Instant};

/// Liest höchstens `most` Bytes und höchstens eine Minute lang; darüber gibt es einen Fehler statt halber Daten.
pub struct Capped<R> {
    inner: R,
    left: u64,
    end: Instant,
}

impl<R: Read> Capped<R> {
    pub fn new(inner: R, most: u64) -> Self {
        Self::within(inner, most, Duration::from_secs(60))
    }

    fn within(inner: R, most: u64, time: Duration) -> Self {
        Capped { inner, left: most, end: Instant::now() + time }
    }
}

impl<R: Read> Read for Capped<R> {
    fn read(&mut self, out: &mut [u8]) -> Result<usize> {
        let n = self.inner.read(out)?;
        self.left = self.left.checked_sub(n as u64).ok_or_else(|| Error::other("Antwort zu gross"))?;
        if Instant::now() > self.end {
            return Err(Error::other("Antwort dauert zu lange"));
        }
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ends_after_size_and_time() {
        let read = |size: usize, time| {
            let mut out = Vec::new();
            Capped::within(&vec![0; size][..], 10, time).read_to_end(&mut out)
        };
        let minute = Duration::from_secs(60);
        assert_eq!(10, read(10, minute).unwrap());
        assert!(read(11, minute).is_err());
        assert!(read(10, Duration::ZERO).is_err());
    }
}
