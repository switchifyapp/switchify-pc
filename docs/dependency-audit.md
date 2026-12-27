# Dependency audit exceptions

CI and the release workflow run `node scripts/npm-audit.mjs` for the app
and `node scripts/cargo-audit.mjs` for all five Rust lockfiles.

The npm audit fails on every high or critical advisory, dev dependencies
included, except the ones listed, by advisory ID and package, in
`scripts/npm-audit-exceptions.json`. It
also fails when a listed exception no longer matches an advisory, so the
exception is removed as soon as a fixed release is in use. The Rust audits deny
every advisory except the ones listed here.

Review each exception whenever the dependency it names changes, and remove it
as soon as a fixed release can be used. Every exception in
`scripts/npm-audit-exceptions.json` must also be listed below.

## npm

There are no npm exceptions at the moment. GHSA-fc5q-39xc-vjpf (picomatch), excepted
under [#1503](https://github.com/switchifyapp/switchify-pc/issues/1503), was withdrawn by GitHub on 2026-11-18
and removed in [#1524](https://github.com/switchifyapp/switchify-pc/issues/1524).

## Rust

### zbus 5.19.0 in the desktop lockfile

[RUSTSEC-2026-0724](https://rustsec.org/advisories/RUSTSEC-2026-0724.html)
describes a D-Bus denial of service. The Tauri opener and single-instance
plugins and the keyring store pull in zbus for other Unix platforms.
Cargo includes those dependencies in `src-tauri/Cargo.lock` even when
building for Windows or macOS.

Before ignoring this one advisory for that lockfile, the script checks
locked Cargo metadata across all targets, including dev dependencies,
and the desktop dependency trees with all features enabled. It stops if the
zbus version changes, disappears or appears in the normal or build
dependencies for Windows or macOS on x64 or arm64. The other four
lockfiles get no exception.

Review the target list before adding another platform. Remove the exception
and its checks once the dependency paths use a patched release (6.9.0 or
later) or drop zbus. Track removal in
[#2002](https://github.com/switchifyapp/switchify-pc/issues/2002).
