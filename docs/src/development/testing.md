# Testing

`nmrs` has two kinds of tests:

- **Unit and doc tests** never contact NetworkManager. They run anywhere.
- **Integration tests** run against a real NetworkManager. They are marked `#[ignore]`, so a normal `cargo test` compiles them but doesn't run them.

## Unit and doc tests

```bash
cargo test --locked --lib --all-features --workspace
cargo test --locked --doc --all-features --workspace
```

To run one area:

```bash
cargo test --lib api::models::tests
cargo test --lib api::builders
cargo test --lib api::settings
cargo test --lib util::validation
```

Unit tests live in a `#[cfg(test)] mod tests` next to the code they cover. The larger suites have their own files:

- `src/api/models/tests.rs` covers the public data types.
- `src/api/settings/tests.rs` covers the typed profiles in `nmrs::settings`. It parses the profiles in `src/api/settings/fixtures.rs`, which are copied from NetworkManager 1.58 with names, UUIDs and addresses replaced.

## Integration tests

The integration tests are in `tests/integration_test.rs`. Docker Compose runs them in a container with its own D-Bus and NetworkManager, so your saved connections are not touched.

### Wired, VPN and profile tests

```bash
docker compose run --build --rm test-integration
```

This covers saved profiles, settings events, the secret agent, WireGuard, bonds, wired DHCP, and re-registering the agent after NetworkManager restarts.

`docker compose run --build --rm test` runs the same tests after the full unit and doc test suite.

### Wi-Fi tests

These need a Linux host, because they use virtual radios from the `mac80211_hwsim` kernel module and the host's network namespace. They don't work on Docker Desktop.

```bash
sudo modprobe mac80211_hwsim radios=3
docker compose run --build --rm test-wifi-integration
sudo modprobe -r mac80211_hwsim
```

The first radio is a WPA2 access point, the second is a WPA3 (SAE) only access point, and the third is the client that NetworkManager controls. The tests cover scanning, connecting, DHCP, monitoring, disconnecting, reconnecting with saved credentials, and forgetting a network.

The WPA3-only access point is there because it rejects `key-mgmt=wpa-psk`. It proves that `WifiSecurity::WpaPsk` is upgraded to SAE when the access point needs it.

### Debugging in the container

```bash
docker compose run --build --rm shell
```

This opens a shell with the private NetworkManager running. When a test run fails, the harness prints the logs of every service it started.

### Running against your own NetworkManager

> **Warning:** this creates and deletes connection profiles on your machine and registers a temporary secret agent. Prefer Docker unless you want that.

```bash
NMRS_REQUIRE_NETWORKMANAGER=1 \
  cargo test --test integration_test --all-features \
  networkmanager_ -- --ignored --test-threads=1
```

### Capability variables

Each integration test needs an environment variable that says what the machine provides. The Docker harness sets these for you:

| Variable | What it promises |
|---|---|
| `NMRS_REQUIRE_NETWORKMANAGER` | A running NetworkManager |
| `NMRS_REQUIRE_NETWORKMANAGER_RESTART` | A command that restarts it |
| `NMRS_REQUIRE_WIRED` | A wired interface with DHCP |
| `NMRS_REQUIRE_BOND` | Interfaces to build a bond from |
| `NMRS_REQUIRE_WIFI` | A WPA2 access point and a client radio |
| `NMRS_REQUIRE_WIFI_SAE` | A WPA3-only access point |

Once a variable is set, a missing daemon, device or access point fails the test. When you add an integration test, keep it that way: a test that returns success because something was missing hides real failures.

`scripts/README.md` describes the harness script itself.

## CI

`ci.yml` runs on pull requests and on pushes to `master`, unless only documentation changed:

| Job | What it checks |
|---|---|
| Format Check | `cargo fmt` |
| Clippy Lints | `cargo clippy` with warnings denied |
| Unit Tests | Unit and doc tests |
| Minimum Supported Rust Version | The library builds on the `rust-version` in `Cargo.toml` |
| Rustdoc | API docs build with warnings denied |
| Semantic Versioning Check | No breaking API change since the last release tag |
| NetworkManager Integration | Both Docker harnesses, on a self-hosted runner |

`docs.yml` builds this book separately.

## For maintainers

### Approving integration runs

On pull requests, the integration job waits for approval of the `self-hosted-pr-integration` environment before it reaches the self-hosted runner. Open the run, select **Review deployments**, and approve it. Read the diff first, because the job runs the PR's code on that machine.

Approval is configured under **Settings > Environments**, with a required reviewer and **Prevent self-review** disabled. Pushes to `master` use the `self-hosted-integration` environment, which starts without approval.

### Runner permissions

The runner's service account needs passwordless `sudo` for exactly these commands:

```bash
modprobe mac80211_hwsim radios=3
modprobe -r mac80211_hwsim
```

The sudoers rule matches the full argument list, so changing the number of radios means updating the rule on the runner too.
