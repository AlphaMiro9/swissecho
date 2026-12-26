//! Übernimmt Texte und Zeichen aus der Android-App. Fehlt eine Übersetzung, scheitert schon der Bau.
use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::Path;

const LANGUAGES: [(&str, &str); 5] = [("DE", "values-de"), ("FR", "values-fr"), ("IT", "values-it"), ("RM", "values-rm"), ("EN", "values")];

/// Android maskiert Anführungszeichen mit einem Rückstrich, XML das Und-Zeichen.
fn plain(text: &str) -> String {
    text.replace("\\'", "'").replace("\\\"", "\"").replace("\\n", "\n").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}

fn strings(path: &Path) -> BTreeMap<String, String> {
    let file = std::fs::read_to_string(path).expect("strings.xml");
    let entries = file.split("<string name=\"").skip(1).filter_map(|part| {
        let (name, rest) = part.split_once('"')?;
        let (_, rest) = rest.split_once('>')?;
        Some((name.to_owned(), plain(rest.split_once("</string>")?.0)))
    });
    entries.collect()
}

fn main() {
    let res = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../android/app/src/main/res");
    println!("cargo::rerun-if-changed={}", res.display());
    let all = LANGUAGES.map(|(name, folder)| (name, strings(&res.join(folder).join("strings.xml"))));
    let mut out = String::from("/// Texte der Android-App.\n#[allow(dead_code)]\npub struct Phone {\n");
    // Englisch enthält auch, was sich nicht übersetzen lässt.
    let names: Vec<_> = all[0].1.keys().collect();
    for name in &names {
        writeln!(out, "    pub {name}: &'static str,").unwrap();
    }
    out.push_str("}\n");
    for (language, texts) in &all {
        writeln!(out, "static {language}_PHONE: Phone = Phone {{").unwrap();
        for name in &names {
            let text = texts.get(*name).unwrap_or_else(|| panic!("{language}: «{name}» fehlt"));
            writeln!(out, "    {name}: {text:?},").unwrap();
        }
        out.push_str("};\n");
    }
    let to = std::env::var("OUT_DIR").unwrap();
    std::fs::write(Path::new(&to).join("texts.rs"), out).unwrap();

    let mut icons = String::new();
    let mut files: Vec<_> = std::fs::read_dir(res.join("drawable")).unwrap().flatten().map(|e| e.path()).collect();
    files.sort();
    for path in files {
        let name = path.file_stem().unwrap().to_string_lossy().to_string();
        let Some(name) = name.strip_prefix("ic_").filter(|n| !n.starts_with("launcher")) else { continue };
        let file = std::fs::read_to_string(&path).unwrap();
        let side = file.split("viewportWidth=\"").nth(1).and_then(|s| s.split('"').next()).unwrap();
        let mut svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"24\" height=\"24\" viewBox=\"0 0 {side} {side}\">");
        for path in file.split("pathData=\"").skip(1) {
            write!(svg, "<path d=\"{}\"/>", path.split('"').next().unwrap()).unwrap();
        }
        svg.push_str("</svg>");
        writeln!(icons, "#[allow(dead_code)]\npub const {}: &[u8] = {svg:?}.as_bytes();", name.to_uppercase()).unwrap();
    }
    std::fs::write(Path::new(&to).join("icons.rs"), icons).unwrap();

    // Unter Windows trägt die Datei selbst ihr Symbol und ihre Version.
    if cfg!(windows) {
        winresource::WindowsResource::new().set_icon("icons/app.ico").compile().expect("Symbol der exe");
    }
}
