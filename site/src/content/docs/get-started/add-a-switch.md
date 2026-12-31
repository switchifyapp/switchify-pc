---
title: Add a switch
description: Connect a jack or USB switch, let Switchify PC learn its key or gamepad button, choose what a press and a hold do, and filter out accidental presses.
---

Switchify PC sees a switch as a key press or a gamepad button press. Anything that sends a key or a button when you press it will work: a switch interface with a 3.5 mm socket, a USB switch, a keyboard key, or a game controller.

Learn a key or gamepad button on the computer first. Your paired Android device can then use that switch. See [PC Switches](/android/switch-forwarding/) for the steps on your phone.

## Connect the switch

**A jack switch.** Check which connector and socket your switch interface requires, push the plug fully into the interface, and connect the interface to the computer.

**A USB switch.** Connect it to a USB port. Plugging it in does not configure anything by itself; you still add it below.

**Choose a keyboard or gamepad mode on your interface.** Most interfaces have a mode setting. Mouse-click modes cannot be learned, so Switchify PC sees nothing when you press. In keyboard mode most interfaces send Space or Enter, and Switchify PC learns those. If your interface can be programmed, set it to F13 or higher (F13 to F20 on a Mac). Nothing else on the computer types those keys, so they never clash. F12 is reserved on Windows and cannot be used.

**Gamepad mode.** Interfaces such as the Smartbox Joycable, the Pretorian USB Switch and the Crick USB Switch Box can send gamepad buttons instead of keys, and so can a game controller, such as the Xbox Adaptive Controller on Windows. Switchify PC learns buttons 1 to 8 and shows them as *Gamepad 1* to *Gamepad 8*. Button 1 on any connected controller counts as the same switch. Gamepad buttons never type anything, so they cannot clash with the keyboard. Sticks, triggers and the direction pad are not switches.

## Learn the key

1. Choose the **Switches** tile at the top of the window, then **Add switch**.
2. Press and release your switch once. The key or gamepad button it sends appears as a badge.

   ![The learning dialog: Press and release your switch, with a Cancel capture button.](../../../assets/screenshots/add-switch-waiting.png)

3. Name the switch, or keep the name Switchify PC suggests, such as *Switch 2*. The suggestion is selected, so typing a name such as *Head switch* or *Foot pedal* replaces it. Choose what a press does, then choose **Save switch**.

   ![A new switch after learning the Space key, named Head switch, with Press and release set to Select and Save switch and Cancel buttons.](../../../assets/screenshots/add-switch-learned.png)

While the learning dialog is open it holds keyboard focus, so a press cannot scroll Settings or activate a button. Press Escape to cancel. **Show me how** at the top of the editor shows how to learn a switch and how to select with one.

If the computer goes to sleep while the learning dialog is open, Switchify PC stops listening and closes the dialog. On Windows this also happens when the screen comes back on after being off. The switch may show why. Learn the key again.

## Typing a name while switches are paused

While you are in a switch's **Name** field, Switchify PC pauses your switches, so a switch on Space or a letter key types into the name instead of running its action. After a new switch's key is learned, the name field is selected for you, so the pause starts straight away. The editor shows **Switches paused while you name this switch**, and scanning stops until your switches come back. Opening a switch to change what it does leaves your switches on.

Your switches come back when you leave the name field, save, cancel, close or remove the switch, leave Switches, or move to another app. A question such as **Discard this new switch?** also brings them back, so you can answer it with your switches. If you return to the name field, they pause again. If they do not, choose **Pause switches to type**.

If you type with your switches and the scanning keyboard, choose **Use my switches to type**, or hold one of your switches, including the one you have just learned, for 3 seconds and then release it. When you have held it long enough, the editor says **Release the switch to use your switches**, and your switches come back when you let go. Holding works with a switch that sends a key, pressed on its own: a key held with Ctrl, Alt or Command does not count. A switch interface that sends a stream of presses while you hold the switch counts as holding too. If yours cannot hold at all, wait: when nothing but your switches has been pressed for 20 seconds after the pause starts, your switches come back by themselves. Typing any other key keeps them paused. What your switches typed is removed: if nothing but your switches changed the name since the pause began, it goes back to how it was, including the suggested name. A paste or anything else you typed is kept. Your switches then stay on until you close that switch. To pause them again, choose **Pause switches to type**.

If you type with a keyboard, a key that is also one of your switches works as normal, including when you hold it down. Holding it for 3 seconds or more and then letting go brings your switches back and undoes what that key did, so hold Backspace or an arrow key for less time than that.

If one of your switches is a gamepad button, your switches are not paused unless you choose **Pause switches to type**, because gamepad switches would stop too and cannot be held to bring them back. A switch that sends a key can still be held to resume.

Your switches are not paused if none of them uses a key that types, for example when they all send F13 or higher, or gamepad buttons. They also stay on during switch practice, during a PC Switches session, or if Switchify PC is not the active window. The editor says why, and **Pause switches to type** tries again.

If switches are ever left paused this way, Home shows **Paused for typing** with a **Resume switches** button, ahead of anything else it would show, and so does the Switches page. Learning a key or adding a switch ends such a pause first. This is separate from **Pause listening** below: closing the editor does not end a manual pause.

## Typing in other fields

Your switches pause in the same way while you type in other text boxes in Switchify PC:

- a panel's name and description, and a tile's label, keys, text to type and action search, on the [Panels](/using/panels/) page;
- your email and sign-in code, under Account;
- the **Auto select delay**, on the Scanning page.

The ways back are the same as for a switch's name: leave the box, choose **Use my switches to type**, hold a switch for 3 seconds and let go, or wait 20 seconds pressing only your switches. Choosing **Use my switches to type** keeps your switches on for every box on that form until you close it. The message and buttons appear once you have been in one of the boxes on that form.

The boxes that record keys, such as **Keys** on a panel tile, pause your switches only when you reach them with the keyboard, for example with Tab. Pausing lets them record a key that one of your switches also uses, such as Space. If you choose one with a mouse or by scanning, your switches stay on, so your next switch press is not recorded by mistake. Holding a switch in one for 3 seconds records that key before your switches come back, so record the key you want again afterwards.

**Find a setting** is different, because you may reach it often by scanning. Choosing the box, with a mouse or with scanning, leaves your switches on. Your switches pause only when you open it from the keyboard: with Ctrl+K on Windows, Command+K on a Mac, `/`, or Tab. A line under the box says so. It has no buttons: leave the box, or hold a switch for 3 seconds and let go, to use your switches again. They also come back by themselves after 20 seconds if you press nothing but your switches. If one of your switches is a gamepad button, the search never pauses them, and the line under the box says why. If your switches are not paused for another reason, such as switch practice, the line says that too.

Each key belongs to one switch, but several switches can run the same action.

## Choose what a press does

The action list is split under headings, so related actions sit together. Give the switch one of these actions for a **press and release**:

- **Scanning**
  - **Select** chooses the highlighted item. Automatic scanning needs one switch set to Select.
  - **Next** and **Previous** step through items. Manual scanning needs Select, Next and Previous.
  - **Reverse direction**, **Pause / resume**, **Stop scanning**.
  - **Hide / show panel** hides the panel and pauses its scan. Press **Select** or use **Hide / show panel** again to bring it back. The first press restores the highlight without choosing anything.
  - **Auto select on / off** turns point scanning's [Auto select](/using/point-scanning/#auto-select) on or off.
- **Mouse**
  - **Left click at the pointer** clicks wherever the pointer is, with no point scan or menu. It works while scanning runs and while it waits for Select. See [Clicking](/using/mouse-panel/#clicking) for when scanning stays where it was and when it doesn't click.
  - **Move in blocks on / off** turns the mouse panel's [Move in blocks](/using/mouse-panel/#move-in-blocks) on or off.
- **Open a panel**: **Keyboard** or **Mouse** opens that panel, and **Point** starts point scanning.
- **Open a menu**: a built-in menu, such as **Home** or **Editing**. **Scanning settings** opens the Scanning menu.
- **My panels**: your saved custom panels. This heading appears once you have saved one.

The same choices are available for hold actions and forwarded switches. Elsewhere, such as the switch list, an action shows its full name, like *Open Home* or *Open keyboard*.

The action runs when you release. Scanning movement freezes while any switch is held, so a slow release never selects the wrong thing.

To change a saved switch later, choose **Edit** next to it on the Switches page.

## Hold actions

A switch can also have an ordered list of **hold actions**. Keep the switch down and each action is offered in turn on screen, one per interval. Release while an action is offered to run it. The interval is 1 second by default. Set it under **More options** on the Switches page, in **Hold timing**, with **Hold action interval**: use **−** and **+** to set it from 0.25 to 5 seconds, 0.05 seconds at a time. Holding on its own never runs anything; only the release does.

When the first hold action is ready, a message appears near the top of the screen. It follows your **Panel theme**. The outline and progress bar use the same highlight colour as the scanner. **Release for** tells you what you can choose now. **Keep holding for** shows what comes next. The bar fills until the next action takes over. The switch name and **Hold 1 of 3**, for example, tell you which switch you are holding and where you are in its list.

On the last choice, **Last action** replaces the next action and the bar disappears. Release to choose it. If you keep holding for an emergency stop, the action is cancelled.

Scanning instructions and messages use the same outline. They have no hold bar. If a hold covers a scanning instruction, releasing the switch clears the hold message.

To clear the screen with one switch, keep **Select** as the press action and choose **Hide / show panel** for a hold under **Scanning**. Hold and release to hide the panel, then tap to bring it back. End a mouse drag before hiding the panel.

While a panel you hid this way is hidden, **Next**, **Previous**, **Reverse direction** and **Pause / resume** do nothing. A panel that shrank to an icon under [Shrink panels after inactivity](/using/scanning-settings/#shrink-panels-after-inactivity) comes back on any of them instead. If you paused before hiding, the panel stays paused when it returns. Otherwise the highlight gets a full scan interval when it comes back.

**Hide / show panel** needs an open panel. It does nothing before scanning starts or while the point scanner is moving. During the Auto select countdown, a short press assigned to Hide opens the action menu and cancels the click.

To open a panel with a hold, add a hold and pick the panel under **Open a panel**, **Open a menu** or **My panels**. Create and save custom panels on the **Panels** page first. Opening a menu or custom panel starts its scan, including when scanning was waiting or paused. Back returns to Home. If a custom panel is deleted, replace its unavailable assignment in the switch editor.

In the switch editor, hold actions are tiles under **Hold**, in the order holding reaches them. Each tile shows how long to hold and the action, such as *Hold 1 s, Open keyboard*. The last tile, **Add a hold for…**, adds another and opens it ready to change.

Choose a tile to open its panel. There you can pick a different **Action**, **Move earlier** or **Move later** to change the order, or **Remove** it. **Close** closes the panel.

![Editing Head switch: This switch shows the key and name side by side, a note that switches pause while you type a name, and a Use my switches to type button. Under What it does, a press and release runs Select, and two hold tiles follow: Hold 1 s, Open keyboard, then Hold 2 s, Pause / resume, with a tile to add another.](../../../assets/screenshots/switch-editor.png)

## Press timing

If a switch gets pressed by accident, or one press selects twice, change these under **More options** on the Switches page, in **Press timing**. Both are off to begin with. Use **−** and **+** to change them 0.05 seconds at a time.

- **Hold before a press counts**: off, or up to 2 seconds. A press released sooner than this does nothing, so a tremor or a brief bump is ignored. Hold action timing starts once the press counts, so each hold action takes that much longer, and the emergency stop can too; Settings shows the exact times.
- **Ignore presses after a press**: off, or up to 3 seconds. After a press that counts, any switch pressed within this time does nothing. The time starts when you release the switch. This stops a switch that bounces, or a quick second press, from selecting again.

These apply to switches connected to the computer, not to switches connected to Android. Escape and the emergency stop below still work.

Press timing never delays a press that stops something repeating, such as mouse movement, scrolling or a repeating key. A press too short or too soon to count still stops it, and that press does not run the switch's action.

## Emergency stop

Press **Escape**, or hold any switch for at least 4 seconds (longer if that switch has a long hold list; Settings shows the exact time), to reset scanning. Switchify PC keeps the switch keys and waits for Select to start again.

## Use the switch key as a normal key

While a Select switch is saved, Switchify PC takes its key everywhere. For example, a switch set to Space cannot type a space in other apps.

To use the keys normally for a while, go to **Home** and find **Switches on this computer** under **Your setup**. Choose a time under **Pause for**, then choose **Pause listening**. Your switches stop controlling Switchify PC. Home shows when listening will resume. You can hide the window while you wait.

Choose **Until I resume** to pause without a timer. This is the default for each new pause. **Pause listening** in the Windows system tray or Mac menu bar also pauses without a timer.

A script can pause and resume listening too, with the [command-line tool](/using/other-apps/#pause-and-resume-listening).

To end either kind of pause early, choose **Resume listening** on Home, in the tray or in the menu bar. Restarting Switchify PC also ends the pause. You can test local switches again once listening resumes.

A remote scanning session on Android carries on during a pause. If the timer ends during that session, local scanning still waits for the session to end.

## On Windows

Switchify PC keeps capturing your switch keys while it is in the background or minimised, including when the key is pressed with Shift, Ctrl, Alt or Windows held. Keys you have not assigned pass through to whatever you are using. Switch control does not work on the Windows secure desktop, such as a UAC prompt. When the prompt closes, you may need to start a new scan.

## Confirming changes

When you remove a switch, the confirmation starts on **Keep switch**. Choose **Keep switch** to cancel removal. Tab and Shift+Tab stay within the dialog. While a change is saving, wait for it to finish before choosing another action.
