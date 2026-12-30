# Release Process

This page is for maintainers. Pushing a release tag publishes `nmrs` to crates.io, so contributors never need to change the version number.

## Versioning

`nmrs` follows [Semantic Versioning](https://semver.org/):

- **Major** (X.0.0): breaking API changes
- **Minor** (0.X.0): new features, backward-compatible
- **Patch** (0.0.X): bug fixes, backward-compatible

Public structs and enums are `#[non_exhaustive]`, so new fields and variants can ship in a minor release. Deprecated items stay until the next major release.

## Making a release

1. On a branch, run the version script and commit the result:

   ```bash
   python3 scripts/bump_version.py X.Y.Z stable
   git diff
   git commit -am "chore(nmrs): prepare X.Y.Z release"
   ```

   The script updates `Cargo.toml` and `Cargo.lock`, and moves the `[Unreleased]` changelog entries under the new version. It refuses a minor or patch release while `[Unreleased]` contains a `**Breaking:**` entry.

2. Open a pull request to `master` and merge it once CI passes.

3. Tag the merged commit and push the tag:

   ```bash
   git switch master
   git pull
   git tag nmrs-vX.Y.Z
   git push origin nmrs-vX.Y.Z
   ```

The tag starts `publish-lib.yml`, which checks that the tag matches the version in `Cargo.toml`, publishes to [crates.io](https://crates.io/crates/nmrs), and creates the GitHub release. A version published to crates.io can be yanked but never replaced, so check the version before you push the tag.
