#!/usr/bin/env bash

set -euo pipefail

readonly mode="${1:-all}"
readonly script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
readonly project_root="$(cd "${script_dir}/../.." && pwd)"
readonly runtime_dir="$(mktemp -d "${TMPDIR:-/tmp}/nmrs-integration.XXXXXX")"
readonly dbus_log="${runtime_dir}/dbus.log"
readonly udev_log="${runtime_dir}/udev.log"
readonly networkmanager_log="${runtime_dir}/networkmanager.log"
readonly hostapd_log="${runtime_dir}/hostapd.log"
readonly sae_hostapd_log="${runtime_dir}/sae-hostapd.log"
readonly dnsmasq_log="${runtime_dir}/dnsmasq.log"
readonly sae_dnsmasq_log="${runtime_dir}/sae-dnsmasq.log"
readonly wired_dnsmasq_log="${runtime_dir}/wired-dnsmasq.log"
readonly wpa_supplicant_log="${runtime_dir}/wpa_supplicant.log"
readonly hostapd_config="${runtime_dir}/hostapd.conf"
readonly sae_hostapd_config="${runtime_dir}/sae-hostapd.conf"
readonly networkmanager_config="${runtime_dir}/NetworkManager.conf"
readonly networkmanager_pid_file="${runtime_dir}/networkmanager.pid"
readonly dnsmasq_leases="${runtime_dir}/dnsmasq.leases"
readonly sae_dnsmasq_leases="${runtime_dir}/sae-dnsmasq.leases"
readonly wired_dnsmasq_leases="${runtime_dir}/wired-dnsmasq.leases"
readonly hwsim_ssid="nmrs-hwsim"
readonly hwsim_password="nmrs-hwsim-password"
readonly hwsim_gateway="192.168.250.1"
# Second access point on its own radio, advertising SAE without PSK.
# WPA3-Personal rejects `key-mgmt=wpa-psk`, which is what the SAE integration
# test exercises.
readonly hwsim_sae_ssid="nmrs-hwsim-sae"
readonly hwsim_sae_password="nmrs-hwsim-sae-password"
readonly hwsim_sae_gateway="192.168.252.1"
readonly wired_client_interface="nmrs-client"
readonly wired_server_interface="nmrs-server"
readonly wired_gateway="192.168.251.1"
readonly wireguard_interface="wg-nmrs-agent"
readonly bond_controller_interface="nmrs-bond"
readonly bond_port_interface="nmrs-bond-port"
readonly bond_peer_interface="nmrs-bond-peer"
dbus_pid=""
udev_pid=""
networkmanager_pid=""
hostapd_pid=""
sae_hostapd_pid=""
dnsmasq_pid=""
sae_dnsmasq_pid=""
wired_dnsmasq_pid=""
wpa_supplicant_pid=""
hwsim_station_interface=""
hwsim_sae_ap_interface=""
wired_veth_created=false
bond_veth_created=false

stop_process() {
    local pid="$1"

    if [[ -n "${pid}" ]] && kill -0 "${pid}" 2>/dev/null; then
        kill "${pid}" || true
        wait "${pid}" || true
    fi
}

cleanup() {
    local exit_code=$?

    # The restart test replaces the NetworkManager this script started.
    if [[ -s "${networkmanager_pid_file}" ]]; then
        networkmanager_pid="$(<"${networkmanager_pid_file}")"
    fi
    stop_process "${networkmanager_pid}"
    stop_process "${wpa_supplicant_pid}"
    stop_process "${dnsmasq_pid}"
    stop_process "${sae_dnsmasq_pid}"
    stop_process "${wired_dnsmasq_pid}"
    stop_process "${hostapd_pid}"
    stop_process "${sae_hostapd_pid}"
    if [[ "${wired_veth_created}" == true ]] && ip link show "${wired_client_interface}" >/dev/null 2>&1; then
        ip link delete "${wired_client_interface}" || true
    fi
    if [[ "${bond_veth_created}" == true ]] && ip link show "${bond_port_interface}" >/dev/null 2>&1; then
        ip link delete "${bond_port_interface}" || true
    fi
    stop_process "${udev_pid}"
    stop_process "${dbus_pid}"

    if (( exit_code != 0 )); then
        echo "Integration harness failed; service logs follow:" >&2
        for log_file in \
            "${dbus_log}" \
            "${udev_log}" \
            "${networkmanager_log}" \
            "${wpa_supplicant_log}" \
            "${hostapd_log}" \
            "${sae_hostapd_log}" \
            "${dnsmasq_log}" \
            "${sae_dnsmasq_log}" \
            "${wired_dnsmasq_log}"; do
            if [[ -s "${log_file}" ]]; then
                printf '\n===== %s =====\n' "$(basename "${log_file}")" >&2
                cat "${log_file}" >&2 || true
            fi
        done
    fi

    rm -rf "${runtime_dir}"
}

print_networkmanager_log() {
    echo "NetworkManager did not become ready. Its log follows:" >&2
    cat "${networkmanager_log}" >&2 || true
}

print_hostapd_log() {
    echo "hostapd did not become ready. Its log follows:" >&2
    cat "${hostapd_log}" >&2 || true
}

print_sae_hostapd_log() {
    echo "The SAE hostapd did not become ready. Its log follows:" >&2
    cat "${sae_hostapd_log}" >&2 || true
}

# Starts one hostapd per access point and waits for its beacon.
start_hostapd() {
    local config="$1" log="$2" pid

    hostapd "${config}" >"${log}" 2>&1 &
    pid=$!

    for _ in $(seq 1 15); do
        if grep --quiet 'AP-ENABLED' "${log}"; then
            break
        fi

        if ! kill -0 "${pid}" 2>/dev/null; then
            return 1
        fi

        sleep 1
    done

    if ! grep --quiet 'AP-ENABLED' "${log}"; then
        return 1
    fi

    printf '%s\n' "${pid}"
}

print_wpa_supplicant_log() {
    echo "wpa_supplicant did not become ready. Its log follows:" >&2
    cat "${wpa_supplicant_log}" >&2 || true
}

print_dnsmasq_log() {
    echo "dnsmasq did not become ready. Its log follows:" >&2
    cat "${dnsmasq_log}" >&2 || true
}

print_sae_dnsmasq_log() {
    echo "The SAE dnsmasq did not become ready. Its log follows:" >&2
    cat "${sae_dnsmasq_log}" >&2 || true
}

start_dbus() {
    mkdir -p /run/dbus
    rm -f /run/dbus/system_bus_socket

    dbus-daemon \
        --config-file="${project_root}/scripts/ci/dbus-system.conf" \
        --nofork \
        --nopidfile >"${dbus_log}" 2>&1 &
    dbus_pid=$!

    for _ in $(seq 1 15); do
        if dbus-send \
            --system \
            --dest=org.freedesktop.DBus \
            --type=method_call \
            --print-reply \
            /org/freedesktop/DBus \
            org.freedesktop.DBus.ListNames >/dev/null 2>&1; then
            return
        fi

        if ! kill -0 "${dbus_pid}" 2>/dev/null; then
            echo "The isolated system D-Bus exited before becoming ready" >&2
            cat "${dbus_log}" >&2 || true
            exit 1
        fi

        sleep 1
    done

    echo "The isolated system D-Bus did not become ready" >&2
    cat "${dbus_log}" >&2 || true
    exit 1
}

start_udev() {
    local udevd

    if [[ -x /usr/lib/systemd/systemd-udevd ]]; then
        udevd=/usr/lib/systemd/systemd-udevd
    elif [[ -x /lib/systemd/systemd-udevd ]]; then
        udevd=/lib/systemd/systemd-udevd
    else
        echo "systemd-udevd is required for deterministic veth initialization" >&2
        exit 1
    fi

    mkdir -p /run/udev
    "${udevd}" --debug --resolve-names=never >"${udev_log}" 2>&1 &
    udev_pid=$!

    for _ in $(seq 1 15); do
        if udevadm control --ping >/dev/null 2>&1; then
            return
        fi
        if ! kill -0 "${udev_pid}" 2>/dev/null; then
            echo "The private udev daemon exited before becoming ready" >&2
            cat "${udev_log}" >&2 || true
            exit 1
        fi
        sleep 1
    done

    echo "The private udev daemon did not become ready" >&2
    cat "${udev_log}" >&2 || true
    exit 1
}

start_wpa_supplicant() {
    mkdir -p /run/wpa_supplicant

    wpa_supplicant \
        -u \
        -s \
        -O /run/wpa_supplicant \
        -f "${wpa_supplicant_log}" > /dev/null 2>&1 &
    wpa_supplicant_pid=$!

    for _ in $(seq 1 15); do
        if dbus-send \
            --system \
            --dest=org.freedesktop.DBus \
            --type=method_call \
            --print-reply \
            /org/freedesktop/DBus \
            org.freedesktop.DBus.NameHasOwner \
            string:fi.w1.wpa_supplicant1 2>/dev/null | grep --quiet 'boolean true'; then
            return
        fi

        if ! kill -0 "${wpa_supplicant_pid}" 2>/dev/null; then
            print_wpa_supplicant_log
            exit 1
        fi

        sleep 1
    done

    print_wpa_supplicant_log
    exit 1
}

setup_hwsim_access_point() {
    local ap_interface
    local -a wifi_interfaces

    mapfile -t wifi_interfaces < <(
        iw dev | awk '$1 == "Interface" { print $2 }' |
            while read -r interface; do
                if ethtool -i "${interface}" 2>/dev/null | grep --fixed-strings --quiet 'driver: mac80211_hwsim'; then
                    printf '%s\n' "${interface}"
                fi
            done | sort
    )
    if (( ${#wifi_interfaces[@]} != 3 )); then
        echo "Expected exactly three mac80211_hwsim interfaces, found ${#wifi_interfaces[@]}" >&2
        iw dev >&2 || true
        exit 1
    fi

    ap_interface="${wifi_interfaces[0]}"
    hwsim_sae_ap_interface="${wifi_interfaces[1]}"
    hwsim_station_interface="${wifi_interfaces[2]}"

    printf '%s\n' \
        "interface=${ap_interface}" \
        'driver=nl80211' \
        "ssid=${hwsim_ssid}" \
        'hw_mode=g' \
        'channel=1' \
        'wpa=2' \
        "wpa_passphrase=${hwsim_password}" \
        'wpa_key_mgmt=WPA-PSK' \
        'rsn_pairwise=CCMP' >"${hostapd_config}"

    # SAE-only: no WPA-PSK in wpa_key_mgmt, and PMF required, as WPA3-Personal
    # mandates. NetworkManager rejects a wpa-psk profile against it, which is
    # what makes it a useful fixture. It gets its own radio and hostapd
    # process; a second BSS on the PSK radio did not initialize under hwsim.
    printf '%s\n' \
        "interface=${hwsim_sae_ap_interface}" \
        'driver=nl80211' \
        "ssid=${hwsim_sae_ssid}" \
        'hw_mode=g' \
        'channel=1' \
        'wpa=2' \
        "sae_password=${hwsim_sae_password}" \
        'wpa_key_mgmt=SAE' \
        'rsn_pairwise=CCMP' \
        'ieee80211w=2' \
        'sae_require_mfp=1' >"${sae_hostapd_config}"

    if ! hostapd_pid="$(start_hostapd "${hostapd_config}" "${hostapd_log}")"; then
        print_hostapd_log
        exit 1
    fi
    if ! sae_hostapd_pid="$(start_hostapd "${sae_hostapd_config}" "${sae_hostapd_log}")"; then
        print_sae_hostapd_log
        exit 1
    fi

    ip link set "${ap_interface}" up
    ip address replace "${hwsim_gateway}/24" dev "${ap_interface}"
    ip link set "${hwsim_sae_ap_interface}" up
    ip address replace "${hwsim_sae_gateway}/24" dev "${hwsim_sae_ap_interface}"

    # NetworkManager's activation does not complete until DHCP succeeds. Run a
    # DHCP-only dnsmasq bound to the hwsim AP interface; port=0 avoids exposing
    # a DNS listener in the host network namespace used by the WiFi container.
    dnsmasq \
        --no-daemon \
        --conf-file=/dev/null \
        --interface="${ap_interface}" \
        --bind-interfaces \
        --port=0 \
        --dhcp-authoritative \
        --dhcp-range=192.168.250.10,192.168.250.50,255.255.255.0,1h \
        --dhcp-option=3,"${hwsim_gateway}" \
        --dhcp-leasefile="${dnsmasq_leases}" \
        --log-dhcp >"${dnsmasq_log}" 2>&1 &
    dnsmasq_pid=$!

    for _ in $(seq 1 10); do
        if grep --quiet 'DHCP, IP range' "${dnsmasq_log}"; then
            break
        fi

        if ! kill -0 "${dnsmasq_pid}" 2>/dev/null; then
            print_dnsmasq_log
            exit 1
        fi

        sleep 1
    done

    if ! kill -0 "${dnsmasq_pid}" 2>/dev/null; then
        print_dnsmasq_log
        exit 1
    fi

    # The SAE radio is a separate L2 segment, so it needs its own DHCP server
    # on its own subnet. A second instance keeps the PSK setup untouched.
    dnsmasq \
        --no-daemon \
        --conf-file=/dev/null \
        --interface="${hwsim_sae_ap_interface}" \
        --bind-interfaces \
        --port=0 \
        --dhcp-authoritative \
        --dhcp-range=192.168.252.10,192.168.252.50,255.255.255.0,1h \
        --dhcp-option=3,"${hwsim_sae_gateway}" \
        --dhcp-leasefile="${sae_dnsmasq_leases}" \
        --log-dhcp >"${sae_dnsmasq_log}" 2>&1 &
    sae_dnsmasq_pid=$!

    for _ in $(seq 1 10); do
        if grep --quiet 'DHCP, IP range' "${sae_dnsmasq_log}"; then
            break
        fi

        if ! kill -0 "${sae_dnsmasq_pid}" 2>/dev/null; then
            print_sae_dnsmasq_log
            exit 1
        fi

        sleep 1
    done

    if ! kill -0 "${sae_dnsmasq_pid}" 2>/dev/null; then
        print_sae_dnsmasq_log
        exit 1
    fi

    # Keep NetworkManager away from the runner's interfaces and AP radio.
    printf '%s\n' \
        '[main]' \
        'plugins=keyfile' \
        'no-auto-default=*' \
        'auth-polkit=root-only' \
        'dhcp=internal' \
        '' \
        '[keyfile]' \
        "unmanaged-devices=*,except:interface-name:${hwsim_station_interface}" \
        '' \
        '[device-hwsim-station]' \
        "match-device=interface-name:=${hwsim_station_interface}" \
        'managed=1' >"${networkmanager_config}"
}

setup_veth_network() {
    local managed_interface unmanaged_devices="*"

    # The pair normally disappears with its container namespace. Remove a
    # stale pair defensively for interactive/reused-container runs.
    if ip link show "${wired_client_interface}" >/dev/null 2>&1; then
        ip link delete "${wired_client_interface}"
    elif ip link show "${wired_server_interface}" >/dev/null 2>&1; then
        ip link delete "${wired_server_interface}"
    fi
    ip link add "${wired_client_interface}" type veth peer name "${wired_server_interface}"
    wired_veth_created=true
    ip address replace "${wired_gateway}/24" dev "${wired_server_interface}"
    ip link set "${wired_server_interface}" up
    ip link set "${wired_client_interface}" up
    udevadm trigger --action=add --subsystem-match=net
    udevadm settle --timeout=10

    dnsmasq \
        --no-daemon \
        --conf-file=/dev/null \
        --interface="${wired_server_interface}" \
        --bind-interfaces \
        --port=0 \
        --dhcp-authoritative \
        --dhcp-range=192.168.251.10,192.168.251.50,255.255.255.0,1h \
        --dhcp-option=3,"${wired_gateway}" \
        --dhcp-leasefile="${wired_dnsmasq_leases}" \
        --log-dhcp >"${wired_dnsmasq_log}" 2>&1 &
    wired_dnsmasq_pid=$!

    for _ in $(seq 1 10); do
        if grep --quiet 'DHCP, IP range' "${wired_dnsmasq_log}"; then
            break
        fi
        if ! kill -0 "${wired_dnsmasq_pid}" 2>/dev/null; then
            echo "Wired dnsmasq exited before becoming ready" >&2
            cat "${wired_dnsmasq_log}" >&2 || true
            exit 1
        fi
        sleep 1
    done
    if ! kill -0 "${wired_dnsmasq_pid}" 2>/dev/null; then
        echo "Wired dnsmasq did not become ready" >&2
        cat "${wired_dnsmasq_log}" >&2 || true
        exit 1
    fi

    # Docker's eth0 stays visible but unmanaged. Only the private veth client
    # may be selected by the isolated NetworkManager wired test, and only the
    # bond and its veth port by the bond test; the port's peer stays unmanaged.
    for managed_interface in \
        "${wired_client_interface}" \
        "${wireguard_interface}" \
        "${bond_controller_interface}" \
        "${bond_port_interface}"; do
        unmanaged_devices+=",except:interface-name:${managed_interface}"
    done
    printf '%s\n' \
        '[main]' \
        'plugins=keyfile' \
        'no-auto-default=*' \
        'auth-polkit=root-only' \
        'dhcp=internal' \
        '' \
        '[keyfile]' \
        "unmanaged-devices=${unmanaged_devices}" \
        '' \
        '[device-veth-client]' \
        "match-device=interface-name:=${wired_client_interface}" \
        'managed=1' \
        '' \
        '[device-wireguard]' \
        "match-device=interface-name:=${wireguard_interface}" \
        'managed=1' \
        '' \
        '[device-bond-port]' \
        "match-device=interface-name:=${bond_port_interface}" \
        'managed=1' >"${networkmanager_config}"
}

# Runs after the wired tests: connect_wired() takes the first managed Ethernet
# device, so the port must not exist while they run.
setup_bond_port() {
    # A bond port profile is 802-3-ethernet, which NetworkManager only matches
    # to an Ethernet-type device (veth, not dummy). The peer is brought up
    # so the port has a carrier through the bond.
    if ip link show "${bond_port_interface}" >/dev/null 2>&1; then
        ip link delete "${bond_port_interface}"
    elif ip link show "${bond_peer_interface}" >/dev/null 2>&1; then
        ip link delete "${bond_peer_interface}"
    fi
    ip link add "${bond_port_interface}" type veth peer name "${bond_peer_interface}"
    bond_veth_created=true
    ip link set "${bond_peer_interface}" up
    ip link set "${bond_port_interface}" up
    udevadm trigger --action=add --subsystem-match=net
    udevadm settle --timeout=10
    wait_for_managed_device "${bond_port_interface}" ethernet
}

# Runs last: restarting NetworkManager would disturb any test after it.
run_networkmanager_restart_tests() {
    NMRS_REQUIRE_NETWORKMANAGER_RESTART=1 \
        NMRS_RESTART_NETWORKMANAGER="${script_dir}/restart-networkmanager.sh" \
        NMRS_NETWORKMANAGER_PID_FILE="${networkmanager_pid_file}" \
        NMRS_NETWORKMANAGER_CONFIG="${networkmanager_config}" \
        NMRS_NETWORKMANAGER_LOG="${networkmanager_log}" \
        cargo test --locked --test integration_test --all-features \
        nm_restart_ -- --ignored --test-threads=1
}

wait_for_managed_device() {
    local interface="$1" device_type="$2" device_state=""

    # NetworkManager may not have seen a newly created interface yet.
    for _ in $(seq 1 30); do
        if nmcli device show "${interface}" >/dev/null 2>&1; then
            break
        fi
        sleep 1
    done

    nmcli device set "${interface}" managed yes

    for _ in $(seq 1 30); do
        device_state="$(
            nmcli --terse --fields DEVICE,TYPE,STATE device status |
                awk -F: -v interface="${interface}" -v device_type="${device_type}" \
                    '$1 == interface && $2 == device_type { print $3; exit }'
        )"
        if [[ "${device_state}" == "disconnected" || "${device_state}" == "connected" ]]; then
            return
        fi
        sleep 1
    done

    echo "NetworkManager did not make ${interface} ready" >&2
    nmcli device status >&2 || true
    nmcli -f GENERAL.DEVICE,GENERAL.TYPE,GENERAL.STATE,GENERAL.REASON,GENERAL.NM-MANAGED \
        device show "${interface}" >&2 || true
    print_networkmanager_log
    exit 1
}

trap cleanup EXIT

case "${mode}" in
    all|integration|wifi-integration|shell) ;;
    *)
        echo "Usage: $0 [all|integration|wifi-integration|shell]" >&2
        exit 2
        ;;
esac

if [[ "${mode}" == "wifi-integration" ]]; then
    setup_hwsim_access_point
elif [[ "${mode}" == "all" || "${mode}" == "integration" ]]; then
    start_udev
    setup_veth_network
fi

start_dbus

if [[ "${mode}" == "wifi-integration" ]]; then
    start_wpa_supplicant

    NetworkManager \
        --config="${networkmanager_config}" \
        --no-daemon \
        --log-level=INFO >"${networkmanager_log}" 2>&1 &
elif [[ "${mode}" == "all" || "${mode}" == "integration" ]]; then
    NetworkManager \
        --config="${networkmanager_config}" \
        --no-daemon \
        --log-level=INFO >"${networkmanager_log}" 2>&1 &
else
    NetworkManager --no-daemon --log-level=INFO >"${networkmanager_log}" 2>&1 &
fi
networkmanager_pid=$!
printf '%s\n' "${networkmanager_pid}" >"${networkmanager_pid_file}"

for _ in $(seq 1 30); do
    if nmcli --terse --fields RUNNING general 2>/dev/null | grep --quiet '^running$'; then
        break
    fi

    if ! kill -0 "${networkmanager_pid}" 2>/dev/null; then
        print_networkmanager_log
        exit 1
    fi

    sleep 1
done

if ! nmcli --terse --fields RUNNING general 2>/dev/null | grep --quiet '^running$'; then
    print_networkmanager_log
    exit 1
fi

nmcli general status

export NMRS_REQUIRE_NETWORKMANAGER=1

if [[ "${mode}" == "wifi-integration" ]]; then
    nmcli device set "${hwsim_station_interface}" managed yes
    nmcli radio wifi on

    for _ in $(seq 1 30); do
        station_state="$(nmcli --terse --fields DEVICE,TYPE,STATE device status | awk -F: -v interface="${hwsim_station_interface}" '$1 == interface && $2 == "wifi" { print $3; exit }')"
        if [[ "${station_state}" == "disconnected" || "${station_state}" == "connected" ]]; then
            break
        fi

        sleep 1
    done

    if [[ "${station_state:-}" != "disconnected" && "${station_state:-}" != "connected" ]]; then
        echo "NetworkManager did not make ${hwsim_station_interface} ready for scanning" >&2
        nmcli device status >&2 || true
        nmcli -f GENERAL.DEVICE,GENERAL.TYPE,GENERAL.STATE,GENERAL.REASON,GENERAL.NM-MANAGED \
            device show "${hwsim_station_interface}" >&2 || true
        print_networkmanager_log
        print_wpa_supplicant_log
        exit 1
    fi

    export NMRS_REQUIRE_WIFI=1
    export NMRS_EXPECT_WIFI_SSID="${hwsim_ssid}"
    export NMRS_WIFI_PASSWORD="${hwsim_password}"
    export NMRS_WIFI_INTERFACE="${hwsim_station_interface}"
    export NMRS_REQUIRE_WIFI_SAE=1
    export NMRS_EXPECT_WIFI_SAE_SSID="${hwsim_sae_ssid}"
    export NMRS_WIFI_SAE_PASSWORD="${hwsim_sae_password}"
elif [[ "${mode}" == "all" || "${mode}" == "integration" ]]; then
    wait_for_managed_device "${wired_client_interface}" ethernet

    export NMRS_REQUIRE_WIRED=1
    export NMRS_WIRED_INTERFACE="${wired_client_interface}"
    export NMRS_REQUIRE_BOND=1
    export NMRS_BOND_INTERFACE="${bond_controller_interface}"
    export NMRS_BOND_PORT_INTERFACE="${bond_port_interface}"
fi

case "${mode}" in
    all)
        cargo test --locked --all-features --workspace
        cargo test --locked --test integration_test --all-features \
            networkmanager_ -- --ignored --test-threads=1
        cargo test --locked --test integration_test --all-features \
            wired_ -- --ignored --test-threads=1
        setup_bond_port
        cargo test --locked --test integration_test --all-features \
            bond_device_ -- --ignored --test-threads=1
        run_networkmanager_restart_tests
        ;;
    integration)
        cargo test --locked --test integration_test --all-features \
            networkmanager_ -- --ignored --test-threads=1
        cargo test --locked --test integration_test --all-features \
            wired_ -- --ignored --test-threads=1
        setup_bond_port
        cargo test --locked --test integration_test --all-features \
            bond_device_ -- --ignored --test-threads=1
        run_networkmanager_restart_tests
        ;;
    wifi-integration)
        cargo test --locked --test integration_test --all-features \
            wifi_ -- --ignored --test-threads=1
        ;;
    shell)
        bash
        ;;
esac
