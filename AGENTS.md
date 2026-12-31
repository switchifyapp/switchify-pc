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
- Before opening a pull request, check the change against every item under [Review readiness](#review-readiness).
- Open a draft pull request with the issue-closing reference and validation evidence. Assign the same milestone as the issue.
- Before handoff, deploy an independent agent that did not implement the change to review the pull request's latest head against `CODE_STANDARDS.md` and this file, including Review readiness, and address all actionable findings. If review fixes change the head, repeat the independent review on the new latest head.
- Make the pull request ready for review and normally ensure required CI passes. When the user authorizes a merge, use `gh pr merge --admin` with best judgment and without asking for separate admin permission. Weigh the change's scope, latest-head review, local validation, and CI results; pending CI need not block an admin merge when that evidence is sufficient. Fix known actionable failures before merging.
- Aim for 5/5 from Greptile on the latest head. Greptile (`greptile-apps[bot]`) reviews a pull request and reviews it again after each push. It may skip a draft, so make the pull request ready first. Its summary comment gives a confidence score and names the last commit it reviewed; its findings are inline comments. Greptile does not gate a merge: when the user authorizes one, weigh a pending or lower score as you would pending CI.
  - Wait for the review of the latest head, but only for as long as a CI run normally takes, counted from the push or from making the pull request ready, whichever was later. A score for an older commit does not count.
  - Fix every valid finding, including those it calls non-blocking.
  - Reply on the thread of any finding you reject or leave for another issue, and give the reason.
  - Push the fixes and wait for the new review. A push made for Greptile changes the head, so repeat the independent review too.
  - Stop when the latest head scores 5/5 and every finding is fixed or answered. If the latest head still scores below 5/5 and no finding, inline or in the summary, is left unfixed or unanswered, stop and say so in the handoff. Do not make a change you believe is wrong to raise the score.
  - If Greptile has not reviewed the latest head in that time, or posts that it skipped the review or has no credits, do not wait for it. Say so in the handoff.
- Do not merge without explicit user instruction.

## Review readiness

Greptile has scored most pull requests here 5/5. The ones that scored lower shared a few causes. Check each of these before opening the pull request.

- **Failure paths.** For each call that can fail (input injection, storage, Bluetooth, network), work out what state is left when it does.
  - Keep tracked state, such as a held button or modifier, until the operation it tracks has succeeded, so cleanup can try again.
  - Save a setting before applying it to the running app.
  - Save values that belong together in one write, or undo the first when the second fails.
- **Errors are not empty results.** Do not turn a failed query into zero, an empty list or `false` and then act on it. A subscriber count that could not be read is not a disconnect. A pairing store that could not be read is not a new install.
- **Stale state.** A value read before an `await`, a lock release, a queued main-thread call or a spawned task may be out of date when the code acts on it.
  - Check the condition again where the action happens: consent, sign-in, a setting, the current session or generation.
  - Read a generation or cancellation marker in the same lock scope that admits the work.
  - Do not let the response to an older request replace newer state, in Rust or in React.
- **Saved and synced data.**
  - A new, removed or renamed field, action or enum value in synced settings needs a higher `portable_settings::SCHEMA_VERSION`, so an older desktop asks the user to update instead of reporting invalid settings.
  - When a default menu or panel changes, upgrade the layouts users have already saved so that no feature becomes unreachable. Test this with an older saved layout, including a full one.
- **Boundary values.** Try the edges of each range: an exact-length step, a full panel or list, a negative screen coordinate, a width one pixel either side of a breakpoint, and a saved value outside the choices on offer.
- **Shared state.** Key pending requests and connections by the device or client that owns them, so one cannot evict or disconnect another's. Check ownership before cleaning up.
- **Tests that can fail.** Cover each new branch. Give a test values that differ from the defaults and from each other, and fakes it can tell apart, so it fails when the behaviour is removed.
- **Interface state.**
  - Text on screen must be true in every state, including errors and recovery.
  - Focus must move to a control that is on screen.
  - A listener registered asynchronously must still be removed when the component unmounts first.
  - Check the layout at each breakpoint width, and text contrast in light and dark.
- **Workflows and scripts.** Pass workflow inputs to the shell through `env`, never by writing them into the script. Pin third-party actions to a commit SHA, with the version in a trailing comment; `scripts/workflow-actions.node-test.mjs` checks this. Check a release artifact's content, not only its file name.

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
- Keep native overlays non-focusable, click-through, and synchronized with session cleanup. The only parts that take clicks are a panel's Settings button and, with **Choose tiles by touch** on, the tiles of a menu or the keyboard and the icon of a panel that has shrunk. Switchify's own injected clicks must never land on them.
- Do not change protocol interfaces or persisted schemas without compatibility tests for existing Android and desktop clients.
