---
title: Panels
description: Make scanning panels of your own, rearrange Home and the built-in menus, add tiles around the mouse panel's and the keyboard's keys, and open your panels from Home under My panels.
---

A panel is a page of tiles that scans like the Home menu. Choose a tile to run one action or a sequence of actions. For example, a tile can open the keyboard, copy selected text, or type a phrase and press Enter. The panel stays open until you open another panel, go **Back** or close it.

Choose the **Panels** tile at the top of the Switchify PC window to see your panels. Each one is shown as a small picture of the panel, drawn the way the scan will draw it, with its name on the bar along its top, in the light or dark panel theme you chose in Scanning settings.

Below them, **Built-in menus and panels** lists everything else that scans, one row each, under the menu that opens it, so you can see what belongs to what:

- **On Home**: the Home menu, then the mouse panel, the keyboard and the menus Home opens: Navigation, Apps and windows with Move window under it, Editing, Browser with Tabs under it, Media, Zoom, Displays and Scanning.
- **After choosing a point**: **More clicks**, the middle, triple and modified clicks offered on the page that opens after you choose a point. The mouse panel's Speed and more page opens it too, and the row says so.

![The Panels page shows the tiles in Greetings and Writing, buttons to create, import or export panels, and built-in menus grouped by where they open.](../../../assets/screenshots/panels.png)

## Share panels

Panel files can be up to 24 MiB. Use Switchify PC 1.38.0 or later to open shared panels with action icons. If you share a panel with several actions on one tile or a file larger than 8 MiB, the person opening it needs a version of Switchify PC that supports action sequences.

You can send someone a `.switchifypanel` file without sharing your settings. For example, if **Greetings** has a tile that opens **Writing**, the file includes both panels. A link to the keyboard or a built-in menu opens the one on the other computer. The file does not include your changes to built-in menus or the extra tiles around the keyboard or mouse panel.

1. Save your changes. In the editor, choose **Export panel**. To send several panels together, go to **Panels**, choose **Export panels**, tick the ones you want or choose **Select all**, then choose **Review export**.
2. Expand **Tile actions** to check exactly what you're sharing, including panels marked **Included by a link**. The file is not encrypted. Anyone with it can read your phrases and key combinations. If a link is broken, fix the tile shown in the message and try again.
3. Choose **Save as...**, pick a folder and save the file. You can now send it as an attachment.

## Import a panel file

1. Choose **Panels**, then **Import panels** and select the file. You can also open it in File Explorer or Finder. If you're editing a panel, return to **All panels** to review the file.
2. Check the pictures and expand **Tile actions** to see what the tiles do. A label can say something different from the action. Opening the file does not run any actions. Choose **Cancel** to leave your panels unchanged.
3. Leave **Update existing panels** off and choose **Import copies** to keep your saved panels. Suppose you have **Writing** and import a file containing **Greetings** and **Writing**. The imported **Greetings** opens **Writing (2)**. Import the same file again and **Greetings (2)** opens **Writing (3)**.

### Update panels you already have

If a name in the file matches one of your saved panels, you can tick **Update existing panels**. Switchify ignores capital letters when comparing names. Two unrelated panels can have the same name.

Check every panel marked **Replace saved panel**, including those added by a link. **Confirm updates** replaces their tiles and descriptions. You lose any changes you made to those panels. Links to them still work. Panels marked **Add new panel** are added to your list. To keep your own version, untick the box or choose **Cancel**.

If your saved panels change during review, check the names and choose how to import again. If you're signed in, both copies and updates can sync to your other computers.

You can have up to 32 custom panels. Updating a saved panel takes no extra space. If there isn't room, ask the sender for a smaller set or make space before trying again. If the file uses a newer format, check for a Switchify PC update. For a damaged file, ask the sender to export it again.

## Make a panel

Choose **New panel**. Switchify PC makes a starter panel with four tiles: Keyboard, Mouse, Back and Close, and opens it in the editor. Give it a name and, if you like, a description. Names must be different from each other.

To change a panel later, choose its picture in the list. **Delete panel** removes it; Switchify PC asks first. In the confirmation, **Keep editing** is focused first. Choose **Keep editing** to cancel deletion. Tab and Shift+Tab stay within the dialog.

## Edit the tiles

The editor draws the panel as it will scan. Wide pictures scroll sideways while you edit so the tiles stay large enough to choose. Choose a tile on it to change it on the right:

- **Label** is the word or two written on the tile. Keep it short so it fits.
- **Width** makes a tile two, three or four times as wide as a normal tile. The tiles in a row share the row's width between them.
- **Colour** gives the tile a colour so tiles that belong together are easy to find, for example green for greetings or red for anything to do with power. Choose Red, Orange, Yellow, Green, Blue, Purple, Pink or Grey, or **Default** for the usual tile. Each colour has a deep shade for dark panels and a pale one for light panels, so the label stays easy to read in both. The picture shows the colour as you choose it. When the scan reaches a coloured tile, the tile keeps its colour and gets a border in your scan colour with a thin line inside it.
- **Action** is what the tile does. Search the list by what you want, for example "copy", "volume" or "new tab", and choose an action. Some actions need a little more: **Press keys** asks you to press the keys on your keyboard, **Type text** asks for the text, and **Open a panel** asks which panel.

If the list of actions fails to load, choose **Retry loading actions**. Your edits stay in place.

Each tile shows an icon above its label, including tiles you saved or imported before this update. Changing the action changes the icon. Editing the label keeps the same icon. If a label needs extra lines during scanning, Switchify may hide the icon to make room for the words. A shorter label or a wider tile can help.

A dashed **+** shows each place a new tile can go: at the end of every row with room for another tile, and **Add row** under the last row. Choose one to add a tile there; the new tile is chosen, ready to change on the right. A row holds up to eight tiles and a panel up to twelve rows; once there is no room, the **+** is not shown. Beside each row are its tools: move it up or down, or remove it. Column tools sit below the picture, labelled **Column 1**, **Column 2**, and so on. With a tile chosen, the arrows move it along its row, **Row** moves it to the end of another row or a new one, and **Remove tile** takes it away. Nothing changes on the scanned panel until you choose **Save panel**; if you leave with unsaved changes, Switchify PC asks first.

While you type a name, a label, text or a search here, your switches pause so a switch on Space or a letter key types instead of running its action. **Keys** pauses them only when you reach it with the keyboard. See [Typing in other fields](/get-started/add-a-switch/#typing-in-other-fields) for how to keep them on.

If something stops the panel saving, such as a tile with no label or a link to a panel that no longer exists, a note under the buttons says what and where. Choose the note to go to that tile.

### Run several actions with one selection

For example, you can type a greeting and press Enter with one tile.

1. Choose **Type text** and enter your greeting.
2. Choose **Add action**, then **Press keys**. Select the **Keys** field and press Enter.
3. Give the tile a label such as "Send greeting" and save the panel.

Use **Action to edit** to choose a step. You can change it, move it up or down, or remove it. **Add action** puts a new step at the end. You can have up to eight actions. Each **Type text** step can contain up to 200 characters. If you enter more, shorten the text before saving. A space, tab or line break can be a step on its own.

You can combine key presses, text, clicks, scrolling and most commands. Each middle-click step clicks once. Turn off **Repeat this key** or **Hold this key** before adding another action. Scanning controls, panel changes, dictation, volume up and down, shut down and restart run on their own.

Switchify sends the actions in order and stops if one fails. It doesn't wait for an app to open or a page to load. Check where the next key press will go, especially if it sends a message.

## If the panel changes while you edit it

Another app, or settings sync from one of your other computers, can change or delete a panel while you have it open in the editor. Switchify PC checks for this when you save, delete or reset, and asks before replacing a change you have not seen. The prompt has three buttons. **Keep editing** is focused first and changes nothing.

If the panel changed:

- **Save my changes** saves your version over the newer copy.
- **Load newer copy** shows the newer copy in the editor instead. Your unsaved changes are lost.

If the panel was deleted:

- **Save it again** brings the panel back with your changes.
- **Discard changes** closes the editor and leaves the panel deleted.

If a built-in menu you are rearranging was reset to default:

- **Save my changes** saves your arrangement again.
- **Load default menu** shows the menu as it came in the editor instead. Your unsaved changes are lost.

If you chose **Delete panel** or **Reset to default** and the panel or menu changed first, the choices are **Delete anyway** or **Reset anyway**, and **Load newer copy**. If the panel was already deleted, or the menu already reset, Switchify PC does what you asked without a prompt.

If the newer copy has exactly the same tiles, name and description as the one you opened, nothing you could lose has changed, so Switchify PC goes ahead without asking.

## Try a panel

**Try it** opens the panel in the scanner straight away, as it would open from Home, so you can see and use it without leaving the editor. The Switchify PC window goes out of the way first, because the tiles act on whatever window is in front. Save first: Try it uses the panel as it was last saved, so it is off while there are unsaved changes. To come back to the editor, choose **Switchify** on Home (Back takes you there from a panel), or Switchify PC on the taskbar or in the Dock. Built-in menus, the mouse panel and the keyboard can be tried the same way. If the panel is open in the scanner when you save, it changes there and then, scanning again from the top. The mouse panel and the keyboard take new tiles the same way, unless the pointer is being moved or scrolled at that moment; then they change when the panel is next opened. A panel you delete closes, and the page it opened from is shown instead: Home, when you were trying it.

![The Greetings panel with Hello selected in the top row. The editor on the right shows the tile’s blue colour and the text it types, “Hello, how are you?”](../../../assets/screenshots/panel-editor.png)

## What a tile can do

- **Typing**: press keys such as Enter, Tab or an arrow, press a shortcut such as Ctrl and S, or type a phrase. On your own panels, choose [Prediction](/using/word-prediction/#put-one-word-on-each-tile) to show one suggested word per tile.
- **Editing**: copy, cut, paste, select all, undo, redo, save, find, and [Dictation](/using/home-menu/#dictation), which starts the computer's own dictation.
- **Apps and windows**: switch app forward or backward, app overview, show desktop, minimise, maximise or restore, close window, move the window in front to a half, a corner, the centre or the next display, and **Start**, which opens the Start menu on Windows (called **Spotlight** on a Mac, where it opens Spotlight search).
- **Browser**: back, forward, reload, tabs, address bar, zoom.
- **Media**: play or pause, next and previous track, volume, mute. **Volume up** and **Volume down** keep changing the volume until a switch stops them, as a repeating key does: the tile shows **Repeating**, with the same timing and **Stop repeating** choice.
- **Mouse**: left, double and right click, or scroll, where the pointer is. Shift-click and the other clicks in **More clicks** act there too, whether they are tiles on your panel or chosen from More clicks opened with **Open a panel**. A panel opened from the page after you choose a point acts at that point instead. These tiles act where the pointer is on any panel that holds them: your own panels, the built-in menus, and the rows and columns you add to the mouse panel and the keyboard. They do so whether or not [Move away from the pointer](/using/scanning-settings/#appearance) is on.
- **Panels and menus**: **Open a panel**, the list of your panels, **Hide panel**, Back and Close. **Open a panel** opens a list of everything a tile can open: under **Built in**, the keyboard, the mouse panel, point scanning, the Switchify window and the built-in menus such as Editing; under **My panels**, your other panels. Choose one and the tile opens it. To change it later, choose the panel's name under **Panel to open**. Searching for the name of a built-in panel or menu, for example "editing", finds **Open a panel**.
- **Scanning**: pause, reverse direction, faster or slower scanning, point scanning mode, keyboard layout, next or previous display.
- **Power**: shut down or restart the computer. A power tile acts as soon as it is chosen, so give it a row of its own or put it behind a link; open apps may still ask you to save.

![Open a panel lists built-in panels and menus above My panels. Writing is selected under My panels.](../../../assets/screenshots/panel-chooser.png)

Actions act on the window in front, as Home does. A tile that opens a panel you have since deleted says so when chosen.

### Hold a key for a game

If a game uses **W** to walk forward, make a tile called **Walk**. Choose **Press keys**, record **W** on its own, turn on **Hold this key** and save the panel.

Choose **Walk** with the game in front. Switchify presses W once and keeps it down. The tile shows **Holding** and scanning waits. Use a switch to release W and resume scanning. That switch won't run its usual action. Under **Mouse**, **Mouse pointer**, **Stop repeating**, choose whether to stop when you press the switch or when you release it.

You can hold one key at a time. Choosing **Hold this key** turns off **Repeat this key**, and vice versa. Some games ignore simulated keys.

### Repeat a key

A tile that presses an arrow, Tab, Backspace, Delete, Page Up or Page Down, on its own or with Shift or Ctrl, has a **Repeat this key** switch. Turn it on and the key keeps pressing after the tile is chosen, until you press a switch. The tile shows **Repeating** while it does. It uses the key repeat timing in **Settings**, **Input**, **More options**, and the **Stop repeating** choice under **Mouse**, **Mouse pointer**.

Your panels are saved on this computer. If you sign in to your account, they go to your other computers with your settings. Keep Switchify PC up to date on all of them. Older versions that don't support holding a key stop syncing settings until you update them.

## Rearrange the built-in menus

Home and the menus it opens, More clicks, Tabs inside Browser and Move window inside Apps and windows can all be rearranged. Choose a menu's row to open it in the same editor and move, add or remove its tiles, change their labels and colours, or give a tile a different action. The menu keeps its name. As shipped, Home's tiles share the colour of the panel they open (see [Colours](/using/home-menu/#colours)); you can change or clear them like any tile's colour. Choose **Save changes** and the next scan uses your arrangement, colours included, even if you later turn off **Colour the built-in panels**; the row then says **Rearranged**.

Three rules keep a menu usable: it must keep a tile that goes **Back** or closes it; Home must keep a tile that closes it, which ends scanning; and Home must keep **Scanning**, which holds Pause and Open Switchify. The editor says so and keeps Save off until the rule is met.

If you rearranged Home in an earlier version, it gains a row with **Displays** and **Scanning** just above its last row, because those menus are now reached from Home. Move them where you like and save.

**Reset to default** puts a menu back the way it came. Switchify PC asks first.

The Power, Shut down and Restart pages, the page of clicks that appears after you choose a point, and the mouse panel's own pages cannot be changed. More clicks, reached from that page of clicks, can.

![The Home menu editor shows four rows of tiles, with controls to add tiles, move rows or reset the menu to its default layout.](../../../assets/screenshots/builtin-menu-editor.png)

Rearranged menus are saved on this computer and, if you sign in to your account, go to your other computers with your settings.

## Add tiles around the mouse panel's and the keyboard's keys

**Mouse panel** and **Keyboard** in the On Home list are the two scanning panels with their keys. The keys cannot be changed, but you can add tiles of your own around them: a phrase you type often, a shortcut, or a link to one of your panels. Choose a panel, then **Add row**, just above the last row of keys, for a row of your own, or the **+** beside the first row of keys for a column. Give each tile a label, an action and, if you like, a colour, as on any panel. The keys are drawn faintly and cannot be chosen; your tiles sit among them where they will scan, each row and column ending in a **+** while it has room. Each row's tools are beside it and each column's tools under it. With a tile chosen, **Row** or **Column** on the right moves it to another row or column, or a new one. Choose **Save changes**; the row then says what you added.

Up to four rows fit above the last row of keys, and each row shares the panel's width between its tiles, as on your own panels. Up to two columns of up to six tiles run down the right of the keys from the top row; a column longer than the panel adds rows of its own below it, and a column is as wide as its widest tile.

On the keyboard, choose **Prediction** to [show one word on each tile](/using/word-prediction/#put-one-word-on-each-tile). Choose **Predictions** to open [all the suggested words](/using/word-prediction/#see-more-words) from your own tile. Both actions work on the Letters page with **Word prediction** on. When no words are available or you leave Letters, the tile keeps its place as a blank outline and the scan skips it. Choose **Predictions tile only** in the keyboard settings to hide the usual suggestion row or column.

The rows appear on the mouse panel's Movement page and on every keyboard page, just above the row of page buttons. Columns appear on the right and can extend below the page buttons. All of them scan like the rest: a column's tiles are the last in their rows. A tile acts as it does on your panels. On the keyboard, a tile that types waits for the text to land before scanning on, like a key. **Back** and **Close** leave the panel: from the keyboard they close it, and from the mouse panel they stop scanning, as its own Close key does. A tile that opens a menu or one of your panels from the mouse panel comes back to it with Back; from the keyboard, Back goes to Home. If a tile scrolls, middle clicks or makes one of the **More clicks** and Switchify PC cannot find the pointer, the tile does nothing: the mouse panel shows **Pointer unavailable · Try again** just above it, or below it when the panel is at the top of the display, and the keyboard shows **Pointer unavailable. Try again.** and waits for Select.

**Remove tiles** takes the panel back to its keys alone. Switchify PC asks first.

![The Keyboard editor shows Hello and My panels in an extra row above the bottom keys, with Hi and Pause in a column on the right.](../../../assets/screenshots/panel-extras-editor.png)

Added tiles are saved on this computer and, if you sign in to your account, go to your other computers with your settings.

## Panels from other apps

An AI agent or another app on the computer can build and change panels for you if you turn on **Let other apps edit my panels** in **Settings**, then **Other apps**. Panels it changes say **Changed by another app** on this page. See [Other apps and AI agents](/using/other-apps/).

## Hide a panel

To see what's behind a panel, add a **Hide panel** tile under **Panels and menus**. You can add it to Home, an editable menu, a custom panel, the keyboard or the mouse panel. End a mouse drag first.

Choose **Hide panel** to clear the screen and pause scanning. Press **Select** once to bring back the same page and highlight. That press won't choose a tile. You can also [assign Hide / show panel to a switch](/get-started/add-a-switch/) to use it without adding tiles.

If your phone connects or disconnects while a panel is hidden, the panel stays hidden. As with a panel that is showing, its highlight starts again and a pause ends. A menu or panel that uses a point you chose closes.

To have panels hide by themselves when you stop using your switches, set [Hide panels after inactivity](/using/scanning-settings/#hide-panels-after-inactivity). A panel that hides that way comes back when you press any switch. A switch set to open a panel or to **Stop scanning** does that instead.

A hidden panel can't be touched. [Choose tiles by touch](/using/scanning-settings/#choose-tiles-by-touch) works again once a switch brings the panel back.

## Open a panel

Press Select to open Home. Once you have made a panel, Home has a **My panels** item beside Scanning. Choose it to see your panels by name, then choose one to open it. The same item sits beside Close menu on the page that opens after you choose a point. From the mouse panel, choose **Home**, then **My panels**.

To have one of your panels on screen whenever scanning is ready, choose it under **Panel scanning starts on** and turn on [Keep a panel on screen](/using/scanning-settings/#keep-a-panel-on-screen). The panel needs a **Back** or **Home** tile.

On a panel, **Back** returns to the list, and from the list Back returns to the page you came from: Home or the point's page. **Close** ends scanning, as Close menu does on Home.

A panel with no **Back**, **Home** or **Close** tile would leave someone with only a Select switch no way off it. Switchify PC adds a **Back** tile to it while scanning, in a row of its own at the bottom, and the editor says so.

If a tile opens a panel you have since deleted, a short message says the panel no longer exists and the current panel stays open. If a tile scrolls, middle clicks or makes one of the **More clicks** and Switchify PC cannot find the pointer, the tile does nothing and the message says **Pointer unavailable. Try again.** The panel waits while a message shows. Press Select to clear it, and the scan carries on from the same tile.
