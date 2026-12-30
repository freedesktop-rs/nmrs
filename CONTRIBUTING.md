# Contributing

Thank you for wanting to contribute to `nmrs`! I'm fairly accepting of all PRs, and you don't need to know NetworkManager or D-Bus well to get started.

If you get stuck, ask directly for assistance on the issue you're working on or in the [Discord](https://discord.gg/Sk3VfrHrN4).

## Finding something to work on

- Issues labelled [`good first issue`](https://github.com/freedesktop-rs/nmrs/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22) are small and don't need much background.
- For a small fix with no existing issue, opening a PR is fine.
  - This is generally judged on the fly. If a smaller patch has a larger surface impact, it probably deserves its own issue.
- For a larger change or anything that adds to the public API, please open an issue first so we can agree on the approach before you write any code.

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

## Testing changes

The integration tests run against a real NetworkManager inside Docker so that you don't have to run them yourself. 
If your change affects how `nmrs` talks to NetworkManager and you want to test it thoroughly, the [testing page](https://freedesktop-rs.github.io/nmrs/development/testing.html) explains how.

## Code

- Public functions that can fail return `nmrs::Result`. Use an existing `ConnectionError` variant if one fits.
- When a D-Bus call fails, wrap the error in `ConnectionError::DbusOperation` with a message saying what was being attempted.
- `unwrap()`, `expect()` or `panic!` should not exist in ANY of this library's code. 
    - They are however, fine to use in tests.
- Public structs and enums are `#[non_exhaustive]`, and every public item should have a doc comment.
- Avoid breaking the public API. If you think a break is needed, bring it up in the issue first so we can plan the respective change for the next major.

## Tests

- A bug fix needs a test that fails without the fix.
- All new behavior requires at least a small set of unit tests. 
- Integration tests are marked `#[ignore]` and must fail when something they need is missing. Don't make them skip or return early.

## Docs and changelog

If users will notice your change:

- Update the doc comments, and the user guide in `docs/` if it covers that feature.
- Add an entry under `[Unreleased]` in `CHANGELOG.md` that links to your pull request, not the issue. You'll only know the number once the PR is open, so it's fine to push the entry afterwards.
- Start the entry with `**Breaking:**` if it breaks the public API.

## Commits

All commits must follow the format below:

```log
fix(#24): keep the saved password when reconnecting
```

You can omit the issue reference if there's no existing one or if the commit does not relate to the issue. 
Please make each commit one logical change with a message that says what it does. PRs aren't squashed, so your commits end up in the history as you wrote them.

If your branch falls behind `master`, please rebase instead of merging `master` into it.

## Opening a pull request

Please keep your summary of changes brief and omit any superfluous information that is irrelevant to the patch.

Here is an example of a PR body that provides zero value and could have been condensed to a few sentences:

https://github.com/zerobrewhq/zerobrew/pull/531#issue-7288557061

After you open your PR:

- The `NetworkManager Integration` requires my approval. If it shows as pending, there's nothing you need to do.
- I'll review it and may ask for changes. Push them to the same branch.
- An automated reviewer may comment as well.
  - This reviewer (authored as mel-the-caddie) is a sub-process running on one of my self hosted linux runners that uses Claude Code to review a diff against this repo's documentation and conventions.

## Using AI

If you used AI, you _must_ disclose how you used it in the PR. Along with this, you must disclose any applicable info for how you used an LLM. 

For instance:

Code was written using Claude Opus 5.6, on Medium reasoning effort, and a sub-agent using Fable 5.1 on High reasoning effort was used to review the patch. 

---

I will outright close PRs that are low-effort or purely LLM generated, and ones that don't disclose it, without any explanation or re-consideration. 

You should also understand your change well enough to answer questions about it. If I suspect that you are laundering responses to issues, inline PR reviews or other discussion formats through an LLM, I will ban you from contributing to this repository.

Do not allow your agent to trail co-authorship. If I notice any commits that are co-authored by Claude or Codex, I will close the PR and you will need to open a new one without the attributions.

You may use this repo's given https://github.com/freedesktop-rs/nmrs/blob/master/AGENTS.md to guide your agent when writing code.

## License

`nmrs` is dual-licensed under the [MIT](https://github.com/freedesktop-rs/nmrs?tab=MIT-1-ov-file) and [Apache 2.0](https://github.com/freedesktop-rs/nmrs?tab=Apache-2.0-1-ov-file) licenses. By contributing, you agree that your contributions are licensed under both.
