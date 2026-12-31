---
title: Scanning settings
description: What Select starts, keeping a panel on screen, automatic or manual movement, scan rate, first-item and in-group timing, time remaining, sound while scanning, pass limit, scanning pattern, what happens after a selection, shrinking panels after inactivity, choosing tiles by touch, and how the highlight looks.
---

These settings are on the **Scanning** page. They save as you change them and apply straight away. The row of tiles at the top of the page shows what each section is set to; choose one to go to it, or type what you are looking for in **Find a setting**.

## How scanning works

The **How scanning works** link on the Scanning page opens this section.

- **Two modes.** **Point scanning** picks a place on the screen with a moving line, or a grid then a line, and then offers clicks, scrolling and dragging there. In **Panel scanning**, panels such as the [mouse panel](/using/mouse-panel/) or the [keyboard](/using/keyboard/) stay open between actions.
- **Home.** Select opens [Home](/using/home-menu/) unless you chose **Last mode used**. Home offers Point, Mouse and Keyboard, and menus of commands, such as Apps and windows, that act on the app in front. Home is also a tile in the Point action menu and on the mouse panel.
- **A panel kept on screen.** With [Keep a panel on screen](#keep-a-panel-on-screen) turned on, the panel chosen under **Panel scanning starts on** is there whenever scanning is ready, and every scan starts from it.
- **Changing mode.** Choose **Point** or **Mouse** on Home, or give a switch **Point** or **Mouse**, under **Open a panel**.
- **After an action**, scanning stays in the same mode. **Close menu**, **Stop scanning**, **Close** on the mouse panel, or Escape ends the session, so the next Select opens whatever **Select starts** is set to. A panel kept on screen comes back instead.
- **Switches** run their action when you release them, and holding any switch freezes the highlight. Manual scanning needs Select, Next and Previous; automatic scanning needs only Select. See [Add a switch](/get-started/add-a-switch/).
- **Repeating** mouse movement, scrolling and keys stop with a switch, on press or on release, as set under [Mouse pointer](#mouse-pointer). Stopping does not run the switch's own action, and Press timing does not hold it back.
- **A phone** connected to control the computer pauses scanning on the computer until it disconnects. When you stop PC Switches or disconnect, open panels stay on screen. Point scanning stops. Menus and panels that use a point you chose close too. See [Pairing](/android/pairing/).

## Chosen options

Chosen options in Settings have a filled background and a checkmark. A separate outline shows which control has keyboard focus. The scanner colour still controls the highlight on the scanning panels.

## Starting

**Select starts** chooses what your Select switch does when you start scanning:

- **Home menu** opens [Home](/using/home-menu/), where you choose Point, Mouse, Keyboard or a menu of commands.
- **Last mode used** goes straight back to the mode you used last. If that was **Point scanning**, Select starts point scanning. If it was **Panel scanning**, Select opens the panel chosen under **Panel scanning starts on**.

**Panel scanning starts on** chooses the panel that opens when Panel scanning starts. It is the [mouse panel](/using/mouse-panel/) unless you change it. You can choose:

- the mouse panel or the [keyboard](/using/keyboard/)
- [Home](/using/home-menu/) or one of its menus, such as Media or Apps and windows (More clicks and Displays are not offered: More clicks acts at the pointer, and choosing a display starts point scanning there)
- one of [your own panels](/using/panels/).

A menu or one of your panels opens as if you chose it from Home. After an action on it, the same panel opens again. If an action fails, the panel opens again with a message. A keyboard you open with a tile on it closes back to it. On a page you open from that keyboard, **Back** and actions that would otherwise return to Home lead back to it; actions that keep their page open, such as **Play / pause**, stay there as they do everywhere. In Panel scanning, a switch set to open the same menu or panel opens it as the start panel, as long as it has a **Back** or **Home** tile. **Back** goes to Home, where **Scanning** holds **Pause** and **Open Switchify**. When the keyboard is the start panel, **Close** on the keyboard goes to Home. If you delete the panel you chose, Home opens instead. Home also opens instead when the panel or menu has no **Back** or **Home** tile, so you can always get back to Home. The setting tells you when this happens.

A **Last:** label under **Select starts** shows which mode you used last, such as *Last: Panel scanning*. For the two modes and how to change between them, see [How scanning works](#how-scanning-works).

**Select starts** only decides how scanning opens when you start it. After an action, scanning stays in the same mode, and [After a selection](#after-a-selection) covers what happens next. For example, after a click at a point the next Select starts Point scanning again, and Home says so. With point scanning's **After a selection** set to keep scanning, the next point scan starts by itself and needs no Select. Select goes back to what **Select starts** says when that scan reaches its **Pass limit** or is closed with nothing chosen, and when you stop scanning. Changing a setting on the Scanning page, other than the keyboard layout, stops scanning too.

## Keep a panel on screen

**Keep a panel on screen** is off unless you turn it on. It is in the **Starting** section of the Scanning page, below **Panel scanning starts on**.

When it is on, the panel chosen under **Panel scanning starts on** is on screen whenever scanning is ready. You don't press Select to open something first. Choose the [mouse panel](/using/mouse-panel/) to have movement and clicks always there, the [keyboard](/using/keyboard/) for writing, or one of [your own panels](/using/panels/) with the actions you use most.

- In automatic scanning the panel waits with no highlight. Press Select and scanning starts from the beginning. That press chooses nothing.
- In manual scanning the first item is highlighted, and Next and Previous move from there.
- After you choose a tile, [After a selection](#after-a-selection) and **Pass limit** work as they do on any panel.
- When a scan ends, the panel comes back and waits again. A scan ends with **Close menu**, **Close** on the mouse panel, **Stop scanning**, **Open Switchify** or Escape. A point scan ends when it reaches its **Pass limit** without a selection. It also ends after a click or a drag at a point you chose, unless point scanning's **After a selection** is set to keep scanning. Then the next point scan starts by itself.
- **Select starts** is not used while this is on, so the page greys it out. Turn this off and Select starts what it did before.
- You reach Home, the other menus, the keyboard and point scanning from the panel, for example with **Home** on the mouse panel or a **Back** tile on a panel of yours. A switch set to open a panel, such as the keyboard, still opens it.
- If the panel you chose has been deleted, or has no **Back** or **Home** tile, Home is kept on screen in its place.

The panel covers part of the screen. The windows behind it keep their size and do not move out of its way. Put the panel where it covers least with the **Position** tile on the keyboard or the mouse panel, or lower **Panel opacity** to see through it. **Move away from the pointer** works as it does for any panel.

You can still get the panel out of the way for a while:

- [**Hide panel**](/using/panels/#hide-a-panel) hides the panel until you press Select or a switch set to **Hide / show panel**.
- [Shrink panels after inactivity](#shrink-panels-after-inactivity) shrinks it to a small icon after the time you set, and any switch brings it back. A switch set to open a panel or to **Stop scanning** does that instead.

Either way the panel comes back as it was. If it was waiting for Select it still waits, and the press that brings it back starts no scan.

If your phone connects or disconnects while the panel waits for Select, it carries on waiting. That includes a panel that stopped at its pass limit.

With [Choose tiles by touch](#choose-tiles-by-touch) on, you can touch a tile on the waiting panel without pressing Select first. The mouse panel's tiles can't be touched.

If Switchify PC can't show the panel, for example while no display can be read, Home says so and the panel appears as soon as it can.

The panel leaves the screen while scanning is off, such as when listening is paused or no switch is set to Select, and returns when scanning is ready again. A phone disconnecting is different: as with any open panel, the panel it leaves stays on screen. It is one setting for every panel, and it follows you to other computers when you sign in.

## Settings for each part

The **Mouse panel** and **Keyboard** cards open the [Mouse](/using/mouse-panel/) and [Keyboard](/using/keyboard/) pages. You can also open either page from the sidebar.

Below **Starting** are four cards: **Point scanning**, **Mouse panel**, **Menus** and **Keyboard**. Each follows the shared scan settings on the rest of the page, such as the scan rate and colour. The mouse panel is the exception: until you choose automatic or manual scanning for it, it does what the keyboard does, and its card says so when the keyboard has its own choice. On the Mouse page, while the keyboard has its own choice and the mouse panel has none, **Automatic scanning** is marked **Follows the keyboard** where other settings say **Default**. If the mouse panel has its own choice as well, it is marked **Custom**, and **Follow the keyboard** drops that choice. Choose a card to change those for just that one, such as a slower scan rate for the keyboard. A card also holds settings of its own, like the point scanning method or the keyboard layout. The card shows how many shared scan settings you have changed for it; its own settings are not counted. Inside a card, **Reset scanning overrides** puts the changed scan settings back.

## Scanning pattern

Choose how the highlight moves through menus, the keyboard and the mouse panel. You can also choose a different pattern for each of them. [Radar](/using/mouse-panel/#radar) uses the mouse panel's pattern when you choose an area.

- **Linear scanning** highlights one item at a time.
- **Row scanning** is the default. Press Select to choose a row, then press Select again on the item you want. This is also called row-column scanning.
- **Row and group scanning** adds a step for rows of seven or more items. Choose the row, then a smaller group, then the item. Shorter rows work like Row scanning.

One outline joins neighbouring tiles in the highlighted row or group. Empty slots break the outline because scanning skips them. When you reach individual items, only one tile lights up.

Choose **Show examples** to see how each pattern reaches the letter L. Playing the examples leaves your settings alone. If your computer uses reduced motion, choose **Next example step** to move through the example yourself.

## Movement

- **Automatic** scanning moves by itself. Set how long each step takes with **Auto scan rate**: use **−** and **+** to change it a tenth of a second at a time, from 0.1 to 10 seconds. It needs one switch set to Select.
- **Manual** scanning moves only when you press Next or Previous. It needs Select, Next and Previous. In point scanning each press moves a line one step, and **Line speed** sets how long the step is. See [Speed and passes](/using/point-scanning/#speed-and-passes).
  - One part set to manual is enough to need Select, Next and Previous. Without Next and Previous on this computer, its switches cannot scan any part, including the parts still set to automatic.
  - A note under **Automatic scanning** says so while this computer's switches do not cover Next and Previous. When this computer has a Select switch and nothing else stops scanning, the message at the top of the page says which parts are set to manual.
  - Add Next and Previous in **Switches**, or turn **Automatic scanning** back on for those parts. With **Sync switches** off, scanning settings still sync, so check a second computer after you choose manual scanning.
  - A session started from a phone needs **Next** and **Previous** among the switches assigned on Android. See [PC Switches](/android/switch-forwarding/).
- **Initial direction** can be forward or reverse.
- **Pass limit**: stop after 1, 2, 3, 5 passes, or never. The default is 3. After the last pass, scanning waits for Select.
- **Extra time on the first item**: off, or up to 3 seconds. Use **−** and **+** to change it a tenth of a second at a time. The first item stays highlighted for longer when scanning starts, starts again after a selection, or moves into or back out of a row or group, giving you time to react.
- **Time inside a row or group**: the same rate, 1.5 times as long, or twice as long. Items inside a row or group stay highlighted for this long compared with the scan rate. Rows and groups themselves move at the scan rate.

The last two are shared by menus, the keyboard and the mouse panel, and only change automatic scanning. Point scanning keeps its own line speed, which in manual scanning sets how far each press moves a line.

## Time remaining

Turn on **Show time remaining** to see how long you have to press Select during automatic scanning. A line through the centre of the highlight gets shorter as time runs out. When the scanner moves down the rows, the line disappears from top to bottom. When it moves across a row to the right, the line disappears from left to right. Reverse the scan and the line shrinks the other way.

The line starts again when the highlight moves. If you pause scanning, the line disappears. When you resume, it shows the time you had left. It includes any extra time on the first item or inside a group.

This setting is off by default. It applies to automatic scanning in menus, panels, the keyboard, the point scanning grid and Radar's area selection. The line stays hidden during manual scanning and while lines or the radar beam sweep across the screen.

## Sound

**Sound while scanning** is off unless you turn it on. When it is on, a short tick plays each time the highlight moves to another item, row, group or grid block. It ticks when the highlight moves by itself and when you press Next or Previous, so you can follow the scan by ear as well as by sight. A tick also plays when another menu or panel opens. The [radar](/using/mouse-panel/#radar) ticks as it chooses an area. Point scanning's sweeping lines and the radar's turning beam move smoothly, so they make no sound. The tick plays at your computer's volume. It is shared by every scanner and follows you to other computers when you sign in.

## After a selection

- **After a selection**: keep scanning, or wait for Select.
- **Start again from**: the beginning, or where I selected.

Set to wait, automatic scanning stops after every selection until you press Select again. That includes choosing a modifier such as Shift, Caps, another page, a setting or **Reverse**, as well as typing a key or clicking.

When the keyboard, the mouse panel or a menu opens, it follows its own **After a selection** choice. Set to wait, it opens without moving and starts scanning from the beginning when you press Select. This also applies when you go back to the mouse panel, for example after closing the keyboard. The one exception is the Select that starts scanning: a menu or mouse panel it opens scans straight away.

Opening a row or group is not a selection, so scanning carries on inside it. Choosing to start a point scan or the radar starts it straight away.

Choosing **Back** in a menu opens the menu above it afresh, scanning from the beginning like any menu you open. It does not carry on from the item you chose before.

## Shrink panels after inactivity

**Shrink panels after inactivity** is off unless you turn it on. It is under **More options** on the Scanning page, below **Pass limit**. In version 1.46 and earlier it was called **Hide panels after inactivity**, and it cleared the screen instead of leaving an icon.

When it is on, **Time before panels shrink** appears below it. It starts at 30 seconds. Use **−** and **+** to change it five seconds at a time, from 5 seconds up to 300 seconds, which is 5 minutes. If you turn the setting off, your time is kept for when you turn it on again.

When you haven't used a switch for that long, the open panel shrinks to a small square so you can see what is behind it. The square holds the panel's icon, such as a keyboard or a house for Home, and sits where the panel is docked. Home and the other menus, [your own panels](/using/panels/), the keyboard and the mouse panel all shrink this way. The panel keeps its page and highlight, and scanning stops until it comes back.

Press any switch to bring the panel back. That press does nothing else, so it won't choose a tile, move the highlight or click. A switch set to open a panel, such as the keyboard, opens that panel as usual, and a switch set to **Stop scanning** stops it.

With [Choose tiles by touch](#choose-tiles-by-touch) on, a touch or click on the icon brings the panel back too. For half a second after that, clicks on the panel do nothing, so a double click doesn't choose a tile. The icon stays put under the pointer. With **Choose tiles by touch** off, clicks pass through the icon to the window behind it, and **Move away from the pointer** moves the icon aside as it does a panel.

This differs from a panel you hide yourself with [**Hide panel**](/using/panels/#hide-a-panel). That one leaves nothing on screen, and stays hidden until you press **Select** or a switch set to **Hide / show panel**.

Pressing or holding any switch counts as using the panel and starts the time again. That includes a switch that clicks at the pointer.

In automatic scanning the time keeps counting while the highlight moves by itself, so choose a time long enough to reach the item you want. A panel that has reached its pass limit and is waiting for Select shrinks too. So does a paused panel, and it is still paused when it comes back.

The time also counts while scanning is off and a panel is left on screen, such as after your phone disconnects. That panel comes back at the first switch press once scanning is on again. See [Hide a panel](/using/panels/#hide-a-panel) for what a phone connecting or disconnecting does to a hidden panel. A shrunk one is treated the same way.

The time never shrinks these:

- point scanning's lines and grid, and the Auto select countdown
- [Radar](/using/mouse-panel/#radar)
- a key that is held down or repeating
- mouse movement or a scroll that is repeating
- the mouse panel while it holds a drag.

When a hold, repeat or drag ends, the panel gets the whole time again.

Every panel shares the one time, and it follows you to other computers when you sign in. To hide a panel straight away, see [Hide a panel](/using/panels/#hide-a-panel).

## Choose tiles by touch

**Choose tiles by touch** is off unless you turn it on. It is under **More options** on the Scanning page, below **Shrink panels after inactivity**.

When it is on, a touch or a mouse click on a tile chooses that tile, as if the highlight had been on it when you pressed Select. Use it with anything that clicks where you point: a mouse, a head mouse, a touchscreen on Windows, or eye gaze software that moves the pointer and clicks for you. Your switches and scanning carry on working as before, so you can mix the two.

It works on [Home](/using/home-menu/) and the other menus, [your own panels](/using/panels/) and the [keyboard](/using/keyboard/). The [mouse panel](/using/mouse-panel/) does not change, because its tiles act where the pointer is. The one touch it takes is on its icon, after it has [shrunk](#shrink-panels-after-inactivity).

- Press and let go on the same tile. If you slide off the tile before letting go, or press a switch while holding, nothing is chosen. A touch made while a switch is held down chooses nothing either.
- A touch on the gap between tiles, or on the panel's name, does nothing. The **Settings** button on the bar opens Settings as usual.
- While you can choose their tiles, these panels do not pass clicks to the window behind them. Move or hide the panel to reach what it covers. A panel left on screen while scanning is off passes clicks through again, apart from its **Settings** button.
- These panels stay where they are while the pointer is over them, even with **Move away from the pointer** turned on.
- Open a panel with a switch first. A touch does not start scanning, and it does not bring back a panel you hid. It does bring back one that has [shrunk to an icon](#shrink-panels-after-inactivity). A panel [kept on screen](#keep-a-panel-on-screen) is already open, so you can touch it straight away.
- A touch counts as using the panel, so it starts the **Time before panels shrink** again.
- While a key is repeating, a touch on a tile you could choose stops it and chooses nothing. While a message is waiting for Select, such a touch clears it and chooses nothing. An empty slot or the tab of the page already open does neither.
- A tile that acts at the pointer, such as **Left click** on one of your panels, in More clicks or added to the keyboard, can't be chosen by touch, because the pointer is on the tile. A short message says so, and the next touch or Select clears it. After you choose a point with point scanning, the clicks offered there can be touched, and they act at the point you chose.
- A click Switchify PC makes for you never chooses a tile. A click from a switch set to **Left click at the pointer** goes to the window behind the panel, which hides for a moment to let it through, as it does with this setting off. A click sent from your phone does nothing on the panel.

## Appearance

- **Scanner colour**: red, green, blue or yellow. Saved white scan highlights change to blue.
- **Highlight thickness**: thin, standard or thick.
- **Panel size**: small, medium or large. For the Switchify PC window itself, use [Text size](/account-and-privacy/#text-size).
- **Panel opacity** controls how much you can see behind the keyboard, mouse panel, menus and your own panels. The default is **100%**, which is solid. Choose a lower percentage, down to **50%**, to see through the whole panel. This also fades the keys, labels and scan highlight. Raise the percentage if they become hard to see.
- **Panel theme**: match system, light or dark. This colours the keyboard, the mouse panel, Home, the action menus, [your own panels](/using/panels/) and on-screen messages for scanning and switch holds. **Match system** follows your computer's light or dark setting, and the panels change when it does. On light panels the scanner colour is drawn in a deeper shade so the highlight stays easy to see.
- **Colour the built-in panels**: on unless you turn it off. Each built-in panel shows its own colour on the bar along its top, beside its name, so you can tell where you are at a glance: the keyboard is blue, the mouse panel and the pages after you choose a point are green, and each menu has a colour of its own (see [Home](/using/home-menu/#colours)). Home's tiles share the colour of the panel they open. Off, the bars are plain, and so are Home's tiles unless you rearranged Home. A rearranged menu keeps the colours it was saved with, and colours you gave tiles yourself stay either way.

The keyboard, the mouse panel, Home and the action menus share one position on the screen. Change it with the **Position** tile on the keyboard or the mouse panel.

Menus, the keyboard and the icon of a shrunk panel stay put while [Choose tiles by touch](#choose-tiles-by-touch) is on, and the note under **Move away from the pointer** then says that it moves only the mouse panel. **Move away from the pointer** is under **Panel position** on the **Mouse panel**, **Menus** or **Keyboard** card. It is one setting, so changing it on any of those cards changes it for all of them. When it is on, a panel or menu under the pointer moves to the other side of the screen and comes back when the pointer moves away.

## Point scanning

Line speed, line-only or grid-then-line, grid size, and Auto select are on the **Point scanning** card. See [point scanning](/using/point-scanning/).

## Mouse pointer

Pointer speed, Move in blocks with its block size and block speed, repeat while holding, and whether a press or a release stops repeating are in the **Mouse pointer** section on the **Mouse** page. See [Mouse panel and radar](/using/mouse-panel/).

## Selecting and holding

What each switch does on a press, hold actions and their interval, and the emergency stop are on [Add a switch](/get-started/add-a-switch/).

## Settings on another computer

Sign in to your Switchify account and these settings, your switches and your keyboard layout follow you to other computers. See [Account, updates and privacy](/account-and-privacy/).
