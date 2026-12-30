---
title: Point scanning
description: Choose any point on screen with a moving line, optionally narrowed by a grid, then click, drag or scroll there.
---

Point scanning lets you pick any spot on screen with one switch. Press Select to open [Home](/using/home-menu/), then choose **Point**. If you last used point scanning and *Select starts* is set to *Last mode used* on the Scanning page, Select goes straight back into it.

## Line only

1. A vertical line moves across the display. Press Select to fix the horizontal position.
2. A horizontal line moves down the display. Press Select to fix the vertical position.
3. An action menu opens at that point, or a click happens by itself if Auto select is on.

## Grid, then line

Narrow the search first:

1. Rows of a grid highlight in turn. Press Select to choose a row.
2. Cells in that row highlight in turn. Press Select to choose a cell. Choose **Back to rows** to go up a level.
3. The lines then run only inside that cell, as above.

The grid can be anything from 2 × 2 to 10 × 10. Switch between the two methods under **Point scanning** on the Scanning page, or from **Scanning** in Home. From Home, or from a menu or one of your panels opened from Home, the next point scan uses the method you chose and no scan starts. That includes a menu or one of your panels that Panel scanning starts on, and one opened by a switch or by a tile on the keyboard.

A **Line only** or **Grid then line** tile anywhere else starts a point scan with that method straight away: on the mouse panel, on a panel opened from it, or on the keyboard, wherever the keyboard was opened from. On the mouse panel, [end a drag first](/using/mouse-panel/#what-the-panel-offers). From then on you are in Point scanning, as you are after choosing **Point**: a keyboard opened from the point you choose closes back to point scanning. Point scanning also becomes the mode you used last, so with *Select starts* set to *Last mode used*, Select starts a point scan next time. With [Keep a panel on screen](/using/scanning-settings/#keep-a-panel-on-screen) turned on, the mode you used last stays as it was.

## Speed and passes

Line speed runs from very slow to very fast, and you can change it from Home while you work. The lines wrap at the edges. If a phase passes three times without a selection, the scan resets and waits for Select. Holding any switch freezes the position.

With [manual scanning](/using/scanning-settings/#movement), a line stays still until you press Next or Previous. Each press moves it one step, and the line still wraps at the edges. **Line speed** sets how long a step is: 5 pixels at **Very slow**, then 10, 20, 30, and 40 at **Very fast**, on a display at 100% scaling. A line stops only on whole steps from the edge it last left. Pressing Previous at the left or top edge wraps to the far edge and counts back from there. Choose a slower speed to reach a small target and a faster one to cross the screen in fewer presses. At **Medium**, crossing a display 1920 pixels wide takes about 96 presses. **Grid then line** cuts that down, because the lines then cross only the cell you chose. A step is never more than a quarter of the cell it crosses, so the line always has stops inside it. In a small cell the faster speeds can then take the same step. Steps you make yourself never count as passes.

## Auto select

With **Auto select** on, a countdown starts at the chosen point and a left click happens when it ends. The delay can be anything from 0.1 to 100 seconds. Press a switch during the countdown to open the action menu instead. A few switches keep their own press action: one that opens a panel or menu opens it, **Stop scanning** and **Pause / resume** stop or pause the countdown, and **Move in blocks on / off** changes that setting while the countdown carries on.

To turn Auto select on or off without opening settings, give a switch the **Auto select on / off** action, under **Scanning** in the switch action list. It saves the change, and scanning keeps its place. Pressing it during a countdown opens the action menu, as any other switch does.

## The action menu

| Action | What it does |
| --- | --- |
| **Left click**, **Right click**, **Double click** | Click at the point. |
| **Scroll** | Up, down, left or right at the point, three wheel steps per press. |
| **Drag** | Start a drag here. Nothing is held yet. Point scanning runs again to choose the destination, then **Drag here** performs it, or **New destination** lets you choose again. |
| **More clicks** | Middle, triple, Shift, Ctrl, Alt and Windows or Command click at the point. |
| **Keyboard** | Open the scanning [keyboard](/using/keyboard/) with focus left where it is. |
| **My panels** | Shown once you have made [panels](/using/panels/) of your own. Opens the list of them; choose one to open it. Its mouse tiles act at the point. |
| **New point** | Start a fresh scan on the same display. |
| **Home** | Open [Home](/using/home-menu/) for editing, windows, browser, media, zoom and the rest. |
| **Close menu** | Stop scanning. |

A crosshair marks the point you chose while the action menu is open. If you open More clicks from this menu, the crosshair stays at that point. If you open More clicks from the mouse panel, no crosshair appears.

## After a selection

By default a click ends the scan and Select starts the next one. On the Scanning page, **After a selection** can be set to keep scanning so the next scan starts by itself.

## Several displays

Point scanning runs on one display at a time. Choose **Displays** in Home, then **Next display** or **Previous display**, to move it.

## When the scan stops

If the display or the window in front changes after you have started choosing, the scan cancels so a point is never used on a window it was not chosen over. The keyboard and the mouse panel stay open through such changes.
