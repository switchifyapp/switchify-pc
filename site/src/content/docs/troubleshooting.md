---
title: Troubleshooting
description: The switch is not recognised, input access on a Mac, Bluetooth, and where to get help.
---

Switchify PC's Help page has **Setup** and **Fix a problem** sections with the same checks as below, a **Feedback** section for sending us a message, plus illustrated guides for connecting a switch, learning a key, assigning Select, grid and line scanning, press-hold-release, macOS access, pairing and startup. It also links to this guide.

## Nothing happens when I press the switch

- Check the mode on your switch interface. Mouse-click modes cannot be learned; choose a keyboard or gamepad mode.
- In gamepad mode only buttons 1 to 8 are learned. If the interface is set to a higher button, a stick or a direction, choose a lower button or the keyboard mode.
- Make sure you have added the switch in Settings and it has an action. Automatic scanning needs Select; manual scanning also needs Next and Previous.
- If one part, such as the keyboard, is set to manual scanning and this computer has no Next and Previous switches, its switches cannot scan any part. When this computer has a Select switch and nothing else stops scanning, Home and the Scanning page say which parts are set to manual. See [Movement](/using/scanning-settings/#movement).
- If your interface can be programmed, set it to F13 or higher (F13 to F20 on a Mac). F12 is reserved on Windows.
- On a school or work computer, security settings can block the switch. See [School and work computers](/get-started/managed-computers/).
- On Windows, if a switch was unplugged while held, plug it back in (or use the same key on another keyboard), then press and release it once. That press clears the stuck state and does nothing else; press Select to start again.

## Home says Starting switch capture

On Windows, Switchify PC starts a separate switch listener when it opens, after the computer wakes, and when the screen comes back on. Windows can take several seconds to start it. Meanwhile Home shows **Starting switch capture...** and you can keep using the window. Home changes to **Ready** once the listener is running. Your switches do nothing until then.

If the listener cannot start, Home briefly says why and Switchify PC tries again. If Home never reaches **Ready**, restart Switchify PC. If that does not help, see [Get help](#get-help).

## Scanning stopped by itself

Holding any switch for about 4 seconds is the emergency stop; so is Escape. Press Select to start again. The scan also resets after three passes without a selection, and when the display or the window in front changes during a point scan.

When the computer goes to sleep, Switchify PC releases the switch keys and shows **Switches paused while the computer sleeps**. On Windows, it replaces the switch listener after wake and when the screen comes back on after being off. This also covers Modern Standby computers that use different wake notifications. Scanning starts again on its own within a few seconds; release your switches, then press and release Select to begin. If Bluetooth recovery failed while the computer woke unattended, Switchify PC tries again when you return. Sleep also ends a session forwarded from your phone; start forwarding again once the computer is awake. If switches still do not respond, restart Switchify PC and report the problem, including whether the computer was asleep or hibernating and whether the screen had turned back on.

On Windows, a UAC prompt ("Do you want to allow this app to make changes?"), the lock screen and Ctrl+Alt+Del take over the screen. Switchify PC may not hear your switches while one of them is showing. If no switch was held while it was showing, Switchify PC leaves your switches as they were. If a switch was held, Switchify PC cannot tell when you let go, so it pauses your switches and, when the screen comes back, replaces the switch listener as it does after sleep. Scanning then starts again on its own within a few seconds; release your switches, then press and release Select to begin. If you were adding a switch at the time, the editor may show **Switches paused because a Windows prompt or the lock screen took over the screen while a switch was held**; choose the key again once the screen is back. Switchify PC checks twice a second, so it can miss a prompt that closes straight away. If a switch does nothing afterwards, press and release it once more.

If Home shows **Listening paused** under **Switches on this computer**, choose **Resume listening** on Home, in the tray or in the menu bar. If you set a timer, Home also shows when listening will resume on its own.

## My switch key no longer types in other apps

That is expected while a Select switch is saved: Switchify PC takes the key everywhere. Choose **Pause listening** in the tray or menu bar to use it as a normal key for a while, then **Resume listening** when you are done. See [Use the switch key as a normal key](/get-started/add-a-switch/#use-the-switch-key-as-a-normal-key).

## Input access on a Mac

Choose **Open Accessibility Settings** in Switchify PC. In System Settings, open Privacy & Security, then Accessibility, and turn on Switchify PC. Return to the app and it checks again. Help and the setup guide keep the next part behind **Still not working?**: if the row is already on but access is still required, remove the row, go back to Switchify PC, reopen Accessibility Settings, and turn on the newly added entry.

## Pairing storage messages

Switchify PC keeps pairing tokens in the Windows credential store or the macOS Keychain. Two messages can appear if that store cannot be used:

- **Pairing storage could not be read**: Switchify PC could not open the credential store or Keychain, so paired phones are not listed or trusted until it can. Your pairings have not been deleted. Restart Switchify PC, or the computer, and the list returns once the store can be read. If the message stays, see [Get help](#get-help).
- **Pair your mobile device again once to finish the secure-storage upgrade**: a pairing saved by an older version no longer has a saved token that Switchify PC can read, so it has been removed. That phone is no longer paired. Pair it once more and it is stored securely.

## Bluetooth

The Fix a problem section of Help shows the Bluetooth state and recent changes, and lets you disconnect all devices. Only one app can advertise the Switchify Bluetooth service at a time.

If it says **Another Switchify PC is running**, another copy already has Bluetooth. On Windows this can be a copy running in another account that is still signed in, for example behind the lock screen or after switching user. Sign in to that account and quit Switchify PC there, or sign that account out. Then quit Switchify PC from the system tray in this account and start it again; closing its window is not enough.

## Get help

To tell us about a problem or an idea from inside the app, open Help and choose **Send feedback** in the Feedback section. Pick a type (bug report, feature request, suggestion or other), write your message, and add your email if you would like a reply. Sending feedback needs anonymous diagnostics to be on. If they are off, the form has a **Share diagnostics** button. See [Feedback](/account-and-privacy/#feedback) for what is sent.

You can also email [info@theswitchify.app](mailto:info@theswitchify.app). Attach the diagnostics export from the Fix a problem section of Help if it helps; it contains no typed text, device names or paths. Bugs and ideas are welcome on [GitHub](https://github.com/switchifyapp/switchify-pc/issues).
