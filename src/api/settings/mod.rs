#[macro_use]
mod macros;

#[macro_use]
mod profile;

/// Shared connection, IP, proxy, and common NetworkManager settings sections.
pub mod common;

/// Errors produced while parsing or serializing typed settings.
pub mod error;

pub use error::SettingsError;

pub use common::*;
