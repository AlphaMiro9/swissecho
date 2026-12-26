//! Radioserver mischen den laufenden Titel in den Ton: alle `interval` Bytes ein Block. Hier kommt er heraus.
use std::io::{self, Read};

pub struct Icy<R, F> {
    inner: R,
    interval: usize,
    left: usize,
    title: F,
}

impl<R: Read, F: FnMut(String)> Icy<R, F> {
    /// `interval` ist die Angabe `icy-metaint` des Servers, 0 heisst: keine Titel im Ton.
    pub fn new(inner: R, interval: usize, title: F) -> Self {
        Icy { inner, interval, left: interval, title }
    }

    fn block(&mut self) -> io::Result<()> {
        let mut size = [0];
        self.inner.read_exact(&mut size)?;
        // Höchstens 4080 Bytes, mehr lässt das Längenbyte nicht zu.
        let mut block = vec![0; usize::from(size[0]) * 16];
        self.inner.read_exact(&mut block)?;
        if let Some(title) = parse(&block) {
            (self.title)(title);
        }
        Ok(())
    }
}

impl<R: Read, F: FnMut(String)> Read for Icy<R, F> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.interval == 0 || out.is_empty() {
            return self.inner.read(out);
        }
        if self.left == 0 {
            self.block()?;
            self.left = self.interval;
        }
        let most = out.len().min(self.left);
        let n = self.inner.read(&mut out[..most])?;
        self.left -= n;
        Ok(n)
    }
}

/// Der Titel aus `StreamTitle='…';`. Ein Apostroph im Titel gehört dazu, darum endet er erst bei `';`.
fn parse(block: &[u8]) -> Option<String> {
    let text = match std::str::from_utf8(block) {
        Ok(text) => text.to_owned(),
        // Ältere Server senden Latin-1; dort ist jedes Byte genau ein Zeichen.
        Err(_) => block.iter().copied().map(char::from).collect(),
    };
    let rest = text.split_once("StreamTitle='")?.1;
    let end = rest.find("';").or_else(|| rest.rfind('\''))?;
    Some(rest[..end].trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(text: &[u8]) -> Vec<u8> {
        let size = text.len().div_ceil(16);
        let mut out = vec![size as u8];
        out.extend(text);
        out.resize(1 + size * 16, 0);
        out
    }

    #[test]
    fn titles_leave_the_sound_untouched() {
        let sound: Vec<u8> = (0..1000u32).map(|i| (i * 31 + i / 251) as u8).collect();
        let mut wire = Vec::new();
        for (i, part) in sound.chunks(100).enumerate() {
            wire.extend(part);
            wire.extend(if i == 2 { block("StreamTitle='D'Zyt – live';StreamUrl='';".as_bytes()) } else { block(b"") });
        }
        let mut titles = Vec::new();
        let mut out = Vec::new();
        // Kleine Häppchen, wie sie aus dem Netz kommen.
        let mut icy = Icy::new(&wire[..], 100, |t| titles.push(t));
        let mut part = [0; 7];
        while out.len() < sound.len() {
            let n = icy.read(&mut part).unwrap();
            out.extend(&part[..n]);
        }
        assert_eq!(sound, out);
        assert_eq!(vec!["D'Zyt – live"], titles);
    }

    #[test]
    fn old_encoding_and_nonsense() {
        assert_eq!(Some("Bümpliz".to_owned()), parse(b"StreamTitle='B\xFCmpliz';"));
        assert_eq!(None, parse(b"StreamTitle="));
        assert_eq!(None, parse(&[0; 16]));
    }

    #[test]
    fn without_interval_everything_is_sound() {
        let mut out = Vec::new();
        Icy::new(&b"abc"[..], 0, |_| panic!()).read_to_end(&mut out).unwrap();
        assert_eq!(b"abc", &out[..]);
    }
}
