# Switchify Panel files, version 1

[Greetings.switchifypanel](Greetings.switchifypanel) is the compatibility example. It opens Names from Greetings. The test suite imports it and checks that exporting it again preserves the JSON values.

The `.switchifypanel` document is UTF-8 JSON, at most 24 MiB. Its media type is `application/vnd.switchify.panel+json`. Its macOS identifier is `com.enaboapps.switchify.pc.panel`.

- `format` is `switchify.panel`. `schemaVersion` is the integer `1`.
- `roots` is a nonempty ordered list of unique IDs selected by the sender.
- `panels` contains each root and every custom panel reachable by following `openCustomPanel` actions, once each. Shared targets and cycles are valid. Unreachable panels and missing targets are not.
- A panel has a file-local `id`, `name`, `description` and `rows`. Rows contain the existing Switchify PC tile objects with `label`, `action`, `span` and optional `color` and `showIcon` fields. Set `showIcon` to `true` to show the action icon. Switchify omits it for text-only tiles. Older versions cannot open files with this field. The normal panel and action limits apply. The file has no store revisions or settings.

A tile with action type `sequence` stores two to eight actions in its `steps` array, in execution order. Each step is a single action. A middle click in a sequence requires `count` of 1. Older versions of Switchify PC cannot open files with sequences or files larger than 8 MiB.

Export numbers the panels in breadth-first order, starting at `p1`. Import assigns new local IDs and rewrites all custom links before review. It never uses an ID from the file to look up a local panel. Built-in links retain their usual meaning. The review holds the content to commit, so editing the file after opening it cannot change the approved actions.

Import copies keeps the new IDs. With Update existing panels, the review matches trimmed, lowercased names against the saved set. Confirmation keeps the saved name, position and ID of each match, then redirects links within the import to those IDs. A changed saved set requires a new review.
