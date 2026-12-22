---
title: Word prediction
description: Show up to five word suggestions above the keys or to their left. Save shortcuts for words and phrases you use often.
---

The Letters page of the scanning [keyboard](/using/keyboard/) shows up to five word suggestions. Select one to insert it and a space.

Suggestions come from [TextSlinger](https://github.com/kdv123/textslinger) word models, which are included with Switchify PC and run on your computer. They start loading when scanning starts, so suggestions are usually ready by the time you open the keyboard. If they are still loading, the slots stay empty for a moment. You can still type.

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

When there are no suggestions at all, you see five empty outlines and the scan skips them. Nothing is written across the keyboard. If suggestions stop working, a **Retry predictions** key appears on the keyboard; typing still works.

A long word shrinks a little to fit its slot. A word that is still too wide is split over two lines with a hyphen. Selecting it types the whole word. The same fitting applies to every key label on the keyboard.

Switchify PC shows the first suggestions without waiting for the model that reads earlier sentences. If you set that model to **Automatically**, it may update the list while you type. Once the scan highlights the suggestions, the words stay in place until the scan moves on.

## Earlier sentences

Switchify PC uses the smaller model by default. It also includes a larger model. To use it, open **Keyboard** in the sidebar. Under **Suggestions**, turn on **Word prediction**, then choose when the larger model helps under **Larger prediction model**:

- **Off** (the default): suggestions come from the smaller model.
- **When I ask**: a **More words** key on the keyboard asks the larger model. See [More words](#more-words).
- **Automatically**: the larger model updates the suggestions while you type.

The larger model takes account of what you have typed since you last pressed Enter, clicked or switched windows, up to the last 500 or so characters, including earlier sentences. The smaller model only looks at the last few letters of the sentence you are in.

For example, after *I'm hungry. Can I have something to*, the larger model can offer *eat*, because it reads the first sentence too.

The larger model starts to load when scanning starts. It takes a little longer than the smaller one, usually under half a minute. Until it is ready, suggestions come from the smaller model. The model stays loaded when you close the keyboard. If the computer cannot keep up with it, Switchify PC uses the smaller model instead and tries the larger one again the next day. A computer that is too slow for **Automatically** may still manage **When I ask**, because it has more time to answer. The larger model needs about 2 GB of memory, so it is not used on computers with less than 6 GB.

On a Mac, the larger model needs macOS 14 or later. On macOS 13, suggestions always come from the smaller model. On Windows on Arm, they also always come from the smaller model, because the larger one would be too slow there.

## More words

If you choose **When I ask**, the Letters page gets a **More words** key once the larger model is ready. Look for the three dots beside **More words**. The key comes after the last suggestion, at the right end of the row or at the bottom of the left column.

1. Select **More words**. The scan pauses for up to about three seconds. An hourglass replaces the suggestions and the keyboard says **Finding more words…**.
2. When new suggestions appear, look for the **More words** heading and blue keys. The scan starts on the first new word, or the last one if you scan in reverse.
3. Choose a word, select **Next words** for another set, or select **Previous words** to go back. You can go all the way back to the original suggestions.

**No more words** means you have reached the last set. You can still choose a word or go back if there was an earlier set. If the larger model becomes unavailable, you can still browse the sets you have already seen. If the search times out, select **More words** or **Next words** to try again. Typing a letter or choosing a word brings back the quick suggestions and clears the earlier sets.

The larger model needs some text to read, so the key is an empty outline until you have typed a word and a space. The outline also shows while suggestions are paused, and while you type a word that starts after a bracket, a quote or a hyphen. The scan skips it. If there is no **More words** key at all, the model is still loading or this computer cannot run it.

## Nearby keys

A press can land on the key next to the one you meant. Once you have typed two to eight letters of a word that starts after a space, a suggestion can be a word that fits the keys around the ones you pressed. After a bracket, a quote or a hyphen, suggestions only complete what you typed. On QWERTY, for example, *hrl* can offer *help*: *e* is next to *r*, and *p* is close to *l*.

Choosing a suggestion like this deletes the letters you typed and types the whole word and a space. Nothing changes until you choose it. It uses the keyboard layout you have chosen, so it works with QWERTY, Simple QWERTY and Common letters first alike. There is no separate setting: it is part of word prediction.

## What it suggests

The word model is English. It suggests words made of the letters a to z and apostrophes, such as *can't*. While you are typing a number, an accented letter or another character, the slots stay empty until you start a new word.

Suggestions come from the model alone. It does not learn from your typing. It can sometimes suggest something that is not a real word, or the word you have already typed.

## It stays on the computer

Prediction runs on your computer. The models come with Switchify PC. The text used to predict your next word stays on this computer. Saved abbreviations and their full text sync when you sign in.

Switchify PC only looks at what you type with its own keyboard. It never reads text fields, documents or other apps.

Earlier versions could learn words from your typing. Switchify PC now deletes any learned words it finds from those versions.

## Capitals

Suggestions follow Shift, Caps and the start of a sentence: the first word after a full stop is capitalised, and a word you start in capitals continues in capitals.

Words that are written with a capital come with it, such as *I*, *London* and *Monday*, even if you typed the first letter in lowercase: typing *i* can offer *I*, and *mon* can offer *Monday*. Choosing one deletes the letters you typed and types the word with its capital and a space. Nothing changes until you choose it.

## Turning it off

Open **Keyboard** in the sidebar. Under **Suggestions**, turn off **Word prediction** to hide the suggestions.
