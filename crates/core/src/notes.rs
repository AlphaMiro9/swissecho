//! Shownotes kommen als HTML oder als reiner Text. Daraus wird Text mit anklickbaren Adressen, sonst nichts.
use quick_xml::escape::resolve_html5_entity;

/// Ein Stück Text, mit Adresse, wenn es ein Link ist.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub link: Option<String>,
}

/// Der Text stammt vom Podcast: nur gewöhnliche Adressen öffnen, nichts, was andere Programme steuert.
fn safe(address: &str) -> bool {
    let small = address.get(..8).unwrap_or(address).to_ascii_lowercase();
    ["https://", "http://", "mailto:"].iter().any(|start| small.starts_with(start))
}

/// Zeichen wie `&amp;` und `&#252;`.
fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        // Länger ist kein Name; ohne Grenze würde bei jedem «&» der ganze Rest durchsucht.
        let end = rest.bytes().take(12).position(|b| b == b';');
        let known = end.and_then(|end| {
            let name = &rest[1..end];
            let number = name.strip_prefix('#').and_then(|n| match n.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok(),
                None => n.parse().ok(),
            });
            let letter = number.and_then(char::from_u32).filter(|c| !c.is_control()).map(String::from);
            Some((letter.or_else(|| resolve_html5_entity(name).map(Into::into))?, end))
        });
        match known {
            Some((letter, end)) => {
                out.push_str(&letter);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

#[derive(Default)]
struct Writer {
    spans: Vec<Span>,
    /// Ob ein Abstand oder Umbrüche fällig sind, sobald wieder Text kommt.
    space: bool,
    lines: usize,
    link: Option<String>,
}

impl Writer {
    fn push(&mut self, text: &str, link: Option<&str>) {
        let gap = if self.spans.is_empty() { String::new() } else if self.lines > 0 { "\n".repeat(self.lines) } else if self.space { " ".into() } else { String::new() };
        (self.space, self.lines) = (false, 0);
        match self.spans.last_mut() {
            Some(last) if last.link.as_deref() == link => {
                last.text.push_str(&gap);
                last.text.push_str(text);
            }
            // Der Abstand vor einem Link gehört nicht zum Link.
            Some(last) if link.is_some() && last.link.is_none() => {
                last.text.push_str(&gap);
                self.spans.push(Span { text: text.into(), link: link.map(Into::into) });
            }
            _ => {
                if link.is_some() && !gap.is_empty() {
                    self.spans.push(Span { text: gap, link: None });
                    self.spans.push(Span { text: text.into(), link: link.map(Into::into) });
                } else {
                    self.spans.push(Span { text: gap + text, link: link.map(Into::into) });
                }
            }
        }
    }

    fn line(&mut self, count: usize) {
        self.lines = self.lines.max(count);
    }

    /// Wörter mit ihren Abständen; `breaks` heisst, dass Umbrüche im Text zählen.
    fn write(&mut self, text: &str, breaks: bool) {
        for (i, line) in text.split('\n').enumerate() {
            if i > 0 {
                if breaks { self.lines = (self.lines + 1).min(2) } else { self.space = true }
            }
            let mut words = line.split(|c: char| c.is_whitespace()).peekable();
            while let Some(word) = words.next() {
                if !word.is_empty() {
                    self.word(word);
                }
                self.space |= words.peek().is_some();
            }
        }
    }

    /// Viele schreiben Adressen nur als Text hin; auch die lassen sich anklicken.
    fn word(&mut self, word: &str) {
        if let Some(link) = self.link.clone() {
            return self.push(word, Some(&link));
        }
        let start = ["https://", "http://"].iter().filter_map(|s| word.find(s)).min();
        let Some(start) = start else { return self.push(word, None) };
        let address = word[start..].split(['<', '>', '"']).next().unwrap_or_default();
        let address = address.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', '»', '…']);
        if address.ends_with("//") {
            return self.push(word, None);
        }
        let (before, after) = (&word[..start], &word[start + address.len()..]);
        if !before.is_empty() {
            self.push(before, None);
        }
        self.push(address, Some(address));
        if !after.is_empty() {
            self.push(after, None);
        }
    }
}

/// Das nächste Element ab `from`: Beginn, Ende und Inhalt zwischen den Klammern.
fn tag(text: &str, mut from: usize) -> Option<(usize, usize, &str)> {
    loop {
        let start = from + text.get(from..)?.find('<')?;
        let inner = &text[start + 1..];
        let end = inner.find(['<', '>'])?;
        let name = inner.strip_prefix('/').unwrap_or(inner);
        if inner.as_bytes()[end] == b'>' && (name.starts_with(|c: char| c.is_ascii_alphabetic()) || inner.starts_with('!')) {
            return Some((start, start + end + 2, &inner[..end]));
        }
        // Ein einzelnes «<» ist gewöhnlicher Text.
        from = start + 1;
    }
}

fn target(tag: &str) -> Option<String> {
    let at = tag.to_ascii_lowercase().find("href")?;
    let value = tag[at + 4..].trim_start().strip_prefix('=')?.trim_start();
    let address = match value.chars().next()? {
        quote @ ('"' | '\'') => value[1..].split(quote).next()?,
        _ => value.split_whitespace().next()?,
    };
    let address = unescape(address.trim());
    safe(&address).then_some(address)
}

pub fn spans(raw: &str) -> Vec<Span> {
    let mut out = Writer::default();
    let html = tag(raw, 0).is_some();
    let mut from = 0;
    // Inhalt von Skripten und Stilen gehört nicht in den Text.
    let mut hidden: Option<String> = None;
    while let Some((start, end, inner)) = tag(raw, from) {
        if hidden.is_none() {
            out.write(&unescape(&raw[from..start]), false);
        }
        from = end;
        let name: String = inner.trim_start_matches('/').chars().take_while(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase();
        let closes = inner.starts_with('/');
        if let Some(waiting) = &hidden {
            if closes && *waiting == name {
                hidden = None;
            }
            continue;
        }
        match name.as_str() {
            "script" | "style" if !closes && !inner.ends_with('/') => hidden = Some(name),
            "br" => out.lines = (out.lines + 1).min(2),
            "p" | "ul" | "ol" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "blockquote" => out.line(2),
            "div" | "tr" => out.line(1),
            "li" if !closes => {
                out.line(1);
                out.push("•", None);
                out.space = true;
            }
            "li" => out.line(1),
            "a" => out.link = if closes { None } else { target(inner) },
            _ => {}
        }
    }
    if hidden.is_none() {
        out.write(&unescape(&raw[from..]), !html);
    }
    out.spans
}

/// Die ersten Worte in einer Zeile.
pub fn preview(raw: &str) -> String {
    let start: String = raw.chars().take(600).collect();
    // Ein angeschnittenes Element am Schluss wäre sonst als Text zu lesen.
    let cut = start.rfind('<').filter(|at| start.len() < raw.len() && !start[*at..].contains('>')).unwrap_or(start.len());
    let text: String = spans(&start[..cut]).into_iter().map(|span| span.text).collect();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(raw: &str) -> String {
        spans(raw).into_iter().map(|s| s.text).collect()
    }

    fn links(raw: &str) -> Vec<(String, String)> {
        spans(raw).into_iter().filter_map(|s| Some((s.text, s.link?))).collect()
    }

    #[test]
    fn html_becomes_readable_text() {
        assert_eq!("Bümpliz & Co\n\nZweiter Absatz\nmit Umbruch", text("<p>B&#252;mpliz &amp;\n  Co</p><p>Zweiter <b>Absatz</b><br/>mit Umbruch</p>"));
        assert_eq!("Themen:\n\n• Eins\n• Zwei", text("Themen:<ul><li>Eins</li><li>Zwei</li></ul>"));
        assert_eq!("vorher nachher", text("vorher <script>if (a<b) x()</script><STYLE>p{}</STYLE>nachher"));
        assert_eq!("Zeile\n\nAbsatz 3 < 4 & 5", text("Zeile\r\n\r\n\nAbsatz 3 < 4 & 5"));
    }

    #[test]
    fn addresses_can_be_clicked_but_only_harmless_ones() {
        let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        assert_eq!(vec![pair("zur Folge", "https://a.ch/?x=1&y=2")], links("Hier <a class='x' href='https://a.ch/?x=1&amp;y=2'>zur Folge</a>."));
        assert_eq!(vec![pair("https://a.ch/x", "https://a.ch/x")], links("Mehr (https://a.ch/x)."));
        assert_eq!("Mehr (https://a.ch/x).", text("Mehr (https://a.ch/x)."));
        assert!(links("<a href=\"javascript:x()\">x</a> <a href=\"file:///etc\">y</a> https://").is_empty());
    }

    #[test]
    fn hostile_text_neither_hangs_nor_crashes() {
        let start = std::time::Instant::now();
        for raw in ["<".repeat(200_000), "<script>".repeat(30_000), "&".repeat(200_000), "<a href=".repeat(30_000), "é&ü;<ä>".repeat(20_000), "<p></p>".repeat(30_000)] {
            spans(&raw);
            preview(&raw);
        }
        assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
        assert_eq!("Kurz und gut", preview("<p>Kurz</p>\n<p>und gut</p>"));
        assert!(!preview(&format!("{}<a href=\"https://lang{}", "x ".repeat(280), "y".repeat(90))).contains("href"));
    }
}
