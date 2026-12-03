mod ieee_auth;
mod wireless;
mod wireless_security;

pub use ieee_auth::{
    IeeeAuthCert, IeeeAuthEap, IeeeAuthPhaseTwoAuth, IeeeAuthPhaseTwoAutheap, IeeeAuthSection,
};
pub use wireless::{
    MacAddressRandomization, WirelessBand, WirelessMode, WirelessPowersave, WirelessSection,
};
pub use wireless_security::{
    FilsMode, GroupCipher, PairwiseCipher, PmfMode, WepKeyType, WirelessAuthAlg, WirelessProtocol,
    WirelessSecurityKeyMgmt, WirelessSecuritySection,
};

define_typed_profile! {
    /// Typed editable representation of a saved Wi-Fi connection profile.
    WiFiSettings {
        /// Wireless settings.
        wifi: WirelessSection = "802-11-wireless",
        /// Optional wireless-security settings.
        wifi_security: Option<WirelessSecuritySection> = "802-11-wireless-security",
        /// Optional IEEE 802.1X authentication settings.
        ieee_auth: Option<IeeeAuthSection> = "802-1x",
    }
}
