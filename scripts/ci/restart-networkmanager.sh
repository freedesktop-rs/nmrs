#!/usr/bin/env bash

# Restarts the NetworkManager started by run-networkmanager-tests.sh. The
# restart integration test runs it through NMRS_RESTART_NETWORKMANAGER.

set -euo pipefail

readonly pid_file="${NMRS_NETWORKMANAGER_PID_FILE:?}"
readonly config="${NMRS_NETWORKMANAGER_CONFIG:?}"
readonly log="${NMRS_NETWORKMANAGER_LOG:?}"

pid="$(<"${pid_file}")"
kill "${pid}"

for _ in $(seq 1 30); do
    if ! kill -0 "${pid}" 2>/dev/null; then
        break
    fi
    sleep 1
done

if kill -0 "${pid}" 2>/dev/null; then
    echo "NetworkManager did not exit for the restart" >&2
    exit 1
fi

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
