# Switchify Panel files, version 1

[Greetings.switchifypanel](Greetings.switchifypanel) is the compatibility example. It opens Names from Greetings. The test suite imports it and checks that exporting it again preserves the JSON values.

The `.switchifypanel` document is UTF-8 JSON, at most 8 MiB. Its media type is `application/vnd.switchify.panel+json`. Its macOS identifier is `com.enaboapps.switchify.pc.panel`.

- `format` is `switchify.panel`. `schemaVersion` is the integer `1`.
- `roots` is a nonempty ordered list of unique IDs selected by the sender.
- `panels` contains each root and every custom panel reachable by following `openCustomPanel` actions, once each. Shared targets and cycles are valid. Unreachable panels and missing targets are not.
- A panel has a file-local `id`, `name`, `description` and `rows`. Rows contain the existing Switchify PC tile objects with `label`, `action`, `span` and optional `color`. The normal panel and action limits apply. The file has no store revisions or settings.

Export numbers the panels in breadth-first order, starting at `p1`. Import assigns new local IDs and rewrites all custom links before preview. It never uses an ID from the file to look up a local panel. Built-in links retain their usual meaning. The preview holds the content to commit, so editing the file after opening it cannot change the approved actions.
