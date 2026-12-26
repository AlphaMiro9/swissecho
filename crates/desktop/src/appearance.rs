//! Hell oder dunkel und die Akzentfarbe, wie Windows sie nennt. Unter Linux folgt libcosmic dem System von selbst.
use std::sync::Arc;

use cosmic::Theme;
use cosmic::cosmic_theme::ThemeBuilder;
use cosmic::cosmic_theme::palette::Srgb;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Appearance {
    pub dark: bool,
    /// Rot, Grün, Blau.
    pub accent: Option<[u8; 3]>,
}

impl Appearance {
    /// `light` ist `AppsUseLightTheme`, `accent` ist `AccentColor` (0xAABBGGRR). Fehlt ein Wert, gilt der von Windows.
    pub fn from_registry(light: Option<u32>, accent: Option<u32>) -> Self {
        let accent = accent.map(|color| {
            let [red, green, blue, _] = color.to_le_bytes();
            [red, green, blue]
        });
        Appearance { dark: light == Some(0), accent }
    }

    pub fn theme(self) -> Theme {
        let mut builder = if self.dark { ThemeBuilder::dark() } else { ThemeBuilder::light() };
        if let Some([red, green, blue]) = self.accent {
            builder = builder.accent(Srgb::new(red, green, blue).into_format());
        }
        Theme::custom(Arc::new(builder.build()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_windows_writes() {
        let blue = Appearance::from_registry(Some(0), Some(0xFFD4_7800));
        assert_eq!(Appearance { dark: true, accent: Some([0x00, 0x78, 0xD4]) }, blue);
        assert_eq!(Appearance { dark: false, accent: None }, Appearance::from_registry(None, None));
    }

    #[test]
    fn theme_follows_brightness_and_colour() {
        let dark = Appearance { dark: true, accent: Some([0, 120, 212]) }.theme();
        let light = Appearance { dark: false, accent: Some([0, 120, 212]) }.theme();
        assert!(dark.cosmic().is_dark && !light.cosmic().is_dark);
        let accent = light.cosmic().accent_color();
        assert!(accent.blue > accent.red, "{accent:?}");
    }
}
