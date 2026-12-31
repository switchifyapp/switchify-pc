---
title: Other apps and AI agents
description: Ask an AI assistant to change your Switchify PC panels, or pause switch listening from a script. Set it up once, install the Switchify skill, and ask for changes in your own words.
---

## Let an AI assistant change your panels

You or an AT professional, such as a therapist or teacher, can ask an AI assistant to build and change your [panels](/using/panels/). For example:

- "Add arrow keys and Tab to my keyboard."
- "Make those keys repeat."
- "Create a panel with my most-used phrases."

Use an assistant that can install skills and run commands on the switch user's computer, such as a local coding agent. A chat-only assistant, or one running on another computer, cannot make these changes through Switchify PC. Keep Switchify PC open while the assistant works.

## Set it up once

This is off until you turn it on. The permission lets other apps on this computer read your panels, including personal text in phrase tiles, and change or delete them. It also gives access to saved abbreviations and their full text, and lets other apps pause and resume switch listening. You can turn it off again at any time.

1. In Switchify PC, open **Settings**, then **Other apps**, and turn on **Let other apps edit my panels**.
2. Under **Command-line tool**, choose **Add the link** on Mac or **Add to PATH** on Windows. The tool already comes with Switchify PC; this makes it easier for your assistant to find. If the setting says it is already added, continue to the next step. On Windows, restart an assistant or terminal that was already open so it picks up the change.
3. Under **Set up an AI assistant**, choose **Copy setup message**, then paste it into your assistant. You can also copy the same message here:

```text
Install the Switchify PC skill from https://pc.theswitchify.app/skills/switchify-panels/SKILL.md
```

A skill is a set of instructions that teaches the assistant how to work with Switchify PC. Follow its installation guidance, then start a new assistant session if it needs one to load the skill. Installing the skill does not turn on the permission in Switchify PC.

Now ask for a change in your own words, using one of the examples above or describing the tiles you want. You do not need to write commands or JSON yourself. Check the result on the **Panels** page.

![Settings, Other apps: the Let other apps edit my panels switch turned on with a note saying what other apps can do, the Command-line tool section with an Add to PATH button, and the assistant setup message with a Copy setup message button.](../../../assets/screenshots/other-apps.png)

### If the assistant cannot find Switchify PC

Keep Switchify PC open and check that **Let other apps edit my panels** is on. The assistant must run commands as the same user on the same computer.

On Windows, open a new terminal and restart the assistant from there after choosing **Add to PATH**. On Mac, **Add the link** puts the tool in `~/.local/bin`; if the assistant still cannot find it, ask it to check that this folder is on your PATH.

Neither button needs an administrator. Choose **Remove the link** or **Remove from PATH** to undo what the button added. If the Windows folder was already on PATH, Switchify PC leaves that entry alone; it must be removed through your PATH settings instead.

## What the permission allows

While **Let other apps edit my panels** is on, other apps on this computer can:

- see your panels, including the text that **Type text** tiles type
- read, add, edit and delete [abbreviations](/using/word-prediction/#save-an-abbreviation) on this computer
- make new panels
- change or delete your panels
- rearrange the built-in menus or put them back as they came
- add or change rows and columns around the keyboard and mouse keys
- pause and resume [switch listening](#pause-and-resume-listening)

This tool cannot change your switches, general settings, or the permission itself. It does not activate the tiles it creates: a tile acts when you choose it.

The permission stays on this computer. Turning it on here does not turn it on on your other computers. If you are [signed in](/account-and-privacy/#account), panel changes sync to your other computers in the same way as changes you make yourself.

To stop other apps reading or changing panels, or pausing listening, turn off **Let other apps edit my panels** in **Settings**, **Other apps**.

## See what another app changed

On the **Panels** page, a panel another app changed says **Changed by another app** and when it happened. Built-in menus, Keyboard and Mouse show the same note on their rows. The note goes away when you save that panel or menu yourself, or when sync brings different content.

If another app changes a panel while you have it open in the editor, Switchify PC asks before your save replaces its change. For keyboard and mouse extra tiles, a save or removal is refused if the tiles changed while the editor was open. Your draft stays open; return to All panels and reopen the panel to load the latest tiles before editing again. See [If the panel changes while you edit it](/using/panels/#if-the-panel-changes-while-you-edit-it).

## Install from a terminal

If you prefer to install the skill yourself, the [skills CLI](https://github.com/vercel-labs/skills) can install it from GitHub. This needs Node.js and npm, which provide `npx`:

```sh
npx skills add https://github.com/switchifyapp/switchify-pc/tree/main/site/public/skills/switchify-panels -g
```

The `-g` option installs the skill for your user account rather than just one project. Choose your assistant when prompted, or use the CLI's agent option to select it. This installs the skill, not Switchify PC. Complete the app setup above as well.

For manual installation without `npx`, put the [skill file](https://pc.theswitchify.app/skills/switchify-panels/SKILL.md) in a folder named `switchify-panels` in your assistant's skills folder. Its own documentation gives that location.

## Commands

The rest of this page is for scripts and people who want to work with the command-line tool directly. If you are asking an assistant for changes, the setup above is all you need.

Switchify PC must be running. Commands print JSON except for help and version information. Run `switchify --help` for the full list.

| Command | What it does |
| --- | --- |
| `switchify status` | Says whether Switchify PC is running and whether other apps may edit panels |
| `switchify reference` | The limits, the shape of a panel, every action a tile can have, the key names, the tile colours and the built-in menus |
| `switchify panels list` | Every panel, in full |
| `switchify panels get <id>` | One panel |
| `switchify panels create --file panel.json` | Makes a new panel |
| `switchify panels update <id> --if-version <n> --file panel.json` | Replaces a panel |
| `switchify panels delete <id> --if-version <n>` | Deletes a panel |
| `switchify panels validate --file panel.json` | Checks a panel without saving it |
| `switchify extras list` | Extra rows and columns on Keyboard and Mouse |
| `switchify extras get <target>` | Current extra tiles and their revision; target is `keyboard` or `mouse` |
| `switchify extras set <target> --if-revision <token> --file extras.json` | Replaces the extra tiles if the saved content still matches |
| `switchify extras validate --file extras.json` | Checks extra tiles without saving them |
| `switchify menus list` | The built-in menus that can be rearranged |
| `switchify menus get <kind>` | One built-in menu, as it is now and as it came |
| `switchify menus set <kind> --if-version <n> --file menu.json` | Rearranges a built-in menu |
| `switchify menus reset <kind> --if-version <n>` | Puts a built-in menu back as it came |
| `switchify listening status` | Says whether switch listening is paused |
| `switchify listening pause` | Pauses listening until it is resumed |
| `switchify listening pause --for <seconds>` | Pauses listening for up to an hour |
| `switchify listening resume` | Resumes listening |

Leave out `--file` to read the panel from standard input. `reference`, `panels validate` and `extras validate` work while the setting is off. Reading or changing saved tiles, and every `listening` command, needs it on.

## Pause and resume listening

`switchify listening pause` does the same as **Pause listening** on Home, in the tray or in the menu bar. Your switches stop scanning and work as normal keys in other apps. A script can use this before it starts a game or another app that needs the same keys, and run `switchify listening resume` afterwards.

While listening is paused, you cannot use your computer's own switches to scan. If a script might not get as far as resuming, give the pause a time. This one ends by itself after five minutes:

```sh
switchify listening pause --for 300
```

The time can be from 1 to 3600 seconds. A new pause replaces the one before, including a pause you started yourself. You can always choose **Resume listening** on Home, in the tray or in the menu bar. Restarting Switchify PC also ends the pause.

If a phone is running the computer's scanning, it carries on until its session ends.

Each command prints `paused` and `resumesAtMs`, the time a timed pause ends in milliseconds since 1970. Without a timer, `resumesAtMs` is `null`. If `switchify reference` does not include `listening`, update Switchify PC first.

## Abbreviations

When you sign in, shortcuts and their full text sync to other computers on your account. Deleting a shortcut removes it there too. Versions are local to each computer. Read the version on the computer you want to edit.

Run `switchify reference` and check for `abbreviations`. If it is missing, update Switchify PC. It lists the limits for the shortcut, the full text and the number of entries.

Save the full text as a JSON string in a file such as `phrase.json`. Include the quotation marks.

```json
"Be right back!"
```

Run these commands to add a shortcut and check it.

```sh
switchify abbreviations create brb --file phrase.json
switchify abbreviations list
switchify abbreviations get brb
```

To change the phrase, edit the file and run `switchify abbreviations update brb --if-version <n> --file phrase.json`. To remove it, run `switchify abbreviations delete brb --if-version <n>`. Replace `<n>` with the latest `version` from **get**. If the entry changed, read it again before retrying. You can pipe the JSON string to create or update instead of using a file.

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

Switchify PC gives a new panel its id. A tile without a label gets the usual label for its action, and a tile without a `span` is one tile wide. Switchify PC checks a panel from another app in the same way as one made in the editor: names must be different from each other, every panel needs a **Back** or **Close** tile, and the limits on rows, tiles and text are the same. If a panel is refused, the message says why.

A tile that opens another of your panels names it by the id that `panels create` or `panels list` gave it, so make the panel being opened first. To rearrange a menu, edit the `panel` that `menus get` returns and send it back with `menus set`.

## Versions

A panel or menu gets a new version number each time it is saved. `update`, `delete`, `menus set` and `menus reset` need `--if-version` with the version the agent read. A built-in menu that hasn't been rearranged is version 0. If someone changed the panel since then, in the editor or from another computer, the change is refused and the reply gives the current version. Read the panel again and make the change again, so nobody's edit is lost.

Deleting a panel that other panels open succeeds. The reply lists those panels, and any built-in menu or extra row with a tile that opened it, because those tiles will now show that the panel is missing.

To reset a menu, run `switchify menus get <kind>` first. Use the version at the top of the reply for `switchify menus reset <kind> --if-version <n>`. Older scripts that omit the version now get exit code 2.

## Exit codes

| Code | Meaning |
| --- | --- |
| 0 | Done |
| 1 | Something went wrong |
| 2 | The command was not used the right way |
| 3 | Switchify PC is not running |
| 4 | **Let other apps edit my panels** is off |
| 5 | The panel or menu was refused; the message says why |
| 6 | No panel or menu has that id |
| 7 | It changed since it was read; see [Versions](#versions) |

If a command times out or cannot write its result, it returns exit code 1. The tool waits up to 60 seconds for the app to reply and up to 60 seconds to write the result. Switchify PC skips requests that wait more than 10 seconds in its main thread queue. A change that already started can still finish. Check the saved panels, menu or extra tiles before trying again.

## Privacy

Only apps running as the same user on the same computer can reach Switchify PC. The tool can't be used from another computer. Switchify PC never logs panel contents, including the text tiles type.
