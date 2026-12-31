---
name: switchify-panels
description: Build, change, rearrange and delete a switch user's Switchify PC panels, prediction abbreviations, built-in menus and extra keyboard or mouse tiles, and pause or resume switch listening, with the switchify command-line tool. Use when someone asks for a Switchify panel, scanning panel, switch access panel, or a change to Switchify PC's Home or other built-in menus, or asks to pause or resume Switchify PC's switch listening, on this computer.
---

# Switchify PC panels

Switchify PC is switch access for Windows and Mac. A switch user scans through panels of tiles and chooses one with a switch. Each tile does one thing: types a phrase, presses keys, opens an app or another panel, and so on. The `switchify` command-line tool that comes with Switchify PC lets you read and change those panels on the same computer.

The person asking is often an AT professional, such as a therapist or teacher, building panels for someone else. The panels belong to the switch user. Build what they ask for, and say what you changed.

Full guide for people: https://pc.theswitchify.app/using/other-apps/

## Before you start

1. Run `switchify status`.
   - Command not found: ask the person to open Switchify PC, go to **Settings**, then **Other apps**, and choose **Add to PATH** (Windows) or **Add the link** (Mac). On Windows, a program that was already running keeps its old PATH, so restart the agent from a new terminal. On a Mac the link is in `~/.local/bin`, which must be on PATH.
   - Exit code 3: Switchify PC is not running. Ask the person to start it.
   - `"allowed": false` or exit code 4: ask the person to turn on **Let other apps edit my panels** in **Settings**, **Other apps**. You can't turn it on yourself, and you shouldn't try to find a way round it.
2. For abbreviations, skip the panel checks below. Read only the requested shortcuts. To pause or resume listening, skip step 4 too: it needs no panels.
3. Run `switchify reference` once and keep its answer. It gives the limits, the JSON schema of a panel, every tile action with its parameters, the key names, the tile colours and the built-in menus. Use only what it lists. Do not guess action types, key names or colours.
4. Run `switchify panels list` to see what the person already has, so you don't duplicate a panel or clash with a name.

`switchify --help` gives the full usage. `reference`, `extras validate` and `panels validate` work even while the setting is off, but `validate` can't then check for a name that clashes with an existing panel.

## Commands

Commands print JSON on stdout except for help and version information. A failure prints `{"error":{"code":"...","message":"..."}}` on stderr.

| Command | What it does |
| --- | --- |
| `switchify status` | Whether Switchify PC is running and edits are allowed |
| `switchify reference` | Limits, panel schema, actions, keys, colours, menus |
| `switchify panels list` | Every panel, in full |
| `switchify panels get <id>` | One panel |
| `switchify panels create [--file <panel.json>]` | Make a panel; the reply has its new `id` |
| `switchify panels update <id> --if-version <n> [--file <panel.json>]` | Replace a panel |
| `switchify panels delete <id> --if-version <n>` | Delete a panel |
| `switchify panels validate [--file <panel.json>]` | Check a panel without saving it |
| `switchify abbreviations list` | All saved shortcuts, full text and versions |
| `switchify abbreviations get <shortcut>` | One saved abbreviation |
| `switchify abbreviations create <shortcut> [--file <text.json>]` | Save a new shortcut |
| `switchify abbreviations update <shortcut> --if-version <n> [--file <text.json>]` | Change the full text |
| `switchify abbreviations delete <shortcut> --if-version <n>` | Remove the shortcut |
| `switchify extras list` | Extra rows and columns on Keyboard and Mouse |
| `switchify extras get <target>` | Current extra tiles and their revision; target is `keyboard` or `mouse` |
| `switchify extras set <target> --if-revision <token> --file extras.json` | Replaces the extra tiles if the saved content still matches |
| `switchify extras validate --file extras.json` | Checks extra tiles without saving them |
| `switchify menus list` | The built-in menus that can be rearranged |
| `switchify menus get <kind>` | A menu as it is now and as it shipped |
| `switchify menus set <kind> --if-version <n> [--file <panel.json>]` | Rearrange a built-in menu |
| `switchify menus reset <kind> --if-version <n>` | Put a built-in menu back as it shipped |
| `switchify listening status` | Whether switch listening is paused, and when a timed pause ends |
| `switchify listening pause [--for <seconds>]` | Pause listening, until resumed or for 1 to 3600 seconds |
| `switchify listening resume` | Resume listening |

Without `--file`, or with `--file -`, the panel JSON is read from stdin. Writing the JSON to a temporary file and passing `--file` avoids shell quoting problems, especially in PowerShell.

## Abbreviations

Check `switchify reference` for `abbreviations` and its limits. If it is missing, update Switchify PC first. Use 1 to 32 ASCII letters or digits for a shortcut. Case does not matter. Create and update take a JSON string such as `"Be right back!"` on stdin or in a file. Keep it to one line of at most 63 characters. Use the version from get for update or delete. The keyboard offers the saved text as the first prediction when the person types the whole shortcut. They choose it to replace the shortcut and add a space. When signed in, shortcuts and full text sync to other computers on the account.

## Pausing listening

While listening is paused, the person cannot scan with the switches on this computer, so they may have no way to use it. Pause only when they ask, never for your own convenience. Use `--for` unless they want it paused until they resume, and tell them how to end it: **Resume listening** on Home, in the tray or in the menu bar. A new pause replaces the one before, so run `switchify listening status` first and leave a pause they started alone unless they ask. If `switchify reference` has no `listening`, update Switchify PC first.

## Exit codes

| Code | Meaning | What to do |
| --- | --- | --- |
| 0 | Done | |
| 1 | Failed | Read the message |
| 2 | Bad usage | Check the command against `switchify --help` |
| 3 | Switchify PC is not running | Ask the person to start it |
| 4 | Edits are not allowed | Ask the person to turn on the setting |
| 5 | The panel or menu was refused | Fix what the message says, then try again |
| 6 | No panel or menu has that id or kind | List again |
| 7 | It changed since you read it | Read it again, redo your change on the new copy, send it with the new version |

## Keyboard and mouse extra tiles

Use `switchify extras get keyboard` to read the keyboard's extra tiles, or `switchify extras get mouse` for the mouse panel. The reply contains `target`, `name`, `revision` and `extras`. These commands require a Switchify PC version whose `reference` includes `extras`; on an older version, update Switchify PC first.

Edit the returned `extras` object, keeping existing rows and columns. Both `rows` and `columns` must be included. Rows appear above the last row of built-in keys, and columns beside the keys. The built-in keys stay as they are, so these extra tiles do not need a Back or Close tile.

For a keyboard with no extra tiles, this adds a row of arrows:

```json
{
  "rows": [[
    { "label": "←", "action": { "type": "key", "keys": ["ArrowLeft"] } },
    { "label": "↓", "action": { "type": "key", "keys": ["ArrowDown"] } },
    { "label": "↑", "action": { "type": "key", "keys": ["ArrowUp"] } },
    { "label": "→", "action": { "type": "key", "keys": ["ArrowRight"] } }
  ]],
  "columns": []
}
```

If tiles already exist, append this row to the rows you read and keep their columns. Save only the `extras` object to `extras.json`, then run `switchify extras validate --file extras.json`. Save with `switchify extras set keyboard --if-revision <token> --file extras.json`, replacing `<token>` with the `revision` from the read.

The revision identifies the saved content, rather than counting saves. If the tiles now differ, the write fails with exit code 7. Read them again, apply your change to the new copy, and use its revision. Identical content has the same revision, including after a restart or restoring that content. Each target has its own revision.

`switchify reference` lists the limits: up to four rows with eight tiles each, and two columns with six tiles each. To remove all extra tiles, send `{"rows":[],"columns":[]}` with the current revision. Removing extra tiles leaves the built-in keys in place.

## A panel

```json
{
  "name": "Morning",
  "description": "Email and news",
  "rows": [
    [
      { "label": "Copy", "action": { "type": "command", "command": "copy" } },
      { "action": { "type": "text", "text": "Thank you" }, "span": 2 }
    ],
    [
      { "action": { "type": "back" } },
      { "action": { "type": "close" } }
    ]
  ]
}
```

- Leave out `id` for a new panel. Switchify PC gives it one.
- A tile without a `label` gets its action's usual label. A tile without a `span` is one tile wide. A tile without a `color` uses the panel's usual colour.
- Every panel needs a **Back** or **Close** tile, or the switch user can get stuck. A rearranged menu must keep one too, and Home must keep **Close** and **Scanning**.
- Panel names must be different from each other, ignoring case.
- Key presses list keys in order, modifiers first: `{"type": "key", "keys": ["Ctrl", "Enter"]}`.
- To open another of the user's panels, use the id that `panels create` or `panels list` returned: `{"type": "openCustomPanel", "id": "..."}`. Give these tiles a label, or they just say "Panel". The id that `panels validate` shows is only a placeholder. Create the panel being opened first, then the panel that opens it.

## How to work

1. Write the panel JSON.
2. Run `switchify panels validate --file panel.json`. Fix anything it refuses.
3. Run `switchify panels create --file panel.json` and note the returned `id` and `version`.
4. To change a panel, `panels get` it, edit the copy you got, and send it back with `panels update <id> --if-version <version you read>`. Send the whole panel, not just the changed tiles.
5. To rearrange a built-in menu, `menus get <kind>`, edit its `panel.rows`, and send that `panel` to `menus set <kind> --if-version <outer version>`. A menu that was never rearranged is version 0. The version inside `panel` is ignored.
6. To put a menu back as it shipped, `menus get <kind>` and pass its outer version to `menus reset <kind> --if-version <version>`. The version is required.

If a command times out or cannot write its result, read the saved state before trying again. The change may already have taken effect.

If you get exit code 7, someone changed the panel in the editor or on another computer since you read it. Don't retry with the version from the error message alone. Read it again and make your change on top of theirs, so their edit isn't lost.

Deleting a panel that other panels open still succeeds. The reply lists the panels, menus and extra rows with tiles that opened it; those tiles now show that the panel is missing. Tell the person, and offer to fix those tiles.

## Making panels that work for a switch user

- Scanning usually starts at the top of a panel, so tiles near the top and the start of a row are reached sooner. Put the tiles used most there. If the person scans in reverse, it starts at the end, so ask how they scan.
- Fewer tiles means less waiting. Split a big panel into a few smaller panels that open each other, rather than filling every row.
- Keep labels short and clear. Use the person's own words for phrases they type.
- Set `showIcon` to `true` on new tiles to show the action icon above the label. Omit it for text-only tiles. Preserve the icon setting on existing tiles when editing.
- Use colours to group tiles that belong together, and stay consistent across panels.
- Shut down and restart tiles act as soon as they are chosen. Keep them away from common tiles, or behind a link to another panel.
- Ask before removing extra tiles, deleting a panel or resetting a menu, and before replacing a panel you didn't make in this conversation.

## Privacy

Only apps running as the same user on the same computer can reach Switchify PC. Panels can hold personal text, such as phrases a **Type text** tile types. Don't copy panel contents anywhere else unless the person asks.

Switchify PC marks a panel another app changed with **Changed by another app** on its Panels page, so the switch user can see what you did.
