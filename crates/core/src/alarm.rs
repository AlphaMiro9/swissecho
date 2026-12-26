//! Wann der Radiowecker läutet und wie laut. Gerechnet wird in Ortszeit; die Sommerzeit löst auf, wer die Uhr kennt.

/// Alle sieben Wochentage als Bits, Montag zuerst.
pub const EVERY_DAY: u8 = 0b111_1111;

/// In wie vielen Tagen es um `minutes` nach Mitternacht das nächste Mal läutet, streng nach `now` (auch in Minuten).
/// `weekday` zählt ab Montag gleich 0; ohne Tage gilt der nächstmögliche.
pub fn days_ahead(minutes: u16, now: u16, weekday: u8, days: u8) -> u8 {
    let first = u8::from(minutes <= now);
    let days = days & EVERY_DAY;
    (first..first + 7).find(|ahead| days == 0 || days & (1 << ((weekday + ahead) % 7)) != 0).unwrap_or(first)
}

/// Lautstärke des Weckers: in 40 Sekunden von leise bis voll.
pub fn volume(seconds: u32) -> f32 {
    (0.08 + 0.92 * seconds as f32 / 40.0).clamp(0.08, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TUESDAY: u8 = 1;

    #[test]
    fn rings_today_or_tomorrow() {
        assert_eq!(0, days_ahead(450, 360, TUESDAY, EVERY_DAY));
        assert_eq!(1, days_ahead(450, 450, TUESDAY, EVERY_DAY));
        assert_eq!(1, days_ahead(450, 1320, TUESDAY, EVERY_DAY));
    }

    #[test]
    fn honours_weekdays() {
        assert_eq!(4, days_ahead(450, 360, TUESDAY, 0b110_0000));
        assert_eq!(7, days_ahead(450, 480, TUESDAY, 0b000_0010));
        assert_eq!(0, days_ahead(450, 360, TUESDAY, 0b000_0010));
        // Ohne Tage läutet er beim nächsten Mal.
        assert_eq!(1, days_ahead(450, 480, TUESDAY, 0));
    }

    #[test]
    fn starts_quiet_and_gets_loud() {
        assert!((volume(0) - 0.08).abs() < 0.001);
        assert!((volume(40) - 1.0).abs() < 0.001);
        assert_eq!(1.0, volume(4000));
        assert!(volume(10) < volume(20));
    }
}
