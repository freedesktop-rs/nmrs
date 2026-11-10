mod connection;
mod types;

pub use connection::{
    ConnectionSection, DnsOverTls, Llmnr, Mdns, Metered, MultiConnect, SettingsType,
};
pub use types::BoolWithDefault;
