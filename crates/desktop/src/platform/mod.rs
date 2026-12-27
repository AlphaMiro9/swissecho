//! Was jedes Betriebssystem anders macht. Der Rest der App kennt nur diese Funktionen.
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
mod pinch;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
pub use linux::*;
#[cfg(target_os = "linux")]
pub use pinch::Pinch;
#[cfg(windows)]
pub use windows::*;
