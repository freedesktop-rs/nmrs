//! Network device enumeration and control.
//!
//! Provides functions for listing network devices, checking Wi-Fi state,
//! and enabling/disabling Wi-Fi. Uses D-Bus signals for efficient state
//! monitoring instead of polling.

use log::{debug, trace, warn};
use zbus::Connection;
use zvariant::OwnedObjectPath;

use crate::Result;
use crate::api::models::{
    BluetoothDevice, BondDevice, ConnectionError, Device, DeviceIdentity, DeviceState, TunMode,
    WiredDevice,
};
use crate::core::active_connection::is_missing_dbus_object_error;
use crate::core::bluetooth::populate_bluez_info;
use crate::core::connection::get_device_by_interface;
use crate::core::state_wait::wait_for_wifi_device_ready;
use crate::dbus::{
    NMAccessPointProxy, NMActiveConnectionProxy, NMBluetoothProxy, NMBondProxy, NMDeviceProxy,
    NMProxy, NMTunProxy, NMWiredProxy, NMWirelessProxy,
};
use crate::types::constants::device_type;
use crate::types::device_type_registry;
use crate::util::utils::get_ip_addresses_from_active_connection;

/// D-Bus interface that carries `PermHwAddress` for a device.
#[derive(Debug, PartialEq, Eq)]
enum PermHwAddressSource {
    /// `org.freedesktop.NetworkManager.Device.Wired`
    Wired,
    /// `org.freedesktop.NetworkManager.Device.Wireless`
    Wireless,
}

/// NetworkManager only exposes `PermHwAddress` on the wired and wireless
/// device interfaces; other device types have none.
fn perm_hw_address_source(raw_type: u32) -> Option<PermHwAddressSource> {
    if raw_type == device_type::WIFI {
        Some(PermHwAddressSource::Wireless)
    } else if device_type_registry::is_wired(raw_type) {
        Some(PermHwAddressSource::Wired)
    } else {
        None
    }
}

/// Reads a device's permanent (factory) MAC address.
///
/// Returns `None` without a D-Bus call for device types that have no
/// `PermHwAddress`, and `None` when NetworkManager reports it empty.
async fn read_perm_hw_address(
    conn: &Connection,
    path: &OwnedObjectPath,
    raw_type: u32,
) -> Option<String> {
    let result = match perm_hw_address_source(raw_type)? {
        PermHwAddressSource::Wired => {
            NMWiredProxy::builder(conn)
                .path(path.clone())
                .ok()?
                .build()
                .await
                .ok()?
                .perm_hw_address()
                .await
        }
        PermHwAddressSource::Wireless => {
            NMWirelessProxy::builder(conn)
                .path(path.clone())
                .ok()?
                .build()
                .await
                .ok()?
                .perm_hw_address()
                .await
        }
    };

    match result {
        Ok(addr) if !addr.is_empty() => Some(addr),
        Ok(_) => None,
        Err(e) => {
            trace!(
                "Permanent hardware address not available for {}: {e}",
                path.as_str()
            );
            None
        }
    }
}

/// Lists all network devices managed by NetworkManager.
///
/// Returns information about each device including its interface name,
/// type (Ethernet, Wi-Fi, etc.), current state, and driver.
pub(crate) async fn list_devices(conn: &Connection) -> Result<Vec<Device>> {
    let proxy = NMProxy::new(conn).await?;
    let paths = proxy
        .get_devices()
        .await
        .map_err(|e| ConnectionError::DbusOperation {
            context: "failed to get device paths from NetworkManager".to_string(),
            source: e,
        })?;

    let mut devices = Vec::new();
    for p in paths {
        let d_proxy = NMDeviceProxy::builder(conn)
            .path(p.clone())?
            .build()
            .await?;

        let interface = d_proxy
            .interface()
            .await
            .map_err(|e| ConnectionError::DbusOperation {
                context: format!("failed to get interface name for device {}", p.as_str()),
                source: e,
            })?;

        let raw_type = d_proxy
            .device_type()
            .await
            .map_err(|e| ConnectionError::DbusOperation {
                context: format!("failed to get device type for {}", interface),
                source: e,
            })?;
        let current_mac = match d_proxy.hw_address().await {
            Ok(addr) => addr,
            Err(e) => {
                warn!(
                    "Failed to get hardware address for device {}: {}",
                    interface, e
                );
                String::from("00:00:00:00:00:00")
            }
        };

        // `DeviceIdentity::permanent_mac` is not optional; devices without a
        // permanent address report their current one.
        let perm_mac = read_perm_hw_address(conn, &p, raw_type)
            .await
            .unwrap_or_else(|| current_mac.clone());

        let device_type = raw_type.into();
        let raw_state = d_proxy.state().await?;
        let state = raw_state.into();
        let managed = match d_proxy.managed().await {
            Ok(m) => Some(m),
            Err(e) => {
                trace!(
                    "Failed to get 'managed' property for device {}: {}",
                    interface, e
                );
                None
            }
        };
        let autoconnect = match d_proxy.autoconnect().await {
            Ok(value) => Some(value),
            Err(e) => {
                trace!(
                    "Failed to get 'autoconnect' property for device {}: {}",
                    interface, e
                );
                None
            }
        };
        let driver = match d_proxy.driver().await {
            Ok(d) => Some(d),
            Err(e) => {
                trace!("Failed to get driver for device {}: {}", interface, e);
                None
            }
        };
        let frequency = if raw_type == device_type::WIFI {
            match NMWirelessProxy::builder(conn)
                .path(p.clone())?
                .build()
                .await
            {
                Ok(wifi) => match wifi.active_access_point().await {
                    Ok(ap_path) if ap_path.as_str() != "/" => {
                        match NMAccessPointProxy::builder(conn)
                            .path(ap_path)?
                            .build()
                            .await
                        {
                            Ok(ap) => ap.frequency().await.ok(),
                            Err(e) => {
                                trace!("Failed to build active AP proxy for {}: {}", interface, e);
                                None
                            }
                        }
                    }
                    Ok(_) => None,
                    Err(e) => {
                        trace!("Failed to get active AP for {}: {}", interface, e);
                        None
                    }
                },
                Err(e) => {
                    trace!("Failed to build wireless proxy for {}: {}", interface, e);
                    None
                }
            }
        } else {
            None
        };

        // Get IP addresses from active connection
        let (ip4_address, ip6_address) =
            if let Ok(active_conn_path) = d_proxy.active_connection().await {
                if active_conn_path.as_str() != "/" {
                    get_ip_addresses_from_active_connection(conn, &active_conn_path).await
                } else {
                    (None, None)
                }
            } else {
                (None, None)
            };

        let speed_mbps = if device_type_registry::is_wired(raw_type) {
            async {
                let wired = NMWiredProxy::builder(conn).path(p.clone())?.build().await?;
                wired.speed().await
            }
            .await
            .ok()
        } else {
            None
        };

        let tun_mode = if raw_type == device_type::TUN {
            async {
                let tun = NMTunProxy::builder(conn).path(p.clone())?.build().await?;
                tun.mode().await
            }
            .await
            .ok()
            .and_then(|m| TunMode::from_nm_str(&m))
        } else {
            None
        };

        devices.push(Device {
            path: p.to_string(),
            interface,
            identity: DeviceIdentity::new(perm_mac, current_mac),
            device_type,
            state,
            managed,
            autoconnect,
            driver,
            ip4_address,
            ip6_address,
            frequency,
            speed_mbps,
            tun_mode,
        });
    }
    Ok(devices)
}

/// Sets whether NetworkManager may automatically activate connections on a device.
pub(crate) async fn set_device_autoconnect(
    conn: &Connection,
    interface: &str,
    autoconnect: bool,
) -> Result<()> {
    let path = get_device_by_interface(conn, interface)
        .await
        .map_err(|error| match error {
            ConnectionError::NotFound => ConnectionError::InterfaceNotFound(interface.to_string()),
            other => other,
        })?;
    let device = NMDeviceProxy::builder(conn).path(path)?.build().await?;

    device
        .set_autoconnect(autoconnect)
        .await
        .map_err(|source| ConnectionError::DbusOperation {
            context: format!("failed to set Autoconnect on {interface}"),
            source,
        })
}

/// Sets whether NetworkManager manages a device.
pub(crate) async fn set_device_managed(
    conn: &Connection,
    interface: &str,
    managed: bool,
) -> Result<()> {
    let path = get_device_by_interface(conn, interface)
        .await
        .map_err(|error| match error {
            ConnectionError::NotFound => ConnectionError::InterfaceNotFound(interface.to_string()),
            other => other,
        })?;
    let device = NMDeviceProxy::builder(conn).path(path)?.build().await?;

    device
        .set_managed(managed)
        .await
        .map_err(|source| ConnectionError::DbusOperation {
            context: format!("failed to set Managed on {interface}"),
            source,
        })
}

/// Lists wired Ethernet devices with Ethernet-specific details.
pub(crate) async fn list_wired_device_details(conn: &Connection) -> Result<Vec<WiredDevice>> {
    let proxy = NMProxy::new(conn).await?;
    let paths = proxy
        .get_devices()
        .await
        .map_err(|e| ConnectionError::DbusOperation {
            context: "failed to get device paths from NetworkManager".to_string(),
            source: e,
        })?;

    let mut devices = Vec::new();
    for p in paths {
        let d_proxy = NMDeviceProxy::builder(conn)
            .path(p.clone())?
            .build()
            .await?;

        if !device_type_registry::is_wired(d_proxy.device_type().await?) {
            continue;
        }

        let interface = d_proxy
            .interface()
            .await
            .map_err(|e| ConnectionError::DbusOperation {
                context: format!("failed to get interface name for device {}", p.as_str()),
                source: e,
            })?;
        // Some virtual or unusual devices omit HwAddress; keep the row usable.
        let hw_address = d_proxy
            .hw_address()
            .await
            .unwrap_or_else(|_| String::from("00:00:00:00:00:00"));
        let state = d_proxy.state().await?.into();

        let wired = async { NMWiredProxy::builder(conn).path(p.clone())?.build().await }
            .await
            .ok();
        let (speed_mbps, permanent_hw_address) = match &wired {
            Some(wired) => (
                wired.speed().await.ok(),
                wired.perm_hw_address().await.ok().filter(|a| !a.is_empty()),
            ),
            None => (None, None),
        };

        let active_conn_path = d_proxy.active_connection().await.ok();
        let active_connection_id = match active_conn_path.as_ref() {
            Some(path) if path.as_str() != "/" => {
                async {
                    let active = NMActiveConnectionProxy::builder(conn)
                        .path(path.clone())
                        .ok()?
                        .build()
                        .await
                        .ok()?;
                    active.id().await.ok()
                }
                .await
            }
            _ => None,
        };

        let (ip4_address, ip6_address) = match active_conn_path.as_ref() {
            Some(path) if path.as_str() != "/" => {
                get_ip_addresses_from_active_connection(conn, path).await
            }
            _ => (None, None),
        };

        devices.push(WiredDevice {
            path: p.to_string(),
            interface,
            hw_address,
            permanent_hw_address,
            speed_mbps,
            active_connection_id,
            state,
            ip4_address,
            ip6_address,
        });
    }

    Ok(devices)
}

/// Lists bond devices with their MAC address, state, carrier, and ports.
///
/// A bond or port removed between `GetDevices` and reading it is skipped;
/// every other D-Bus error is returned.
pub(crate) async fn list_bond_devices(conn: &Connection) -> Result<Vec<BondDevice>> {
    let nm = NMProxy::new(conn).await?;
    let paths = current_device_paths(&nm).await?;

    let mut bonds = Vec::new();
    for path in paths {
        match bond_device_for_path(conn, &nm, &path).await {
            Ok(Some(bond)) => bonds.push(bond),
            Ok(None) => {}
            Err(error) if device_vanished(&nm, &path, &error).await? => {
                debug!("device {path} vanished while it was being read");
            }
            Err(error) => return Err(error),
        }
    }

    Ok(bonds)
}

/// Reads one device as a bond; `None` when it's not a bond.
async fn bond_device_for_path(
    conn: &Connection,
    nm: &NMProxy<'_>,
    path: &OwnedObjectPath,
) -> Result<Option<BondDevice>> {
    let device = NMDeviceProxy::builder(conn)
        .path(path.clone())?
        .build()
        .await?;

    if device.device_type().await? != device_type::BOND {
        return Ok(None);
    }

    let interface = device
        .interface()
        .await
        .map_err(|e| ConnectionError::DbusOperation {
            context: format!("failed to get interface name for bond {}", path.as_str()),
            source: e,
        })?;
    let hw_address = device
        .hw_address()
        .await
        .map_err(|e| ConnectionError::DbusOperation {
            context: format!("failed to get HwAddress of bond {}", path.as_str()),
            source: e,
        })?;
    let state = device.state().await?.into();

    let bond = NMBondProxy::builder(conn)
        .path(path.clone())?
        .build()
        .await?;
    let carrier = bond
        .carrier()
        .await
        .map_err(|e| ConnectionError::DbusOperation {
            context: format!("failed to get Carrier of bond {}", path.as_str()),
            source: e,
        })?;

    let port_paths = bond
        .slaves()
        .await
        .map_err(|e| ConnectionError::DbusOperation {
            context: format!("failed to get Slaves of bond {}", path.as_str()),
            source: e,
        })?;

    let mut ports = Vec::with_capacity(port_paths.len());
    for port_path in port_paths {
        match bond_port_interface_name(conn, &port_path).await {
            Ok(name) => ports.push(name),
            Err(error) if device_vanished(nm, &port_path, &error).await? => {
                debug!("port {port_path} of bond {interface} vanished while it was being read");
            }
            Err(error) => return Err(error),
        }
    }

    Ok(Some(BondDevice {
        path: path.to_string(),
        interface,
        hw_address,
        state,
        carrier,
        ports,
    }))
}

/// Reads the interface name of one of a bond's `Slaves`.
async fn bond_port_interface_name(conn: &Connection, path: &OwnedObjectPath) -> Result<String> {
    let port = NMDeviceProxy::builder(conn)
        .path(path.clone())?
        .build()
        .await?;
    port.interface()
        .await
        .map_err(|e| ConnectionError::DbusOperation {
            context: format!("failed to get interface name for port {}", path.as_str()),
            source: e,
        })
}

/// Device paths from `GetDevices`, read fresh on every call.
async fn current_device_paths(nm: &NMProxy<'_>) -> Result<Vec<OwnedObjectPath>> {
    nm.get_devices()
        .await
        .map_err(|e| ConnectionError::DbusOperation {
            context: "failed to get device paths from NetworkManager".to_string(),
            source: e,
        })
}

/// Whether `error` came from `path` having been removed: a missing-object
/// D-Bus error, confirmed by `path` no longer being in `GetDevices`.
async fn device_vanished(
    nm: &NMProxy<'_>,
    path: &OwnedObjectPath,
    error: &ConnectionError,
) -> Result<bool> {
    if !is_missing_dbus_object_error(error) {
        return Ok(false);
    }
    Ok(!current_device_paths(nm).await?.contains(path))
}

/// Returns `true` if any network device is in a transitional state
/// (preparing, configuring, authenticating, obtaining IP, etc.).
///
/// Useful for guarding against concurrent connection attempts.
pub(crate) async fn is_connecting(conn: &Connection) -> Result<bool> {
    let nm = NMProxy::new(conn).await?;
    let devices = nm.get_devices().await?;

    for dp in devices {
        let dev = NMDeviceProxy::builder(conn)
            .path(dp.clone())?
            .build()
            .await?;

        let raw_state = dev
            .state()
            .await
            .map_err(|e| ConnectionError::DbusOperation {
                context: format!("failed to get state for device {}", dp.as_str()),
                source: e,
            })?;

        let state: DeviceState = raw_state.into();
        if state.is_transitional() {
            return Ok(true);
        }
    }

    Ok(false)
}

/// Returns `true` if the device with the given interface name is in a
/// transitional state.
///
/// Returns `false` if no device matches the interface name.
pub(crate) async fn is_connecting_on_interface(conn: &Connection, interface: &str) -> Result<bool> {
    let path = match get_device_by_interface(conn, interface).await {
        Ok(p) => p,
        Err(ConnectionError::NotFound) => return Ok(false),
        Err(e) => return Err(e),
    };

    let dev = NMDeviceProxy::builder(conn)
        .path(path.clone())?
        .build()
        .await?;

    let raw_state = dev
        .state()
        .await
        .map_err(|e| ConnectionError::DbusOperation {
            context: format!("failed to get state for device {}", path.as_str()),
            source: e,
        })?;

    Ok(DeviceState::from(raw_state).is_transitional())
}

pub(crate) async fn list_bluetooth_devices(conn: &Connection) -> Result<Vec<BluetoothDevice>> {
    let proxy = NMProxy::new(conn).await?;
    let paths = proxy.get_devices().await?;

    let mut devices = Vec::new();
    for p in paths {
        // So we can get the device type and state
        let d_proxy = NMDeviceProxy::builder(conn)
            .path(p.clone())?
            .build()
            .await?;

        // Only process Bluetooth devices
        let dev_type = d_proxy
            .device_type()
            .await
            .map_err(|e| ConnectionError::DbusOperation {
                context: format!(
                    "failed to get device type for {} during Bluetooth scan",
                    p.as_str()
                ),
                source: e,
            })?;

        if dev_type != device_type::BLUETOOTH {
            continue;
        }

        // Bluetooth-specific proxy
        // to get BD_ADDR and capabilities
        let bd_proxy = NMBluetoothProxy::builder(conn)
            .path(p.clone())?
            .build()
            .await?;

        let bdaddr = bd_proxy
            .hw_address()
            .await
            .unwrap_or_else(|_| String::from("00:00:00:00:00:00"));
        let bt_caps = bd_proxy.bt_capabilities().await?;
        let raw_state = d_proxy.state().await?;
        let state = raw_state.into();

        let bluez_info = populate_bluez_info(conn, &bdaddr, None).await?;

        devices.push(BluetoothDevice::new(
            bdaddr,
            bluez_info.0,
            bluez_info.1,
            bt_caps,
            state,
        ));
    }
    Ok(devices)
}

/// Waits for a Wi-Fi device to become ready for operations.
///
/// Uses D-Bus signals to efficiently wait until a Wi-Fi device reaches
/// either Disconnected or Activated state, indicating it's ready for
/// scanning or connection operations. This is useful after enabling Wi-Fi,
/// as the device may take time to initialize.
///
/// Returns `WifiNotReady` if no Wi-Fi device becomes ready within the timeout.
pub(crate) async fn wait_for_wifi_ready(conn: &Connection) -> Result<()> {
    let nm = NMProxy::new(conn).await?;
    let devices = nm.get_devices().await?;
    let mut pending_wifi_device = None;
    let mut found_wifi_device = false;

    // Prefer a ready device. An unmanaged radio can appear before a usable one.
    // A managed radio can temporarily be Unavailable while rfkill is lifted,
    // so keep it as a wait candidate.
    for dev_path in devices {
        let dev = NMDeviceProxy::builder(conn)
            .path(dev_path.clone())?
            .build()
            .await?;

        if dev.device_type().await? != device_type::WIFI {
            continue;
        }

        found_wifi_device = true;

        debug!("Found Wi-Fi device, checking whether it is ready");

        let current_state = dev.state().await?;
        let state = DeviceState::from(current_state);

        if state == DeviceState::Disconnected || state == DeviceState::Activated {
            debug!("Wi-Fi device already ready");
            return Ok(());
        }

        if state != DeviceState::Unmanaged && pending_wifi_device.is_none() {
            pending_wifi_device = Some(dev_path);
        }
    }

    if let Some(dev_path) = pending_wifi_device {
        let dev = NMDeviceProxy::builder(conn).path(dev_path)?.build().await?;
        return wait_for_wifi_device_ready(&dev).await;
    }

    if found_wifi_device {
        Err(ConnectionError::WifiNotReady)
    } else {
        Err(ConnectionError::NoWifiDevice)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn perm_hw_address_is_read_from_the_type_specific_interface() {
        assert_eq!(
            perm_hw_address_source(device_type::WIFI),
            Some(PermHwAddressSource::Wireless)
        );
        assert_eq!(
            perm_hw_address_source(device_type::ETHERNET),
            Some(PermHwAddressSource::Wired)
        );
        assert_eq!(
            perm_hw_address_source(device_type::VETH),
            Some(PermHwAddressSource::Wired)
        );
    }

    #[test]
    fn perm_hw_address_is_not_requested_for_other_device_types() {
        // Loopback (32) and WireGuard (29) have no `PermHwAddress`.
        for raw_type in [device_type::BLUETOOTH, 29, 32] {
            assert_eq!(perm_hw_address_source(raw_type), None, "type {raw_type}");
        }
    }
}
