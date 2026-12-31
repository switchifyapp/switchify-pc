---
title: Pair your device
description: Connect Switchify on Android to Switchify PC over Bluetooth by comparing a six-digit code.
---

If you use Switchify on an Android phone or tablet, you can pair it with Switchify PC. Then you can control the computer from the phone with [PC control](/android/pc-control/), or send the switches connected to the phone to the computer with [PC Switches](/android/switch-forwarding/).

Pairing is optional. Switchify PC works on its own with switches connected to the computer.

You can pair while the setup guide is open: at **How will you connect?**, choose **Switchify on my Android phone or tablet**. Or pair at any time from **Settings**, under **Mobile**.


## What you need

- Switchify PC running on the computer, with Bluetooth on.
- Switchify on an Android 10 or later device with Bluetooth Low Energy. Get it from [Google Play](https://play.google.com/store/apps/details?id=com.enaboapps.switchify).

## Pair

1. On the Android device, open PC control in Switchify, choose **Find nearby PCs**, and pick this computer.
2. Both apps show a six-digit code. Compare them.
3. On the computer, choose **Accept** only if the codes match. If they differ, or you did not ask to pair, choose **Reject**.

   A pairing request expires after 2 minutes if nobody answers it. If the same phone asks again, the new request replaces the old one.

   ![A pairing request on the computer from a phone called Pixel 8, showing the six-digit verification code with Reject and Accept buttons.](../../../assets/screenshots/pairing-request.png)

The computer now trusts that device. Switchify PC lists paired devices in **Settings** > **Mobile** > **Paired devices**, where you can **Forget** one at any time.

If both apps are signed in to the same Switchify account, Switchify PC can approve pairing automatically. Turn this on or off in **Settings**, **Account and licence**.

## While a phone is connected

Home, **Settings** > **Mobile** and the tray or menu bar show that a phone is connected. They show **Bluetooth device** until the phone tells the computer its name, then the phone's name. This works the same on Windows and Mac.

If a command from the phone fails, for example a click the computer could not make, the error is listed under **Recent errors** in Help on both Windows and Mac. Switchify PC never records what you type from the phone.

Connecting a phone pauses local scanning on the computer. Home, the keyboard, the mouse panel and your own panels stay on screen when you connect, stop PC Switches or disconnect. The highlight disappears while scanning is off. Point scanning stops. Menus and panels that use a point you chose close too. Once the phone disconnects, you can continue with local switches. If the phone is your only switch source, reconnect it and start PC Switches again.

If you stop partway through a word, suggestions for that word can return when scanning resumes. Stay in the same text field. If you use the phone to click or type directly, Switchify clears the text used for suggestions.

The keyboard stays on the same page. When you disconnect, Switchify releases held keys and mouse buttons, clears manual modifiers such as Shift and cancels pending selections.

To clear a panel while scanning is off, choose **Pause listening** in the tray or menu bar. If listening is already paused, choose **Resume listening** first, then **Pause listening**. Choose **Resume listening** when you want to use local switches again. If you turn on [Shrink panels after inactivity](/using/scanning-settings/#shrink-panels-after-inactivity), the panel also shrinks to a small icon by itself after the time you chose.

The computer's Escape key is an emergency stop only while the phone's switches are running the computer's scanning (see [Remote scanning](/android/pc-control/#remote-scanning)). At other times, to stop the phone controlling the computer, choose **Disconnect** on Home or in **Settings** > **Mobile**, **Disconnect devices** in the tray or menu bar, or disconnect from the phone.

Commands between the apps travel only over Bluetooth, never over the internet.
