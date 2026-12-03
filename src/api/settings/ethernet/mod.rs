mod section;

pub use section::{Duplex, EthernetSection, PortType, S390NettypeType};

define_typed_profile! {
    /// Typed editable representation of a saved Ethernet connection profile.
    EthernetSettings {
        /// Ethernet settings.
        ethernet: EthernetSection = "802-3-ethernet",
    }
}
