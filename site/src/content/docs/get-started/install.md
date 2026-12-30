---
title: Install
description: What you need, how to install Switchify PC on Windows or Mac, and what the setup guide asks.
---

## What you need

- **Windows:** Windows 10 or later on a PC with an Intel or AMD processor, or Windows 11 on a PC with an ARM processor, such as Snapdragon.
- **Mac:** A Mac with an M1 chip or later (Apple silicon) on macOS 13.3 or later. Intel Macs are not supported.
- **Bluetooth Low Energy**, only if you want to pair with Switchify on Android.
- **A switch** that reaches the computer as a key press, through a switch interface or a USB switch. See [Add a switch](/get-started/add-a-switch/).

Linux is not supported.

## Install

Download the latest release from [GitHub releases](https://github.com/switchifyapp/switchify-pc/releases).

Already installed? Update from **Settings**, **Updates**, **Check for updates**.

- On Windows, run the installer. There are two, so pick the one for your PC's processor:
  - The file ending in `x64-setup.exe` is for PCs with an Intel or AMD processor. Most Windows PCs have one of these.
  - The file ending in `arm64-setup.exe` is for PCs with an ARM processor, such as Snapdragon.

  Not sure which you have? Open **Settings**, **System**, **About**, and look at **System type**. "x64-based processor" means the x64 installer; "ARM-based processor" means the arm64 installer.
- On a Mac, open the disk image and drag Switchify PC to Applications.

### If you installed the x64 version on an ARM PC

Before version 1.7.3 there was only an x64 installer, and it runs on Windows 11 ARM PCs through Windows emulation. That copy keeps working and keeps updating to new x64 versions. To change to the ARM version, uninstall Switchify PC from **Settings**, **Apps**, then run the `arm64-setup.exe` installer.

## Trial and upgrading to 1.4.0

Version 1.4.0 introduces a full 30-day trial and purchase licences for one
computer. If you upgrade from an earlier free release, your trial starts when
you first open the licensing-enabled app. You can see the days remaining in
the **Licence** section under **Settings**, **Account and licence**.

Already bought from [AT Superstore or another reseller](/licence/#bought-from-a-reseller)?
Copy your order key and choose **Paste and activate** in the Licence section.
You do not need to buy again. If you bought directly from Switchify, you can
also import the licence attachment from your purchase email.
First activation needs an internet connection and
a Switchify account is not required. Each successful licence check then allows
up to 30 days offline. If that allowance ends, reconnect and choose **Check
licence now**. Settings and licence entry stay available when control is locked.
See [licences, activation and offline access](/licence/) for the full details.

## The setup guide

The first time Switchify PC opens, a guide walks you through the steps below. If you choose to connect a phone, the steps after How will you connect? are Connect your phone, Try it, then Last choices.

1. **Input access.** On a Mac, Switchify PC needs Accessibility permission to control the pointer and keyboard. Choose *Open Accessibility Settings*, turn on Switchify PC under Privacy & Security, then come back to the app. It checks again by itself when its window regains focus. This step appears only on a Mac that still needs permission. After permission is granted, the guide continues to the next step. If Switchify PC is already turned on but access is still needed, choose **Still not working?** for the steps: select the Switchify PC row, click Remove, come back to Switchify PC, open Accessibility Settings again and turn on the new Switchify PC entry.

   ![The Input access step of the setup guide on a Mac, with an Open Accessibility Settings button, a Still not working? button and a Show me how demonstration.](../../../assets/screenshots/setup-input-access-macos.png)

2. **How will you connect?** Choose **A switch on this computer** if your switch is plugged in through a switch interface or a USB switch, or **Switchify on my Android phone or tablet** if you control the computer from Switchify on Android. You can set up the other one later. The phone choice is unavailable, and says why, on a computer without the Bluetooth features Switchify PC needs or when Bluetooth could not start.

   ![The How will you connect step, with A switch on this computer chosen and Switchify on my Android phone or tablet beside it.](../../../assets/screenshots/setup-connect.png)

3. **Scanning pace.** Choose how fast scanning moves: **Very slow** (2.5 seconds on each item), **Slow** (1.5 seconds), **Medium** (1 second, the usual pace) or **Fast** (0.7 seconds). A demo below the choices moves a highlight at the chosen pace; **Pause demo** stops it. Each pace also sets **Line speed** for Point scanning to the same level, though the step does not show it. Change either at any time in **Scanning**, where other timing settings, such as extra time on the first item, also apply. If the Home menu, Point scanning, the keyboard or the mouse panel has its own scan rate in Scanning, the step says so: a pace here does not change it. If your computer prefers reduced motion, the demo starts paused; choose **Play demo** to watch it. This step is left out if you chose to connect a phone, because Switchify on Android has its own pace.

   ![The Scanning pace step with Medium chosen, and a demo row of six numbered items with the first highlighted.](../../../assets/screenshots/setup-pace.png)

4. **Last choices.** Two choices on one step. Make both, then choose **Next**. If you chose to connect a phone, this is the last step, and **Finish** saves your choices:
   - **Start with system** or **Start manually**. With Start with system, Switchify PC starts quietly when you sign in, in the system tray on Windows or the menu bar on a Mac.
   - **Share diagnostics** or **Don’t share**. Nothing is shared unless you choose to. The step says what reports are and what they never include: your typing, commands, pairing secrets, device names or full paths. See [Account, updates and privacy](/account-and-privacy/).

   ![The Last choices step, with Start with system chosen and Don’t share chosen.](../../../assets/screenshots/setup-last-choices.png)

5. **Add your switch** or **Connect your phone**, depending on your choice. Add your switch comes after the quicker choices, just before Try it. Connect your phone comes straight after you choose a phone.
   - **Add your switch.** Choose **Add switch**, press your switch once so Switchify PC learns the key it sends, then name it or keep the suggested name. [Add a switch](/get-started/add-a-switch/) shows each part of this. This step shows only your switches. Timing, hold timing and switches forwarded from a phone are in **Switches** after setup. If you choose **Next** before a switch is saved, the guide says what is missing. To finish setup without a switch, choose **Set up switches later**. Home then shows **Finish setting up** until you add one in **Switches**.

     ![The Add your switch step with one saved switch, called Head switch, on the Space key, set to Select.](../../../assets/screenshots/setup-add-switch-saved.png)

   - **Connect your phone.** Shows whether this computer is ready to pair, a QR code to get Switchify from Google Play, and the pairing steps. When a pairing request appears, check that the codes match before you approve it. If you choose **Next** before a device is paired, the guide says what is missing. To pair later, choose **Pair later**, which moves on to the next step; pairing is always in **Settings**, under **Mobile**. See [Pair your device](/android/pairing/).

     ![The Connect your phone step, showing Ready to connect, the QR code for Switchify on Google Play and the three pairing steps.](../../../assets/screenshots/setup-connect-phone.png)

6. **Try it.** Choose **Start practice**, press **Select**, and choose **Block 3** with your switch. The practice blocks scan the way the Home menu will: with automatic scanning the highlight moves by itself at your pace, and with manual scanning you move it with **Next** and **Previous**, which then need switches of their own. Like the menu, the highlight stops after its passes; press **Select** to start it again. Block 3 is marked **Goal**. Nothing in practice clicks or types. To stop, choose **Stop practice**, press **Escape**, or hold any switch; practice also ends after two minutes, when a pairing request appears, when Switchify PC is no longer the active window, or when you leave the step. The guide tells you when you have chosen Block 3, or which block you chose instead so you can try again. Choose **Finish** to save your choices. If you chose to connect a phone, this step says how to start PC control from the phone instead, and that scanning on this computer pauses while the phone is connected; **Next** then goes on to Last choices.

   ![The Try it step during practice, with six blocks, Block 2 highlighted, Block 3 marked Goal, and a Stop practice button.](../../../assets/screenshots/setup-try.png)

7. **You’re ready.** Once **Finish** or **Set up switches later** saves your choices, the guide says what to do next:
   - **A switch on this computer, and scanning is ready.** It says how a scan starts with your [scanning settings](/using/scanning-settings/): press Select to open Home, press Select to start the mode you used last, or scan the panel that Switchify PC keeps on screen. If none of your switches has Select on a press, only as a [hold action](/get-started/add-a-switch/#hold-actions), and no panel is kept on screen, it says to hold the switch until Select is offered and then release it. If a scan is already under way and no panel is kept on screen, it says that Switchify PC is scanning. Home says the same.
   - **A switch on this computer, and scanning is not ready.** It passes on Home’s message after **Home says:**, and changes when Home does. This happens when no switch has the Select action yet, when Switchify PC still needs input access, while a phone is connected, or while a panel on screen that is not one you keep there is waiting for Select.
   - **No switch saved yet.** It says to add one in **Switches**.
   - **A phone.** It says to open PC control in Switchify on the phone, or to pair the phone first.

   When at least one switch is saved on this computer, whichever way you chose to connect, it also says how to stop scanning: press **Escape**, or hold any switch for the time shown. It also offers shortcuts to **Scanning**, **Panels** and **Help**. Choose **Start using Switchify PC**, or press **Escape**, to close the guide, or choose a shortcut to close it and open that page. Your choices are already saved. If you reopen the guide later and choose **Set up switches later** without changing your last choices, they are not saved again.

   ![The You’re ready screen, saying Press and release your Select switch to open Home, then choose what to control, and how to stop scanning, with Open Scanning, Open Panels and Open Help shortcuts and a Start using Switchify PC button.](../../../assets/screenshots/setup-ready.png)

On any step, you can leave the guide with **Skip setup for now** and reopen it later from Help. It is unavailable only while a switch is being added, edited or saved.

## When setup is done

Home shows **Ready** when Switchify PC is waiting for your switches, and says how a scan starts. While a scan is under way, Home shows **Scan under way**. When a panel on screen is waiting for Select before it scans, Home shows **Waiting for Select**. If you keep a panel on screen, Home stays on **Ready** both times. Unless you changed how scanning starts, press and release your Select switch to open the Home menu. [Starting](/using/scanning-settings/#starting) has the other choices.

The sidebar on the left opens Home, Switches, Scanning, Mouse, Keyboard, Panels, Settings, Account and Help. Connecting a phone or tablet is optional, so it is in **Settings**, under **Mobile**. The current page stands out as a raised tile with an edge, a short red marker beside it and a red icon. The sidebar and search bar stay available while you scroll. In a very narrow window, the page buttons move above the workspace. Scanning choices keep your chosen scanner colour and thickness.

![The Switchify PC Home page with its sidebar, Find a setting at the top, a Ready status panel and shortcuts for common tasks. Under Your setup, Pause for and Pause listening appear below Switches on this computer.](../../../assets/screenshots/home.png)

## Finding a setting

- **Find a setting** is the box beside the page tiles. Type a word such as *speed*, *colour*, *phone*, *switch* or *licence* and matching settings appear, each with the page and section it lives in and what it is set to now. Spelling does not have to be exact, and everyday words work: *phones*, *colr* or *quicker* still find the setting. Choose one to go straight to it; it is outlined for a moment so you can see where you landed. Pressing **/** puts the cursor in the box.
Find also understands what you mean: *my scan is too quick* finds Auto scan rate, and this runs on your computer with nothing sent anywhere.

- **On this page** is the row of tiles at the top of each page and of **Mobile** in Settings, one per section, showing what each section is set to. Choose one to scroll to that section.
- **Common tasks** on Home opens the settings people most often look for, such as making scanning slower or faster, changing the highlight colour, adding a switch or making panels bigger.
- **Recently changed** on Home lists the last settings you changed, so you can find them again. It starts empty each time the app opens.
- **Also see** at the end of each page, and of **Mobile** in Settings, lists related settings elsewhere in the app.

![Find a setting showing the settings that match the word speed, each with where it lives and its current value.](../../../assets/screenshots/find.png)

## Keeping it up to date

Switchify PC checks for an update shortly after it starts, every six hours, and whenever you ask. Settings shows what is available, downloads it, and offers *Install and restart*. You can still check again while an update is waiting, and if a newer one has come out, Switchify PC offers that instead. To try release candidates before they are finished, or to stop getting them, choose an [update channel](/account-and-privacy/#update-channel).

On Windows, installing an update needs administrator rights. If the administrator prompt is declined, Switchify PC stays open and the update stays ready, so you can try *Install and restart* again later. After an update, Switchify PC opens again with its window showing, even if it had started hidden.

On a Mac, *Install and restart* stops switch input and closes the Bluetooth connection before quitting. Switchify PC then opens the updated app automatically.

## Practise safely

Before you rely on a switch, open the switch practice area: the setup guide's **Try it** step, or **Test switches** in **Switches**. Nothing in it clicks, types, or changes settings, so you can try presses, holds and scanning without side effects. Practice follows your Home menu's scanning: with automatic scanning the highlight moves by itself at your auto scan rate, and with manual scanning **Next** and **Previous** move it.

To stop, press **Escape**, choose **Exit practice**, or hold any switch until scanning resets. Practice also stops when Switchify PC is no longer the active window, when the phone you are testing disconnects, or after two minutes. If you are testing switches from Android, your [PC Switches](/android/switch-forwarding/) session stops when practice ends.
