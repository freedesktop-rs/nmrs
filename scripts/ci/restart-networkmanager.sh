#!/usr/bin/env bash

# Restarts the NetworkManager started by run-networkmanager-tests.sh. The
# restart integration test runs it through NMRS_RESTART_NETWORKMANAGER.

set -euo pipefail

readonly pid_file="${NMRS_NETWORKMANAGER_PID_FILE:?}"
readonly config="${NMRS_NETWORKMANAGER_CONFIG:?}"
readonly log="${NMRS_NETWORKMANAGER_LOG:?}"

pid="$(<"${pid_file}")"
kill "${pid}"

# The harness reaps its own child late, so a stopped daemon can linger as a
# zombie.
while [[ -e "/proc/${pid}" && "$(cut -d' ' -f3 "/proc/${pid}/stat" 2>/dev/null)" != Z ]]; do
    sleep 0.1
done

NetworkManager \
    --config="${config}" \
    --no-daemon \
    --log-level=INFO >>"${log}" 2>&1 &
printf '%s\n' "$!" >"${pid_file}"

for _ in $(seq 1 30); do
    if nmcli --terse --fields RUNNING general 2>/dev/null | grep --quiet '^running$'; then
        exit 0
    fi
    sleep 1
done

echo "NetworkManager did not come back after the restart" >&2
exit 1
