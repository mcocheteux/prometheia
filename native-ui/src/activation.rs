#[cfg(target_os = "linux")]
#[path = "activation_linux.rs"]
mod platform;

#[cfg(target_os = "windows")]
#[path = "activation_windows.rs"]
mod platform;

pub use platform::{Activation, Registration};
