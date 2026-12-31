# Scanner architecture

The scanner has four boundaries: content, traversal, presentation and execution.
All desktop scanning shares the Rust `Session<Technique>` lifecycle and
`scanning_runtime::Adapter` platform boundary. Local and Remote switches feed
that same session. No item scanner captures keys, runs native input, persists
settings or owns a timer thread.

## Adding an item scanner

Use `scan_items::ItemScanner<Action>` with a small typed action enum. Supply
`scan_tree::Node::Group` nodes with stable group IDs and `Leaf` action identities.
Group IDs must be unique among siblings; leaf identities must be unique within
their group. They must identify the operation, not its current label or bounds.
The `configured_rows` convenience constructor is for fixed row layouts: its positional row
IDs are not suitable when groups can reorder. Supply explicit groups in that case.
Empty groups are removed. Explicitly identified groups retain their identity even
with one child. Anonymous branches and fixed single-item rows collapse as before.

Call `handle` with normalized switch actions and `advance` with elapsed time only
when the containing session permits movement. The core owns the interval,
direction, completed passes, suspension and nested Back navigation. Read its
navigator to build a presentation. Do not add a second interval in the provider.
`Policy` preserves the existing menu/keyboard differences during migration:
menus resume their selection; keyboards resume at the root. Keyboard manual
steps reset completed passes; existing menu manual steps do not.

Use `replace` when action availability or layout structure changes. Identified
groups and leaves retain their selection through reordering; a removed target
returns to the nearest surviving ancestor's first item with a full interval.
Any changed content invalidates pending activation. Identical content preserves
both timing and pending activation. Update labels and bounds separately when the
available actions have not changed. Do not put captured text into action IDs.

Before asynchronous execution, call `begin_activation` and retain the returned
revision. While pending, the core does not advance or select. Complete with that
same revision; stale or repeated completions return false. Restart and content
replacement cancel pending activation. The runtime's existing input generation
checks remain authoritative across whole-session replacement, disconnect and
capture cancellation; an item revision is local to one scanner instance.

The tests in `scan_items` provide a platform-free example using editing actions,
including reordered content, cancellation, exactly-once completion and timing.

## Existing providers

- `scan_menu` supplies typed menu actions and tile geometry. It delegates traversal
  to the item scanner and retains its existing three-column layout and parent stack.
- `scan_keyboard` supplies keys, modifiers, pages, prediction availability and
  geometry. It delegates traversal and pending activation to the item scanner.
  Prediction tokens still guard insertion, and queued prediction replacement
  remains a keyboard policy. Unchanged suggestions never restart the interval.
- `point_scan` retains its continuous movement strategy and uses the shared
  navigator for grid scanning. `point_workflow` composes point, menus, countdown,
  keyboard and execution-error stages within one session.
- Native hosts render `Frame` without activating Switchify. Domain actions are
  executed through the existing typed workflow requests and platform adapters.

## Settings

`scan_preferences::Preferences` resolves shared defaults and optional per-area
values for point scanning, menus and the keyboard into `Resolved` options. The existing top-level automatic, interval and
colour fields remain the shared defaults for compatibility. Missing overrides
inherit them; removing an override restores inheritance. Direction, pass limit,
item pattern and highlight thickness have backward-compatible defaults.

Use `Config::resolved(Area)` for effective settings. The workflow supplies the
active area's automatic mode to the session, so one manual area does not stop
another area's automatic movement. Switch eligibility requires navigation keys
if any area is manual. Pass limit zero means unlimited; grouped and linear item
scanning share the same navigator and execution revision. Keyboard skipping of
unavailable predictions counts automatic wraps but never manual passes.

### Row groups

The scanning patterns are **Linear scanning**, **Row scanning** and **Row and group scanning**. The last choice is saved as `pattern: "grouped"` with `rowGroups: true`, shared or for one area. In a local settings file, versions without row groups ignore `rowGroups` and use Row scanning. Synced settings moved to schema version 3 for `rowGroups`. Version 2 documents read with row groups off and areas following the shared choice. Older versions ask to be updated rather than overwrite a version 3 document. An area that has its own `pattern` but no `rowGroups`, as saved before row groups existed, has no row groups. Choosing the area's default clears both. Point scanning ignores row groups.

With row groups on, `ItemScanner::configured_rows` and `replace_rows` split any row of seven or more items into groups, as Switchify for Android's Group Scan does (`RowGroupingPolicy`). A row of n items gets round(√n) groups, at least two and at most four, each with at least two items. Groups are as even as possible, with the larger ones first: 10 keys split 4, 3, 3. Android also moves a cut next to a wide gap between items. Panel keys have no such gaps, so this is left out. Shorter rows are scanned as before.

Scanning goes row, then group, then item. Each group is an identified `scan_tree` group, so its highlight survives replacing the rows. Panels highlight the whole group with the row style and show "Select a group". After a group's last item, **Back to groups** highlights the group and returns to it. After a row's last group, **Back to rows** works as before. Menus never have more than three columns, so they never split.

### After a selection

Two preferences decide how scanning continues after a selection that does something, such as typing a key, clicking or scrolling. Each has a shared value and an optional value for each area.

| Preference | Values | Meaning |
|---|---|---|
| `nextScan` | `standard`, `automatic`, `wait` | Whether scanning moves on by itself or waits for Select |
| `startFrom` | `standard`, `beginning`, `selection` | Whether scanning starts from the beginning or from the item selected |

`standard` is what each scanner did before the preferences existed, and is the default:

| Scanner | `nextScan` | `startFrom` |
|---|---|---|
| Point scanning | Waits after a click, including an auto-selected one, a closing command or a drag | Always the beginning; the preference is ignored |
| Menus | Moves on after a scroll or media item | The item selected |
| Keyboard | Moves on after a key or suggestion | The beginning |
| Mouse panel | Moves on after an action | The beginning |

The beginning is the first row or item, or the last when the initial direction is reverse.

Rules that hold whatever is chosen:

- Selections that only navigate start from the beginning of what they open. These are opening a menu, page or panel, the position items, Back from the position items, Close, and the keyboard's modifier and Caps keys.
- Opening the keyboard or the mouse panel, or returning to the mouse panel, follows that panel's `nextScan`: with `wait` it waits for Select before scanning. This includes a switch set to open the panel. The Select that starts scanning is not waited after.
- Back in a menu returns to the item that opened it.
- The menu's mode and display items start a new point scan. The menu's speed, Pause and Reverse items stay where they are and do not follow the preferences.
- The mouse panel's Speed, Monitor and Drag keys are actions and follow both preferences.
- A failed action and a pause at the pass limit resume from where they always did.
- A chosen suggestion returns to the beginning, because its row is replaced.
- `wait` has no effect in an area that is not automatic, except that point scanning always waits unless `automatic` is chosen.
- A point scan that starts by itself still stops at the pass limit.

Every point scan takes up whichever window is in front, or none, until a switch moves or chooses something in it. A click may have brought another window forward, and a panel may just have closed. From then on, a change of window ends the scan as usual. A change of display ends a point scan at any time, and so does a change of work area except on macOS, where the work area is read again for each Space instead. The keyboard and the mouse panel are not tied to any window; see [the keyboard](qwerty-keyboard.md). Every panel opens on the display under the pointer: a new session starts there, the Home menu and the mouse panel follow the pointer from display to display, and the keyboard opens there and then stays on its display while that exists.

`keyboardWaitAfterTyping`, saved by earlier versions, still makes the keyboard wait. It applies only while the keyboard has no `nextScan` of its own and the shared value is `standard`. Settings no longer offers or changes it; the saved value is kept.

A value that is not recognised is dropped on its own when the file is read, and the other scan settings are kept.

`ItemScanner::continue_after_selection` applies both preferences for item scanners. `Workflow::used` decides what follows a used point.

The existing configure API cancels a running scan and waits for Select. Native
frames carry effective colour and thickness; individual renderers do not resolve
settings. Point line/grid geometry and movement speed remain separate controls.

## Touch

With the shared `touchPanels` preference on, a mouse click or touch on a tile of a menu or the keyboard chooses it. The native hosts stay non-activating and report the press and release points to `panel_clicks`. The scan tick resolves them against the tiles it last presented, and `Session::touched` moves the highlight to that tile and runs the ordinary Select path, so a touch is refused wherever a switch press would be. The mouse panel stays click-through. A panel that has shrunk to its icon, the mouse panel included, takes a touch anywhere on the icon, which only brings it back; for the next half second the whole panel absorbs clicks (`ClickArea::Absorb`), Settings and the mouse panel included, so a double click does nothing more. A press is tied to the tile and panel it was made on, and is dropped if either is replaced, or a switch is used, before the release. A click a switch injects hides the panel first when the pointer is over it, and the hosts ignore any press carrying Switchify's input marker, a phone's included, so an injected click never presses a tile. A tile that acts at the pointer with no chosen point is refused with a message.

## A panel kept on screen

With the shared `keepPanelOnScreen` preference on, the panel chosen as `startPanel` is on screen whenever scanning is armed. It is an ordinary active session, not a separate way of drawing, so touch, shrinking after inactivity, **Hide panel**, pointer avoidance and the phone handoff all work on it as they do on any open panel.

`Technique::rest` shows what a technique keeps between scans and returns whether it keeps anything. `Workflow` opens its start panel and, in automatic scanning, makes the scanner wait for Select. Manual scanning does not wait, because a waiting scanner ignores Next and Previous. `Session::rest` starts the session on it. The runtime's `rest_between_scans` makes that session when `Adapter::rests` says the user keeps a panel and no scan is running. It runs in the tick, and again straight after a switch action, so a panel does not leave the screen for a tick when an action ends the scan. A panel that cannot be made is tried again after `RETRY_MS` with scanning still armed, and `Data::rest_failed` puts the reason in the scanner's message. A retry makes the session once before input is released, so a failure that lasts releases nothing, and the session that is installed is made after the release, in the lock scope that installs it. A switch that asks for a session while none can be made is the same failure (`Data::rest_wanted`), so `press` notes it and leaves scanning armed too. Stopping scanning clears the retry time, and so does any session that is made meanwhile, such as the scan Select starts (`Data::install`). Home shows that message instead of saying the panel is on screen.

`Config::point` reads the preference and starts every scan in Panel scanning on the start panel. The saved `controlMode` and `startWith` are left alone, and `sync_mode` does not write the mode while a panel is kept, so turning the preference off restores what Select did before. Because those settings then name the mode every scan starts in, `apply_config` keeps the mode the running scan is in when a setting changes during it. The workflow's `resting` flag is set until a switch acts on the panel. A switch the waiting scanner ignores, such as Next, or one that only hides the panel or brings it back, leaves it set. A switch that opens the hidden panel again is use, and clears it. While it is set, `retain_open_panel` puts the panel back to rest. A kept panel that has been used and waits for Select again, at its pass limit or after a selection, is reopened as any open panel is and then made to wait. `kept_panel_waits` tells it by the start panel being what is open, however it was reached, while the setting is on (`PointSettings::keeps_panel`). `set_remote_scanning` keeps the wait when it rebuilds Home for the Disconnect tile. So a phone joining or leaving starts no scan on a kept panel that waits. An edit to the panels or menus rests on the start panel again, so a panel that loses its way back to Home gives way to Home and returns when it has one.
