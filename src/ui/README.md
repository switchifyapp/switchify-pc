# Shared UI patterns

Use these components when adding or changing a screen. Keep feature state and backend calls in the feature.

- `controls.tsx` provides `Button`, `IconButton`, `Input`, `Select`, `Textarea`, and `MoreOptions`. Every icon-only button needs a `label`; its artwork is decorative.
- `patterns.tsx` provides `PageHeader`, `SectionHeader`, `ActionRow`, `FormField`, `FeedbackMessage`, and `WebLink`. Use `ActionRow` when the whole row performs one action. Keep rows with several separate actions as ordinary articles. Use `WebLink` for every link to a web page or mail address: the webview opens no links itself, so a plain `<a>` does nothing. Its address must be in `src/externalUrls.ts`, which a test keeps in step with the opener capability.
- `FormField` passes an ID, description IDs, and validation state to its control. Spread those props onto the input, select, or textarea so the label, help, and error stay connected.
- Use inline feedback for a field error, a notice for an operation error, and a banner for an app-wide error. Errors announce as alerts; ordinary status uses `tone="status"`.
- `Dialog` owns its portal, background blocking, focus containment, Tab cycling, and focus restoration. Supply an accessible name and an `onEscape` action when the dialog can be dismissed. Pairing needs an explicit Accept or Reject choice, so it has no Escape dismissal. Pass `returnFocus` when the opener may lose focus before the dialog mounts, and `fallbackFocus` for where focus goes when the opener has gone, such as a deleted item’s row.
- Use `ConfirmDialog` for destructive actions and unsaved changes. It focuses the keep/cancel action first. A busy confirmation cannot be dismissed or submitted again. Give it an `alternative` when there is a third choice, such as loading a newer copy instead of saving over it; it sits between the two.
- Setup uses `suspended` while pairing takes over, which also suspends nested dialogs. It uses `active={false}` while native switch learning owns the modal. `captureKeyboard` is reserved for native learning: it swallows keyboard edges, including Tab and Escape, while the native capture service handles cancellation.

Shared keyboard behavior is tested in `Dialog.test.tsx`. Keep feature tests for navigation, native learning, setup, pairing, and practice when moving a screen onto these components.
