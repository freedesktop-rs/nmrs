//! NetworkManager Bond Device Proxy

use zbus::Result;
use zbus::proxy;

/// Proxy for bond devices.
///
/// Port devices come from `Device.Ports` on `NMDeviceProxy`; the deprecated
/// `Slaves` and `HwAddress` properties of this interface are not used.
#[proxy(
    interface = "org.freedesktop.NetworkManager.Device.Bond",
    default_service = "org.freedesktop.NetworkManager"
)]
pub trait NMBond {
    /// Whether the bond has carrier.
    #[zbus(property)]
    fn carrier(&self) -> Result<bool>;
}
