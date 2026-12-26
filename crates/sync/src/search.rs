//! Der Computer sucht das Handy im WLAN. Nicht umgekehrt: So braucht er keine Ausnahme in seiner Firewall.
use std::net::IpAddr;
use std::sync::Weak;

use mdns_sd::{ServiceDaemon, ServiceEvent};

use crate::Inner;

/// Unter diesem Namen kündigt sich die Android-App an, siehe `Devices.kt`.
const SERVICE: &str = "_swissecho._udp.local.";

/// Sucht, solange dieser Wert lebt.
pub struct Search(ServiceDaemon);

impl Search {
    pub fn start(inner: Weak<Inner>) -> Option<Self> {
        let daemon = ServiceDaemon::new().inspect_err(|e| tracing::warn!("Suche im WLAN: {e}")).ok()?;
        let events = daemon.browse(SERVICE).inspect_err(|e| tracing::warn!("Suche im WLAN: {e}")).ok()?;
        std::thread::spawn(move || {
            while let Ok(event) = events.recv() {
                let ServiceEvent::ServiceResolved(info) = event else { continue };
                let Some(inner) = inner.upgrade() else { return };
                let name = info.get_fullname().split('.').next().unwrap_or_default();
                for ip in info.get_addresses_v4() {
                    inner.nearby(name, (IpAddr::V4(ip), info.get_port()).into());
                }
            }
        });
        Some(Search(daemon))
    }
}

impl Drop for Search {
    fn drop(&mut self) {
        let _ = self.0.shutdown();
    }
}
