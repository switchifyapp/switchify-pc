# Code standards

These rules apply to every change in this repository, by people and by agents. Reviewers check pull requests against them. `AGENTS.md` covers workflow, review readiness, validation, architecture and security; this file covers how the code itself is written.

"Must" rules always hold. "Should" rules hold unless the pull request explains why not.

Some existing code was written before these rules and does not follow them yet. The rules apply to all new and changed code. When a change touches code that breaks a rule, bring that code up to standard in the same pull request where it is in scope; otherwise leave it to the tracked clean-up issues.

## What is enforced automatically

| Rule | Check |
| --- | --- |
| TypeScript compiles in strict mode with no unused locals or parameters | `npm run lint` (`tsc --noEmit`) |
| No written `any` type, and no `@ts-ignore` or `@ts-nocheck` comment, in `src/` (including `.d.ts` files) and `vite.config.ts` | `npm run lint` (`scripts/check-code-standards.mjs`) |
| Every settings note summary in `src/` is at most 12 words, in every branch, and built only from text the check can measure | `npm run lint` (`scripts/check-code-standards.mjs`) |
| Rust is formatted | `cargo fmt --check` |
| Clippy warnings fail the build | `cargo clippy --all-targets -- -D warnings` |
| No `dbg!`, `todo!` or `unimplemented!` in Rust | `[lints.clippy]` in `src-tauri/Cargo.toml` |
| Every `unsafe` block and `unsafe impl` has a `// SAFETY:` comment | `clippy::undocumented_unsafe_blocks` in each Rust package's `[lints.clippy]` |
| Every `#[allow]` or `#[expect]` has a `reason` | `clippy::allow_attributes_without_reason` in each Rust package's `[lints.clippy]` |

Everything else here is checked in review, including `any` that arrives untyped from an API such as `JSON.parse`. A rule that review keeps catching should become a check. The docs site in `site/` is a separate project and is not covered by these checks.

## Reuse and deduplication

Duplicated code is a defect. Two copies drift apart, and the next fix lands in only one of them.

- You must search for existing code before writing new code. Look in `src/ui/` for components, `src/api.ts` for backend calls, `src/types.ts` for shared types, `src/test-utils.ts` for test helpers, and the Rust module that already owns the behaviour.
- You must not copy and adapt a block of logic, markup or test setup. When a second place needs the same behaviour, extract it into a shared function, component, hook or module and make both places use it, in the same pull request.
- Shared code lives where its callers can reach it:
  - UI components and patterns: `src/ui/` (see `src/ui/README.md`).
  - Calls to Tauri commands and events: `src/api.ts`. Components and hooks must not call `invoke` or `listen` directly.
  - Types shared between screens or with the backend: `src/types.ts`.
  - Rust behaviour shared by macOS and Windows: a platform-neutral module, with only the platform calls behind the adapters.
- You should express repeated cases as data (a table, map or array of entries) and one piece of code that reads it, instead of repeating a branch per case.
- Constants, limits, labels and defaults must be defined once and imported. Do not repeat a magic number or a user-facing string in two places.
- When you replace code, delete the old version in the same pull request. Do not leave dead code, commented-out code or unused exports behind.
- Do not build an abstraction for a single caller "in case". Extract when the second caller arrives.

## General

- Names say what something is or does, in full words. Use the domain terms the app already uses (switch, scan, panel, profile, pairing).
- Functions do one thing. If a function needs a comment to separate its stages, split it.
- Comments explain why, not what. Document non-obvious invariants, platform quirks and security reasons next to the code they protect.
- A `TODO` must link a GitHub issue.
- Handle errors where they can be handled; otherwise pass them up with context. Never silently swallow an error.
- Keep each pull request to its issue. Unrelated clean-ups go in their own issue.

## TypeScript and React

### Types

- You must not use `any`, whether you write it or it arrives untyped from an API. Use a specific type, a union, a generic, or `unknown` followed by narrowing.
- Data from outside the type system (Tauri responses, `JSON.parse`, `localStorage`, events) enters as `unknown` or a declared type in `src/types.ts`, and is checked before use where it can be wrong.
- You must not use `@ts-ignore` or `@ts-nocheck`. Fix the type error. If a third-party type is wrong, use `@ts-expect-error` with a comment saying why.
- You should avoid `as` casts and the non-null `!` operator. Narrow with checks or type guards instead. Casts are acceptable in tests when building fixtures.
- Model states with discriminated unions, not several optional fields or booleans that can contradict each other. Handle every case in a `switch` and assign the default to `never` so a new case fails to compile.
- Use `import type` for type-only imports.
- Prefer `readonly` arrays and properties for data a component receives and must not change.
- Types that mirror Rust structs must match the Rust serialisation exactly. Change both sides together, with compatibility tests as `AGENTS.md` requires.

### React

- Use function components and hooks. Put logic used by more than one component in a custom hook or a plain function, not in copies inside each component.
- Build screens from the components in `src/ui/`. Add a missing pattern there, with a test, rather than styling a one-off version in a feature.
- Derive values from state and props during render. Do not store a value in state that can be computed from other state.
- Every interactive element must be reachable and usable by switch scanning and keyboard: real buttons and form controls, an accessible name on every control, and visible focus.
- Effects that subscribe to events must return their cleanup.

### Tests

- Use Vitest and Testing Library. Query by role and accessible name, the way a switch or screen reader user finds the control.
- Reuse the shared helpers in `src/test-utils.ts`. Add a helper there when two test files need the same setup.
- Test behaviour a user can see, not component internals.

## Rust

### Errors and panics

- Code outside tests must not panic on input from the network, Bluetooth, the OS, files or the UI. Return `Result` or `Option` and handle the failure.
- You should not use `unwrap()` outside tests. Use `?`, a fallback, or `expect("reason")` only where the value is guaranteed by an invariant the message states.
- Add context when passing an error up (`anyhow::Context`), so the log says what failed. Use a typed error enum where the caller needs to branch on the cause.
- Error and log messages must not contain typed text, tokens, signatures or other secrets (see `AGENTS.md`).

### Design

- Prefer enums to boolean parameters and to strings that hold a fixed set of values.
- Use newtypes for values that are easy to mix up, such as identifiers and units.
- Borrow rather than clone. Clone only where ownership is needed.
- Keep `pub` as narrow as possible. Use `pub(crate)` or private items unless another crate needs them.
- Keep platform-specific code behind the existing adapters with `#[cfg(target_os = ...)]`, and keep the shared logic above them platform-neutral so it is written once.
- Do not hold a lock across an `.await` or across a call into platform input. Keep lock scopes short.
- Do not block inside async code. Move blocking work to a dedicated thread or `spawn_blocking`.

### Lints and attributes

- Fix a Clippy warning rather than allowing it. If a lint must be silenced, use `#[expect(lint, reason = "...")]` on the smallest item, so the attribute fails once the reason no longer applies. Use `allow` only for `cfg`-dependent cases where `expect` would fail on one platform, and still give a `reason`.

### Unsafe code

- Keep `unsafe` inside the platform adapters and wrap it in a safe function.
- Every `unsafe` block must have a `// SAFETY:` comment that states why each requirement of the call holds.
- Keep each `unsafe` block as small as possible.

### Dependencies

- A new crate needs a reason in the pull request. Prefer the standard library and crates already in `Cargo.lock`.
- Check what a new crate pulls into `Cargo.lock`.

### Tests

- Unit tests sit next to the code in a `#[cfg(test)] mod tests`. Integration tests go in `src-tauri/tests/`.
- Tests use the fake input adapters and never move the pointer or type on the developer's machine (see `AGENTS.md`).
- Keep each test to the minimum setup that shows the behaviour, and share setup through helper functions instead of repeating it.

## Review checklist

Reviewers, including the independent review agent, check each pull request for:

1. Duplicated logic, markup, constants or test setup that should be shared, and existing helpers the change should have used.
2. Any `any`, unchecked `as` cast, `@ts-ignore`, or unhandled union case.
3. Rust `unwrap()`, panics on external input, `unsafe` without `// SAFETY:`, or silenced lints without a reason.
4. Dead code, commented-out code, or a `TODO` without an issue link.
5. Every item in `AGENTS.md` under Review readiness and under Architecture and security.

## Sources

These standards draw on:

- [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/)
- [Microsoft Pragmatic Rust Guidelines](https://microsoft.github.io/rust-guidelines/)
- [rust-analyzer style guide](https://github.com/rust-lang/rust-analyzer/blob/master/docs/book/src/contributing/style.md)
- [Rust Style Guide](https://doc.rust-lang.org/style-guide/) and [Clippy lints](https://rust-lang.github.io/rust-clippy/stable/)
- [Google TypeScript Style Guide](https://google.github.io/styleguide/tsguide.html)
- [typescript-eslint: Avoiding `any`s](https://typescript-eslint.io/blog/avoiding-anys/)
- [React: You Might Not Need an Effect](https://react.dev/learn/you-might-not-need-an-effect)
