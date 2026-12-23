---
title: Word prediction
description: Show up to five word suggestions above the keys or to their left. Save shortcuts for words and phrases you use often.
---

The Letters page of the scanning [keyboard](/using/keyboard/) shows up to five word suggestions. Select one to insert it and a space.

Suggestions come from the [TextSlinger](https://github.com/kdv123/textslinger) word model, which is included with Switchify PC and runs on your computer. It starts loading when scanning starts, so it is usually ready by the time you open the keyboard. If it is still loading, the slots stay empty for a moment. You can still type.

The suggestion is typed one character at a time, with a very short gap between characters. This gives slower apps, such as Notepad, time to keep up. A normal word still appears almost at once.

## Save an abbreviation

For a phrase you type often, open **Keyboard**, choose **Suggestions** and turn on **Word prediction**. Select **Manage abbreviations**, then **Add abbreviation**. Enter a shortcut such as `brb` and the full text, such as **Be right back!** Select **Save**.

Type the whole shortcut on the scanning keyboard. Select the first suggestion to replace the shortcut with your saved text and a space. You can also keep typing. The shortcut matches capitals and lowercase letters. Your full text keeps the capitals and punctuation you saved.

You can save up to 256 abbreviations. Use 1 to 32 letters (A-Z) or digits for the shortcut. The full text can be one line of up to 63 characters. A long phrase may only partly fit on the key.

Select a saved abbreviation to change its shortcut or text, or choose **Delete** and confirm. **Reload list** shows changes made on another computer or through the [command line](/using/other-apps/#abbreviations).

When you [sign in](/account-and-privacy/#account), Switchify PC syncs your shortcuts and their full text to your other computers. This includes deletions. If two computers change the same shortcut, the account's text wins. An edit takes priority over a deletion. Turning off **Sync switches** leaves abbreviation sync on. If **Let other apps edit my panels** is on, other apps can read and change them.

## Choose where suggestions appear

Open **Keyboard** in the sidebar and choose **Suggestions**. Under **Prediction position**, choose **Above the keys** (the default) or **Left of the keys**. With row scanning, suggestions above the keys form their own row. On the left, each suggestion scans with the keys beside it.

To choose a suggestion on the left, select its row. If you use **Rows, groups, then items** and the row splits into groups, select the leftmost group next. In forward scanning, the suggestion comes first. If the slot is empty, the scan starts on the first key.

## Choosing a word

Close the keyboard and reopen it in the same place to carry on with the word or sentence you were typing. Press **Enter** to start fresh. Stopping scanning also clears the text used for suggestions.

Before you type anything, the keyboard offers words that often begin a sentence, such as *I*, *the* and *you*, so you can start with one. They come back after a full stop, with a capital, and after Enter. If you click somewhere or switch windows, Switchify PC cannot tell what is next to the cursor, so they wait until you type. Switchify PC cannot see text that was already there: if the cursor is right after a word when the keyboard opens, or after Enter in a box that keeps its text, a word you choose joins onto it, so type a space first. Once you type a letter, suggestions follow what you type, and continue after a space as suggestions for the next word. Most complete the word you are typing, so they start with the letters you have typed so far.

## When suggestions pause

Ctrl, Alt and the Windows key pause suggestions. On a Mac, these keys are Control, Option and Command. Turn off the last of these keys to see suggestions again. If you haven't used a shortcut, you can carry on with the same word. Shift and Caps change the capitals without pausing suggestions.

After a shortcut such as Ctrl+V, Switchify PC forgets the earlier text. If you were between words, it offers first words again. Check where the cursor is before choosing one. If the shortcut pasted text without a space at the end, type a space first.

If you used a shortcut partway through a word, moved with the arrow keys or chose Dictation, type a space or punctuation to start suggestions again. You can also press Enter or Tab to start fresh.

When you return to Letters from another keyboard page or finish moving the keyboard, suggestions refresh automatically.

## Empty slots and updates

A slot with no suggestion shows a faint dashed outline instead of a word. The outline keeps the slot's place, so the other suggestions stay where they were, and the scan skips it.

When there are no suggestions at all, you see five empty outlines and the scan skips them. Nothing is written across the keyboard. If suggestions stop working, a **Retry predictions** key appears on the keyboard; typing still works. If Switchify PC briefly cannot check for clicks and keys from outside its keyboard, the slots stay empty and it keeps trying. You do not need to close the keyboard. If you were partway through a word, suggestions start again after a space or punctuation.

A long word shrinks a little to fit its slot. A word that is still too wide is split over two lines with a hyphen. Selecting it types the whole word. The same fitting applies to every key label on the keyboard.

The words stay the same until you type or choose something. Suggestions look at the sentence you are in, not the ones before it.

## Nearby keys

A press can land on the key next to the one you meant. Once you have typed two to eight letters of a word that starts after a space, a suggestion can be a word that fits the keys around the ones you pressed. After a bracket, a quote or a hyphen, suggestions only complete what you typed. On QWERTY, for example, *hrl* can offer *help*: *e* is next to *r*, and *p* is close to *l*.

Choosing a suggestion like this deletes the letters you typed and types the whole word and a space. Nothing changes until you choose it. It uses the keyboard layout you have chosen, so it works with QWERTY, Simple QWERTY and Common letters first alike. There is no separate setting: it is part of word prediction.

## What it suggests

The word model is English. It suggests words made of the letters a to z and apostrophes, such as *can't*. While you are typing a number, an accented letter or another character, the slots stay empty until you start a new word.

Suggestions come from the model alone. It does not learn from your typing. It can sometimes suggest something that is not a real word, or the word you have already typed.

## It stays on the computer

Prediction runs on your computer. The model comes with Switchify PC. The text used to predict your next word stays on this computer. Saved abbreviations and their full text sync when you sign in.

Switchify PC only looks at what you type with its own keyboard. It never reads text fields, documents or other apps.

Earlier versions could learn words from your typing. Switchify PC now deletes any learned words it finds from those versions.

## Capitals

Suggestions follow Shift, Caps and the start of a sentence: the first word after a full stop is capitalised, and a word you start in capitals continues in capitals.

Words that are written with a capital come with it, such as *I*, *London* and *Monday*, even if you typed the first letter in lowercase: typing *i* can offer *I*, and *mon* can offer *Monday*. Choosing one deletes the letters you typed and types the word with its capital and a space. Nothing changes until you choose it.

## Turning it off

Open **Keyboard** in the sidebar. Under **Suggestions**, turn off **Word prediction** to hide the suggestions.
