# Contributing

Thank you for wanting to contribute to `nmrs`! I'm fairly accepting of all PRs, and you don't need to know NetworkManager or D-Bus well to get started.

If you get stuck, ask on the issue you're working on or in the [Discord](https://discord.gg/Sk3VfrHrN4).

## Finding something to work on

- Issues labelled [`good first issue`](https://github.com/freedesktop-rs/nmrs/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22) are small and don't need much background. Leave a comment if you want one, so two people don't end up doing the same work.
- For a small fix with no existing issue, just open a PR.
- For a larger change or anything that adds to the public API, please open an issue first so we can agree on the approach before you write it.

Please report security problems privately, as described in [SECURITY.md](https://github.com/freedesktop-rs/nmrs/blob/master/SECURITY.md).

## Setup

You need stable Rust, installed through [`rustup`](https://rustup.rs). NetworkManager is only needed for the integration tests.

Fork the repository, then:

```bash
git clone https://github.com/<your-username>/nmrs
cd nmrs
cargo test --lib
```

If you'd rather work in a container, `docker compose run --build --rm shell` opens a shell with its own private NetworkManager running.

The [architecture page](https://freedesktop-rs.github.io/nmrs/development/architecture.html) explains how the code is laid out.

## Before you push

Run these. CI runs the same ones:

```bash
cargo fmt --all -- --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked --lib --all-features --workspace
cargo test --locked --doc --all-features --workspace
```

None of them contact NetworkManager, so they won't touch your network connections.

If you changed a dependency, commit `Cargo.lock` too.

The integration tests run against a real NetworkManager inside Docker. You don't have to run them yourself. If your change affects how `nmrs` talks to NetworkManager and you want to, the [testing page](https://freedesktop-rs.github.io/nmrs/development/testing.html) explains how.

## Code

- Public functions that can fail return `nmrs::Result`. Use an existing `ConnectionError` variant if one fits.
- When a D-Bus call fails, wrap the error in `ConnectionError::DbusOperation` with a message saying what was being attempted.
- No `unwrap()`, `expect()` or `panic!` in library code. They're fine in tests.
- Public structs and enums are `#[non_exhaustive]`, and every public item has a doc comment.
- Avoid breaking the public API. If you think a break is needed, bring it up in the issue first, because it has to wait for a major release.

## Tests

- A bug fix needs a test that fails without the fix.
- New behavior needs a test too. Unit tests go in a `#[cfg(test)] mod tests` next to the code.
- Integration tests are marked `#[ignore]` and must fail when something they need is missing. Don't make them skip or return early.

## Docs and changelog

If users will notice your change:

- Update the doc comments, and the user guide in `docs/` if it covers that feature.
- Add an entry under `[Unreleased]` in `CHANGELOG.md` that links to your pull request, not the issue. You'll only know the number once the PR is open, so it's fine to push the entry afterwards.
- Start the entry with `**Breaking:**` if it breaks the public API.

## Commits

I prefer this format, but I won't hold up a PR over it:

```log
fix(#24): keep the saved password when reconnecting
```

Leave out the `(#24)` if there's no issue. Please make each commit one logical change with a message that says what it does. PRs aren't squashed, so your commits end up in the history as you wrote them.

If your branch falls behind `master`, please rebase instead of merging `master` into it.

## Opening a pull request

Say what changed and why in a few sentences, and add `Closes #24` at the end if it finishes an issue. Drafts are welcome if you want early feedback.

After you open it:

- The `NetworkManager Integration` job waits until I approve it. If it shows as pending, there's nothing you need to do.
- I'll review it and may ask for changes. Push them to the same branch.
- An automated reviewer may comment as well, but only when I ask it to.

## Using AI

If you used AI, say how you used it in the PR. I will close PRs that are low-effort or purely LLM generated, and ones that don't disclose it. You should understand your change well enough to answer questions about it.

## License

`nmrs` is dual-licensed under the [MIT](https://github.com/freedesktop-rs/nmrs?tab=MIT-1-ov-file) and [Apache 2.0](https://github.com/freedesktop-rs/nmrs?tab=Apache-2.0-1-ov-file) licenses. By contributing, you agree that your contributions are licensed under both.
