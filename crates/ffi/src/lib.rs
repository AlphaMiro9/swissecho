//! Schmale Schnittstelle zwischen dem Rust-Kern und Kotlin.
mod duet;
mod sync;

use std::sync::Mutex;
use swissecho_core as core;

uniffi::setup_scaffolding!();

#[derive(uniffi::Enum)]
pub enum Region {
    De,
    Fr,
    It,
    Rm,
    Other,
}

impl From<Region> for core::Region {
    fn from(r: Region) -> Self {
        match r {
            Region::De => core::Region::De,
            Region::Fr => core::Region::Fr,
            Region::It => core::Region::It,
            Region::Rm => core::Region::Rm,
            Region::Other => core::Region::Other,
        }
    }
}

#[derive(uniffi::Record)]
pub struct Station {
    pub id: String,
    pub name: String,
    pub url: String,
    pub homepage: String,
    pub genres: Vec<String>,
    pub region: Region,
    pub canton: String,
    pub codec: String,
    pub bitrate: u32,
    pub hls: bool,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub logo: String,
    pub low: String,
    pub channel: String,
    pub feeds: Vec<String>,
    /// Weitere Adressen, falls die erste ausfällt.
    pub alternates: Vec<String>,
    /// Kennungen, unter denen der Sender früher geführt wurde.
    pub aliases: Vec<String>,
}

impl From<&core::Station> for Station {
    fn from(s: &core::Station) -> Self {
        Station {
            id: s.id.clone(),
            name: s.name.clone(),
            url: s.url.clone(),
            homepage: s.homepage.clone(),
            genres: s.genres.clone(),
            region: match s.region {
                core::Region::De => Region::De,
                core::Region::Fr => Region::Fr,
                core::Region::It => Region::It,
                core::Region::Rm => Region::Rm,
                core::Region::Other => Region::Other,
            },
            canton: s.canton.clone(),
            codec: s.codec.clone(),
            bitrate: s.bitrate,
            hls: s.hls,
            lat: s.lat,
            lon: s.lon,
            logo: s.logo.clone(),
            low: s.low.clone(),
            channel: s.channel.clone(),
            feeds: s.feeds.clone(),
            alternates: s.alternates.clone(),
            aliases: s.aliases.clone(),
        }
    }
}

#[derive(Debug, uniffi::Error)]
#[uniffi(flat_error)]
pub enum CatalogError {
    Invalid(String),
}

impl std::fmt::Display for CatalogError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let CatalogError::Invalid(m) = self;
        write!(f, "Katalog ungültig: {m}")
    }
}

#[derive(uniffi::Object)]
pub struct Catalog(core::Catalog);

#[uniffi::export]
impl Catalog {
    #[uniffi::constructor]
    pub fn new(json: String) -> Result<Self, CatalogError> {
        core::Catalog::from_json(&json).map(Catalog).map_err(|e| CatalogError::Invalid(e.to_string()))
    }

    pub fn search(&self, query: String, region: Option<Region>, genre: Option<String>, canton: Option<String>) -> Vec<Station> {
        let filter = core::Filter { query, region: region.map(Into::into), genre, canton };
        core::search(&self.0.stations, &filter).into_iter().map(Station::from).collect()
    }

    /// Die neuste Version der App, falls sie neuer ist als [own].
    pub fn newer(&self, own: String) -> Option<String> {
        self.0.newer(&own).map(str::to_owned)
    }

    pub fn station(&self, id: String) -> Option<Station> {
        self.0.stations.iter().find(|s| s.id == id).map(Station::from)
    }

    /// Sender in der Reihenfolge der Vorschläge für diesen Moment.
    pub fn suggest(&self, taste: &Taste, wish: Wish, now: Moment) -> Vec<String> {
        // Dieselbe Grundlage wie überall: die meistgehörten zuerst.
        let stations: Vec<core::Station> = core::search(&self.0.stations, &core::Filter::default()).into_iter().cloned().collect();
        let wish = core::taste::Wish {
            region: wish.region.map(Into::into),
            genres: wish.genres,
            hidden: wish.hidden.into_iter().collect(),
            limit: wish.limit as usize,
        };
        taste.read().suggest(&stations, &wish, now.into()).into_iter().map(|s| s.id.clone()).collect()
    }

    /// Was gelernt wurde, je Tageszeit (0 Morgen bis 3 Nacht).
    pub fn habits(&self, taste: &Taste, day: i32) -> Vec<Habit> {
        let list = taste.read().habits(&self.0.stations, day);
        list.into_iter().map(|h| Habit { part: h.part as u8, station: h.station, genre: h.genre }).collect()
    }

    pub fn built(&self) -> String {
        self.0.built.clone()
    }
}

/// Tag seit 1970, Stunde und Wochenende nach Ortszeit.
#[derive(Clone, Copy, uniffi::Record)]
pub struct Moment {
    pub day: i32,
    pub hour: u8,
    pub weekend: bool,
}

impl From<Moment> for core::taste::Moment {
    fn from(m: Moment) -> Self {
        core::taste::Moment::new(m.day, m.hour.into(), m.weekend)
    }
}

#[derive(uniffi::Record)]
pub struct Wish {
    pub region: Option<Region>,
    pub genres: Vec<String>,
    /// Stehen schon anderswo; sie erscheinen nur als Gewohnheit dieser Tageszeit.
    pub hidden: Vec<String>,
    pub limit: u32,
}

#[derive(uniffi::Record)]
pub struct Habit {
    pub part: u8,
    pub station: String,
    pub genre: Option<String>,
}

/// Kennung und Name eines Podcasts oder Senders im Profil.
#[derive(uniffi::Record)]
pub struct Known {
    pub id: String,
    pub name: String,
}

#[derive(uniffi::Enum)]
pub enum Kind {
    Station,
    Show,
}

impl From<Kind> for core::taste::Kind {
    fn from(k: Kind) -> Self {
        match k {
            Kind::Station => core::taste::Kind::Station,
            Kind::Show => core::taste::Kind::Show,
        }
    }
}

fn known(list: Vec<(String, String)>) -> Vec<Known> {
    list.into_iter().map(|(id, name)| Known { id, name }).collect()
}

/// Das Gelernte; Kotlin legt nur den Text davon ab.
#[derive(uniffi::Object)]
pub struct Taste(Mutex<core::taste::Profile>);

impl Taste {
    fn read(&self) -> std::sync::MutexGuard<'_, core::taste::Profile> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[uniffi::export]
impl Taste {
    /// Unlesbares gilt als leer: Vorschläge sind keinen Absturz wert.
    #[uniffi::constructor]
    pub fn new(json: String) -> Self {
        Taste(Mutex::new(core::taste::Profile::from_json(&json).unwrap_or_default()))
    }

    pub fn json(&self) -> String {
        self.read().to_json()
    }

    pub fn is_empty(&self) -> bool {
        self.read().is_empty()
    }

    pub fn clear(&self) {
        *self.read() = Default::default();
    }

    pub fn listen(&self, kind: Kind, id: String, name: String, minutes: f32, now: Moment) {
        self.read().listen(kind.into(), &id, &name, minutes, now.into());
    }

    pub fn skip(&self, id: String, day: i32) {
        self.read().skip(&id, day);
    }

    pub fn set_less(&self, kind: Kind, id: String, name: String, less: bool, day: i32) {
        self.read().set_less(kind.into(), &id, &name, less, day);
    }

    pub fn less(&self, kind: Kind) -> Vec<Known> {
        known(self.read().less(kind.into()))
    }

    pub fn habit(&self, now: Moment) -> Option<String> {
        self.read().habit(now.into()).map(String::from)
    }

    pub fn podcast_share(&self, now: Moment) -> f32 {
        self.read().podcast_share(now.into())
    }

    pub fn shows(&self, now: Moment) -> Vec<Known> {
        known(self.read().shows(now.into()))
    }

    pub fn similar(&self, charts: Vec<Vec<String>>, followed: Vec<String>, limit: u32, day: i32) -> Vec<String> {
        self.read().similar(&charts, &followed, limit as usize, day)
    }
}

/// Welche dieser Namen zur Suche passen, gleich nachsichtig wie im Katalog.
#[uniffi::export]
pub fn matching(names: Vec<String>, query: String) -> Vec<u32> {
    core::matching(&names, &query).into_iter().map(|i| i as u32).collect()
}

/// Text eines QR-Codes in einem Graustufenbild der Kamera.
#[uniffi::export]
pub fn read_code(luma: Vec<u8>, width: u32, height: u32, stride: u32) -> Option<String> {
    core::qr::read(&luma, width as usize, height as usize, stride as usize)
}

/// Ist der heruntergeladene Katalog mit unserem Schlüssel signiert?
#[uniffi::export]
pub fn verify_catalog(data: Vec<u8>, signature: String, public_key: String) -> bool {
    core::update::verify(&data, &signature, &public_key)
}

#[derive(uniffi::Record)]
pub struct Package {
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

/// Die neuste Version der App auf GitHub als Datei mit dieser Endung.
#[uniffi::export]
pub fn release_package(answer: String, own: String, ending: String) -> Option<Package> {
    let found = core::release::package(&answer, &own, &ending).ok()?;
    Some(Package { url: found.url, size: found.size, sha256: found.sha256 })
}

/// Wo GitHub die neuste Version nennt.
#[uniffi::export]
pub fn release_source() -> String {
    core::release::LATEST.into()
}

/// Wohin Spenden gehen.
#[derive(uniffi::Record)]
pub struct Support {
    pub coffee: String,
    pub lightning: String,
}

#[uniffi::export]
pub fn support() -> Support {
    Support { coffee: core::support::COFFEE.into(), lightning: core::support::LIGHTNING.into() }
}

#[derive(uniffi::Record)]
pub struct Frame {
    pub bass: f32,
    pub mid: f32,
    pub high: f32,
    pub beat: f32,
}

#[derive(uniffi::Object)]
pub struct Analyzer(Mutex<core::Analyzer>);

#[uniffi::export]
impl Analyzer {
    #[uniffi::constructor]
    pub fn new(sample_rate: u32) -> Self {
        Analyzer(Mutex::new(core::Analyzer::new(sample_rate)))
    }

    /// `pcm`: Mono, 16 Bit, little-endian.
    pub fn analyze(&self, pcm: Vec<u8>) -> Frame {
        let samples = pcm.as_chunks::<2>().0.iter().map(|b| f32::from(i16::from_le_bytes(*b)) / 32768.0);
        // Ein vergifteter Mutex ist hier harmlos: es sind nur Glättungswerte.
        let f = self.0.lock().unwrap_or_else(|e| e.into_inner()).analyze(samples);
        Frame { bass: f.bass, mid: f.mid, high: f.high, beat: f.beat }
    }
}

#[derive(uniffi::Enum)]
pub enum CastPhase {
    Connecting,
    Idle,
    Loading,
    Playing,
    Paused,
    Ended,
    Failed,
    Closed,
}

#[derive(uniffi::Record)]
pub struct CastMedia {
    pub url: String,
    pub content_type: String,
    pub title: String,
    pub subtitle: String,
    pub image: String,
    pub live: bool,
    pub position: f64,
    pub speed: f64,
}

impl From<core::cast::Phase> for CastPhase {
    fn from(phase: core::cast::Phase) -> Self {
        use core::cast::Phase;
        match phase {
            Phase::Connecting => CastPhase::Connecting,
            Phase::Idle => CastPhase::Idle,
            Phase::Loading => CastPhase::Loading,
            Phase::Playing => CastPhase::Playing,
            Phase::Paused => CastPhase::Paused,
            Phase::Ended => CastPhase::Ended,
            Phase::Failed => CastPhase::Failed,
            Phase::Closed => CastPhase::Closed,
        }
    }
}

impl From<core::cast::Media> for CastMedia {
    fn from(m: core::cast::Media) -> Self {
        let core::cast::Media { url, content_type, title, subtitle, image, live, position, speed } = m;
        CastMedia { url, content_type, title, subtitle, image, live, position, speed }
    }
}

impl From<CastMedia> for core::cast::Media {
    fn from(m: CastMedia) -> Self {
        let CastMedia { url, content_type, title, subtitle, image, live, position, speed } = m;
        core::cast::Media { url, content_type, title, subtitle, image, live, position, speed }
    }
}

#[derive(uniffi::Record)]
pub struct CastStatus {
    pub phase: CastPhase,
    pub position: f64,
    pub reports: u64,
    pub duration: f64,
    pub speed: f64,
    pub volume: f64,
    pub muted: bool,
    pub fixed_volume: bool,
}

/// Gespräch mit einem Chromecast; Kotlin trägt nur die Bytes hin und her.
#[derive(uniffi::Object)]
pub struct CastTalk(Mutex<core::cast::Cast>);

impl CastTalk {
    fn talk(&self) -> std::sync::MutexGuard<'_, core::cast::Cast> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[uniffi::export]
impl CastTalk {
    /// `resume`: Sitzung vor einem Verbindungsabbruch.
    #[uniffi::constructor]
    pub fn new(resume: Option<String>) -> Self {
        CastTalk(Mutex::new(core::cast::Cast::new(resume)))
    }

    /// Falsch, wenn die Gegenseite kein Chromecast ist.
    pub fn feed(&self, bytes: Vec<u8>) -> bool {
        self.talk().feed(&bytes).is_ok()
    }

    pub fn output(&self) -> Vec<u8> {
        self.talk().output()
    }

    pub fn session(&self) -> Option<String> {
        self.talk().session()
    }

    pub fn status(&self) -> CastStatus {
        let s = self.talk().status();
        CastStatus {
            phase: s.phase.into(),
            position: s.position,
            reports: s.reports,
            duration: s.duration,
            speed: s.speed,
            volume: s.volume,
            muted: s.muted,
            fixed_volume: s.fixed_volume,
        }
    }

    pub fn load(&self, media: CastMedia) {
        self.talk().load(media.into());
    }

    pub fn ping(&self) {
        self.talk().ping();
    }

    pub fn play(&self) {
        self.talk().play();
    }

    pub fn pause(&self) {
        self.talk().pause();
    }

    pub fn stop(&self) {
        self.talk().stop();
    }

    pub fn seek(&self, seconds: f64) {
        self.talk().seek(seconds);
    }

    pub fn speed(&self, rate: f64) {
        self.talk().speed(rate);
    }

    pub fn volume(&self, level: f64) {
        self.talk().volume(level);
    }

    pub fn mute(&self, muted: bool) {
        self.talk().mute(muted);
    }

    pub fn end(&self) {
        self.talk().end();
    }
}
