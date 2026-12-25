---
title: Account, updates and privacy
description: Optional sign-in that carries your settings between computers, automatic updates, opt-in diagnostics, and what never leaves the computer.
---

## Running in the background

Switchify PC lives in the system tray on Windows or the menu bar on a Mac, with live connection status. From there you can show the window, open Settings, disconnect devices, pause listening for switch keys, or quit. **Start with system** launches it quietly when you sign in.

Look for the Switchify mark there: two dots joined by a curve, in one colour. It is light on a dark taskbar or menu bar and dark on a light one. With a Windows contrast theme it takes the theme's text colour.

**Pause listening** hands your switch keys back to other apps until the timer ends, you choose **Resume listening** or you restart Switchify PC. See [Use the switch key as a normal key](/get-started/add-a-switch/#use-the-switch-key-as-a-normal-key).

## Text size

**Text size**, in **Settings**, then **General**, makes the text and controls in the Switchify PC window bigger or smaller. Choose **Match system**, or a size from **100%** to **200%**.

- **Match system** is the starting choice. On Windows it follows **Text size** in Windows Settings, under **Accessibility**, and changes when you change that. On a Mac, Switchify PC can’t follow a system text size, so Match system uses 100%.
- A size you choose stays the same whatever Windows is set to.

Text size covers the Switchify PC window only. To make the keyboard, the mouse panel and the other scan panels bigger, use **Panel size** in [Scanning settings](/using/scanning-settings/#appearance). Text size stays on this computer and does not sync.

## Account

Signing in is optional. Open **Account** at the bottom of the sidebar. If you already use Switchify on another computer or on Android, use the same email address.

- Choose **Sign in with Google**. Pick your account in your usual browser, then return to Switchify PC to check the email shown. If you close the browser or change your mind, choose **Cancel sign-in** in Switchify PC. The request expires after five minutes.
- To use email instead, enter your address, choose **Email me a code** and enter the code you receive. Your switches pause while you type in these boxes. See [Typing in other fields](/get-started/add-a-switch/#typing-in-other-fields).

**What syncs between your computers**

- Pointer, repeat, dwell and cursor settings
- Your switches and what they do, if **Sync switches** is on
- Scanning preferences and keyboard layout
- Saved [abbreviations](/using/word-prediction/#save-an-abbreviation) and their full text
- Your [panels](/using/panels/), including rearranged built-in menus and tiles around the mouse panel and keyboard

**What never syncs:** paired devices and their pairing tokens, the **Approve phones on this account automatically** setting, the **Sync switches** setting, the **Let other apps edit my panels** setting, your diagnostics choice, setup progress, text size, update channel and start with system.

If sync asks you to open **Manage abbreviations**, choose **Keyboard**, then **Suggestions**, then **Manage abbreviations**. Switchify PC sets the damaged list aside. Sync can then resume and restore saved shortcuts from your account.

### Keep switches on one computer

Each computer can have its own switch interface. If this computer uses a different one from your other computers, turn off **Sync switches** in the Settings sync card. This computer then keeps its own switches, their keys and timing. It doesn't send them to your account, and switches from your other computers don't replace them. Everything else keeps syncing.

**Sync switches** is on until you turn it off, and the choice applies only to this computer. If you turn it back on and this computer's switches differ from your account's, one set replaces the other. Usually this computer's switches go to your account and to your other computers that sync switches. If the account's switches changed since this computer last synced, the account's switches replace this computer's instead.

Changes upload a few seconds after they settle. If two computers change the same thing, the account's copy wins, but an edit is never lost to a deletion. The first sync on a computer whose settings differ asks which to keep. Some updates change how settings are saved. After a computer with one of those updates saves a change to your account, computers on your account running an older version ask you to update Switchify PC before they sync again.

Choose **Account** in the sidebar, or open **Settings**, then **Account and licence**, for signing in and settings sync. When you are signed in, the sidebar shows your email under Account. The Settings sync card lists **Settings**, **Panels** and **Abbreviations**. It also lists **Switches** when **Sync switches** is on. The full lists are above. Under **Remove account** at the end of the Account section, **Delete account…** deletes the account and its saved settings from every device after you confirm.

## Updates

Switchify PC checks for an update shortly after it starts, every six hours, and on demand. Open **Settings**, then **Updates** to check what is available, download it with progress you can cancel, and choose *Install and restart*. An update notice opens Updates directly. Download progress continues when you open another category.

*Check for updates* stays available while an update is waiting to download or install. If a newer version has come out since, Switchify PC drops the older download and offers the newer one. If the version you downloaded is still the latest, or the check cannot reach the update server, it stays ready to install.

### Update channel

**Update channel**, under **Settings**, then **Updates**, chooses which releases this computer is offered:

- **Stable** offers finished releases only, such as 1.0.0.
- **Pre-release** also offers release candidates, such as 1.0.0-rc.32. They have the newest changes before everyone else, and may have problems.

Until you choose, the channel matches the version you installed: a release candidate is on Pre-release, and a stable release is on Stable. A stable release is offered on both channels, so Pre-release moves on to the next stable release when it comes out.

Changing the channel checks for updates straight away, or as soon as a download in progress finishes. If you switch to Stable, a release candidate that was waiting to download or install is dropped, and one still downloading stops. Switching to Stable never goes back to an older version: you stay on the release candidate you have until a newer stable release comes out.

The update channel stays on this computer and does not sync. Builds without updates, such as one you built yourself, don't show it.

## Version and licence

The **About** section of Settings shows which version of Switchify PC you have. It also links to the source code, the [licence and credits](/licence/) and this guide.

## Licence checks

Paid activation is independent of your optional Switchify account. First
activation needs an internet connection. The app checks at launch and daily
while running, and retries failed checks after 15 minutes. Each successful
check grants up to 30 days offline. You can also choose **Check licence now**.

These requests send the purchase key at activation, licence ID, a random
installation ID, an installation public key, request time and a random request
identifier. They do not send typed text, pairing tokens or your account email.
The installation private key stays in the OS credential store. The server stores
activation and transfer records separately from app accounts; deleting an
account does not erase the purchase or free its active computer.

The service uses short-lived hashed network hints for abuse limits. Function
logs contain outcome categories, never purchase keys, signatures or request
bodies. Network infrastructure may process the connection address as part of
serving the request. See the [licence page](/licence/) for offline limits,
transfers and refunds.

## Diagnostics

**Anonymous diagnostics are off until you turn them on.** The setup guide asks you to choose **Share diagnostics** or **Don't share**. If you skipped that, the **Privacy** section of Settings shows the same two buttons until you choose. Once you have chosen, the Privacy section shows a single **Share anonymous diagnostic data** switch so you can change your mind at any time.

When sharing is on, Switchify PC sends reports to [Sentry](https://sentry.io), a service for tracking app problems:

- a note each time the app starts, with its version
- error messages from the app, with anything that looks like a file path, password or key removed
- a report if a part of Switchify PC stops with an internal error, giving only the kind of error and the source file and line where it happened

Each report carries a random number made for this installation, not your name, account or computer name. Reports never include typed text, device names or file paths. Turning sharing off deletes the random number and any reports still waiting to be sent.

### Feedback

**Send feedback** in the Feedback section of Help sends a message from you to us. Like Switchify on Android, it works only while anonymous diagnostics are on. When you choose **Send feedback** in the form, Switchify PC sends to Sentry:

- the type you picked and the message you wrote
- your email, only if you typed one, so we can reply
- the app version, whether you use Windows or a Mac, and the same random number as diagnostics reports

Your feedback is sent once. Switchify PC does not save your message or email on the computer or add them to diagnostics reports. If it cannot be sent, the form says so and keeps what you wrote so you can try again.

Turning diagnostics on from the feedback form turns on the anonymous error reports above too. You can turn them off again in the **Privacy** section of Settings.

### Diagnostics export

Separately, you can **export** a local diagnostics file of up to 500 recent sanitised events at any time, for example to attach to a support email. Nothing is sent unless you send it.

## What stays on the computer

- The text used for word prediction stays on your computer. Switchify PC never logs what you type. When you sign in, saved abbreviations and their full text sync to your account. If you send feedback, Switchify PC sends your message and any email address you include.
- Pairing tokens, stored in the Windows credential store or the macOS Keychain.

Commands from a paired phone travel only over Bluetooth.

The full privacy policy is at [www.theswitchify.app/privacy](https://www.theswitchify.app/privacy#pc-control). Questions: [info@theswitchify.app](mailto:info@theswitchify.app).
