# Contributor guidance

## Project

Switchify PC is a Rust/Tauri 2 application at the repository root. The React/TypeScript UI lives in `src/`, the Rust backend and platform adapters live in `src-tauri/`, and the vendored CoreBluetooth dependency lives in `vendor/`.

All code must follow [`CODE_STANDARDS.md`](CODE_STANDARDS.md), including its rules on reuse and deduplication and its ban on `any` in TypeScript. Read it before writing or reviewing code.

The frozen C# application is not maintained in this repository. Do not reintroduce its source, installer, packaging, or release workflow. Existing public C# tags and releases must remain available unchanged.

## Workflow

- Start every change with a GitHub issue and a scoped branch. Before creating the branch, fetch remotes and inspect open pull requests and active feature branches for a parent feature branch that already contains work this change depends on. For dependent work, branch from that parent's latest head and target the pull request at the parent branch; identify the parent pull request in the description. Otherwise, branch from current `main` and target `main`. Rebase and retarget stacked pull requests when their parent merges, preserving only the scoped child changes.
- Use one issue per change. Check the thread and search GitHub for the same work before filing. Reuse an existing issue even if its title differs.
- Before filing, verify the account and repository permissions with `gh api user --jq .login` and `gh repo view --json nameWithOwner,viewerPermission` using the same credentials as the create request. GitHub can accept an issue but silently ignore its milestone with read-only access. Use an authorized account with milestone assignment rights. If none is available, stop before filing.
- Select or create the milestone first and include it in every issue creation request, including bugs, chores, release preparation and follow-up work. Record the returned issue number and verify its milestone before continuing. If GitHub ignored the requested milestone, correct it on that same issue with authorized credentials and verify again. Never close and recreate an issue to fix its metadata.
- If creation times out or the result is unclear, check recent issues (open and closed) by author, time and content before retrying. Retry only after confirming that no issue was created. If still uncertain, stop and report what happened.
- Choose the milestone from the **next** open release after the current shipped version. Prefer `package.json` / `src-tauri/Cargo.toml` as the shipped version; confirm with the newest published tag including prereleases (`gh release list`), not GitHub's "Latest" release badge (that can point at an older stable while RC tags are current). Do not put new work on a milestone whose version is already shipped, even if that milestone is still open. If the user names a target RC, use that open milestone instead.
- When a version is released, close its milestone if it has no open issues. If open issues remain, move unfinished work to the next open milestone (or ask) before closing the shipped one.
- Close tracking or epic issues when every scoped child issue/PR they list is merged or closed. Do not leave completed tracking issues open with unchecked boxes.
- Keep commits and pull requests focused on that issue.
- Any change users can see (a feature, a setting, a menu item, a label, a behaviour) must update the docs site in `site/` in the same pull request. It is served at https://pc.theswitchify.app. Write for switch users and AT professionals in plain language, claim only what the app does, make no accuracy claims for word prediction, and check it builds (see `site/README.md`).
- Open a draft pull request with the issue-closing reference and validation evidence. Assign the same milestone as the issue.
- Before handoff, deploy an independent agent that did not implement the change to review the pull request's latest head against `CODE_STANDARDS.md` and this file, and address all actionable findings. If review fixes change the head, repeat the independent review on the new latest head.
- Make the pull request ready for review and normally ensure required CI passes. When the user authorizes a merge, use `gh pr merge --admin` with best judgment and without asking for separate admin permission. Weigh the change's scope, latest-head review, local validation, and CI results; pending CI need not block an admin merge when that evidence is sufficient. Fix known actionable failures before merging.
- Do not merge without explicit user instruction.

## Validation

Use Node.js 24 and Rust 1.100.1. Run checks from the repository root:

```bash
npm run prediction-model
npm run lint
npm test
npm run build
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
```

Use fake input adapters in automated tests; tests must never type or move the pointer on the developer's machine.

For macOS Bluetooth and Accessibility testing, use `npm run macos:run`. `npm run tauri dev` is only for UI and hot-reload work because its ad-hoc executable does not have a stable Accessibility identity.

## Architecture and security

- Keep platform-specific behavior behind the existing Rust adapters and preserve equivalent macOS and Windows behavior where supported.
- Preserve framed transport limits, canonical JSON authentication, timestamp and replay checks, constant-time signature comparison, pairing approval, and sanitized state/events.
- Never log or expose received typed text, pairing tokens, authentication signatures, or other secrets.
- Keep input cleanup deterministic across disconnects, authentication shutdown, Bluetooth unsubscribe, and runtime exit.
- Preserve the shipping identity: `Switchify PC`, `com.enaboapps.switchify.pc`, its application data and pairing storage, Accessibility identity, development signing identity, and updater configuration. Identity changes require a separate issue and review.
- Keep native overlays non-focusable, click-through, and synchronized with session cleanup.
- Do not change protocol interfaces or persisted schemas without compatibility tests for existing Android and desktop clients.
