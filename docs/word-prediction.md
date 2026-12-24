# Word prediction

Word prediction is enabled by default in Scanning settings. On Letters, the keyboard shows five to eight suggestions above the keys, five on the left or a single Predictions tile. The scan skips empty slots. More follows the last slot in the row or sits beneath the fifth slot on the left. It opens a grid of the remaining words. A Predictions tile opens the full list and can be placed in an added row or column. Both views reuse the current batch and keep the original suggestion indices. Back returns without inserting a word. When the batch changes, the grid closes.

Settings schema 40 adds the tile position and the Predictions action. A local panel file needs version 5 only when it contains that action. Older builds set aside panel files they cannot read as `panels.json.bad`.

Acceptance appends the missing suffix and a space without selecting text or using the clipboard. It deletes nothing, except in the bounded cases described in [retyping the prefix](#retyping-the-prefix): a [nearby-key correction](#nearby-keys), and restoring a capital the word has, as “i” becomes “I”. Shift and Caps affect completion casing; Ctrl, Alt/Option and Windows/Command suppress suggestions.

Predictions use only a temporary buffer of successful Switchify keyboard input, starting with the first letter. Existing text, pasted text and hardware keyboard typing are never read into it. Switchify does not inspect fields, selections, passwords or caret positions. Suggestions may therefore appear anywhere the keyboard is open, including password fields or applications without a text field. The buffer records successful input injection; it cannot verify what an application actually accepted.

The buffer holds at most 512 characters, retaining complete Unicode graphemes at its leading boundary. It tracks ordinary characters, spaces, Backspace and accepted completions across keyboard pages and top/bottom docking. Navigation, Delete, Enter, Tab, shortcuts, failed input, external typing/clicks/scrolling and foreground changes clear context. Unless suggestions are then held, as below, they start afresh at once with first words. Ending scanning, disconnecting and exiting also discard it, by killing the process that held it. The keyboard remains open across foreground changes, resets modifiers and suggestions, and sends subsequent input to the new foreground application.

When context is cleared inside a word and the caret has not moved away, the letters that finish that word would be completed as if they began a new one: after “hel”, a further “l” could be completed to “like” and leave “hellike”. Suggestions are therefore held until a space, punctuation or other character that ends the word has been typed, and resume with the next word. The badge reads “Suggestions resume next word” meanwhile.

| Context is cleared by | Suggestions are held |
|---|---|
| A key that failed to type, a failed acceptance, Retry predictions, or a worker replaced after a missed deadline | When a word is in progress |
| A shortcut | When a word is in progress |
| An arrow key, Home, End, Page Up, Page Down, Delete or another key that is not typed text | Always, because the caret is then in text Switchify never saw and is taken to be inside a word |
| Backspace that deletes text the worker does not have, such as text that was there before the keyboard opened | When the character before the caret is part of a word or is unknown |
| Enter or Tab | Never; a new line or field begins |
| The activity observer coming back after text was typed | When a word is in progress |
| A foreground change, or keyboard and mouse activity from outside Switchify | Never; typing continues somewhere else. These also end a hold |

Backspace releases a hold once it has deleted back to a space or punctuation Switchify typed. A hold costs at most the suggestions for one word; it never changes what is typed. To know whether a word is in progress, the main process remembers for each character Switchify typed only whether it was part of a word, never the character, for at most 512 characters. While the activity observer is not running, outside activity cannot be seen and does not end a hold, and neither does the observer starting again. Changing the switch key assignments counts as outside activity.

Only the main process watches for outside input and foreground changes. A passive observer there records only an activity counter, never external text or what the input was. When the counter or the foreground window has changed since it was last seen, the main process clears the shown suggestions and tells the worker to start afresh. The worker watches nothing: it holds the text it is sent and predicts from it. While the observer is not running, clicks and keys from outside cannot be noticed, so suggestions carry on from the text typed so far, but none may delete letters; foreground changes are still noticed. When it comes back, text typed before then is lost context, because the caret may have moved from it. Changes within an application that produce no observed input cannot be detected without inspecting its fields.

## TextSlinger

Suggestions come from the n-gram model in [TextSlinger](https://github.com/kdv123/textslinger), run by the bundled runtime described in [the bundled TextSlinger runtime](textslinger-runtime.md). The worker starts the runtime's Python with `resources/textslinger/bridge.py` and asks it for up to 20 completions of the word being typed, given the text before it. The bundled model is mixed case (see [capitals](#capitals)). Only English letters and apostrophes are completed: a prefix with digits, accents or other characters, and a non-space tail with no prefix, return no suggestions without stopping the model. The worker keeps only replies of ASCII letters and apostrophes that complete the typed prefix, compared without regard to case, or, for a [nearby-key correction](#nearby-keys), any such words. A suggestion whose accepted text would exceed the 64 characters the executor types is not offered.

The model does not learn or suggest phrases. It can suggest non-words, or the word already typed, in which case accepting adds only a space. Earlier versions could learn from typing into `prediction/personal.sqlite` in this computer's app data. Switchify deletes that file and its journals when it starts. The removed options (`enhancedWordPrediction`, `nearbyKeyPredictions`, `abbreviationPredictions`) are ignored in a local settings file and no longer written. Synced settings moved to schema version 13 without them. Version 12 documents read with them dropped, and older versions ask to be updated rather than overwrite a version 13 document. `largerPredictionModel`, which chose when a second, neural model suggested words, went the same way in schema version 39.

The bridge narrows TextSlinger's search to a `beam_best` of 4 and 20 active hypotheses, so the 352 MB model answers in tens of milliseconds. TextSlinger's defaults, 8 and 100, take several times as long for almost the same words.

### Capitals

The runtime's model is TextSlinger's mixed-case 12-gram model, whose alphabet (in `manifest.json`) is letters in both cases, the apostrophe and space. The bridge sees capitals in the alphabet and then keeps the context's case, asks for words in both cases with `predict_lower=False`, and returns words with their capitals, such as I, London and Monday. A runtime whose model has no capitals is used as before: lowercase context and lowercase words.

- **No sentence starts from the model.** The model reads an empty context as the start of a sentence and would capitalise "The" or "We". The keyboard alone decides sentence starts (see [casing](#casing)), so the bridge gives an empty context as a single space, the middle of a sentence.
- **First words with nothing typed.** With no prefix and nothing but spaces before it in the sentence, the bridge takes the words that begin a sentence from the empty context, and gives each the case it takes mid-sentence: a word is lowercased when its lowercase form ranks above its capitalised form among the model's 100 likeliest mid-sentence words. So "The" is offered as "the", while "I" and "I'm" stay. The keyboard's sentence start then capitalises them as usual. The two lookups take under 0.1 s. An empty worker buffer asks for first words only while it is `fresh`. It starts fresh when the keyboard opens. The main process sends `End`, which clears the buffer and starts fresh, after Enter or Tab, outside input, a move to another window, a shortcut between words, and when a word boundary releases a hold. It does the same when the context is lost with the caret between words, as after a failed key, Retry or a replaced worker. While suggestions are held inside a word it sends `Reset` instead, which clears the buffer and offers nothing. Deleting back to a fresh start brings first words back. A fresh start is an assumption: the worker never sees text that was there before the keyboard opened, text around a new caret position, text pasted by a shortcut, or text that stays after Enter in a single-line field, so a first word chosen straight after such text joins it. The user docs say so. After a full stop and a space the buffer is not empty, and first words come from that context.
- **A lowercase letter can begin a capitalised word.** For a prefix of one to eight letters typed after a space or at the start, each typed letter goes to TextSlinger's input channel as that letter plus the same letter in the other case, at a likelihood of 0.2. So "i" offers "I" and "mon" offers "Monday". With [nearby keys](#nearby-keys) each nearby key is offered in both cases the same way. The search shares the nearby-key search's budget and falls back to completing the prefix as typed. Without nearby keys only a change of case is wanted, so of the channel's words only those that continue the prefix are kept, topped up from plain completion when they leave slots empty.
- **One slot per word.** The bridge asks for ten words and merges case variants, keeping the first: "money" and "Money" take one slot. The worker also shows a label once, so casing cannot show the same word twice.
- **Prefixes of more than eight letters, and words straight after "(", a quote, a hyphen or other text with no space,** are completed in the case they were typed. A word after a full stop and a space goes through the search as usual.

### Nearby keys

A press can land on a key next to the one meant, so a suggestion may replace the typed prefix instead of completing it: on QWERTY, "hrl" can give "help". It is always on with word prediction; there is no setting and nothing synced changes.

Each query carries the keyboard's layout (`Request::Query::layout`). The worker works out, once per layout, where each letter key on that layout's Letters page sits (`prediction/nearby.rs`): the key's centre in horizontal key pitches from the top left of the letters. The positions come from the layout's default panel, not the person's customised one: extra tiles can stretch the keys a little, which shifts letters slightly but keeps their neighbours. A layout change makes the next query predict afresh, and the parent counts it with Shift and Caps, so a suggestion chosen for the old layout is not inserted.

The bridge request then has a `keys` list of `[letter, x, y]`. Keys are sent only for a prefix that can be replaced: two to eight ASCII letters. The bridge uses them only when every letter of the prefix is on a key and the word starts after a space or at the start of the buffer; otherwise, and for a shorter or longer prefix, it completes as usual. TextSlinger reads everything after the last space as part of the word, so after "(" or a quote its words would carry that character. The search slows as the prefix grows: with the mixed-case model, about 0.4 seconds for eight letters on a fast PC. It runs in a TextSlinger cancellation scope with a 0.6-second budget; past it, the bridge completes the prefix instead, so a slow computer still answers well inside the 1.2-second reply deadline and the model is not restarted. Each typed letter becomes a TextSlinger `InputEvent` whose alternatives are the keys within 1.5 pitches, with a Gaussian log-likelihood of spread 0.3 pitches, and the text before the word is the left context. The channel allows a 0.5% chance of an extra or a missing press. The spread is tight enough that correctly typed words keep their top suggestion; a test checks this against the bundled model for a few fixed phrases.

With keys, a reply may hold any word of letters and apostrophes. A word that completes the prefix is handled as usual. Any other word replaces the prefix: accepting deletes the prefix, one Backspace per letter, and types the whole word and a space. A capital typed at a position stays, as do the word's own capitals, a word written in capitals stays in capitals, and letters past the prefix follow Caps and Shift locked. A prefix with an apostrophe, a digit or any other character is never replaced.

## Casing

The label on a suggestion always reads as the text will after it is accepted. Casing is decided in three steps.

**1. The word itself.** The model suggests words with their own capitals, such as I, London and Monday, and a lowercase letter can begin one: “i” offers “I”. It never capitalises a word because a sentence starts; step 3 does that.

**2. The letters already typed.** A capital the person typed is kept. A typed prefix of two or more letters, all capitals, is a word being written in capitals, and is completed in capitals whatever the modifiers say. Where the word has a capital and a lowercase letter was typed, accepting restores the capital by retyping the prefix, described below.

**3. The modifiers, for letters not yet typed.** Caps, or Shift locked, uppercases the rest of the word, and together they cancel as they do on typed letters. Before any letter of the word is typed, Shift once changes only the first letter, the way it would change the next typed letter, so under Caps it gives a lowercase first letter. A sentence start capitalises the first letter without any modifier. After typed letters, a pending Shift once is left for the next letter and does not touch the completion.

The keyboard alone decides what a sentence start is: a full stop, exclamation or question mark it typed, not yet followed by a letter and not cancelled by pressing Shift. Punctuation the worker merely sees in its buffer, or the bare start of that buffer after a reset, does not capitalise anything, so a suggestion never disagrees with the keyboard's own automatic Shift. At the true start of a document the keyboard has no such signal, so the first word is not capitalised automatically; Shift once capitalises it.

For the word “water”:

| Typed | Shift | Caps | Sentence start | Suggestion |
|---|---|---|---|---|
| nothing | off | off | no | water |
| nothing | off | off | yes | Water |
| nothing | once | off | either | Water |
| nothing | locked | off | either | WATER |
| nothing | off | on | either | WATER |
| nothing | once | on | either | wATER |
| nothing | locked | on | no | water |
| nothing | locked | on | yes | Water |
| wa | off or once | off | either | water |
| wa | locked | off | either | waTER |
| wa | off or once | on | either | waTER |
| wa | locked | on | either | water |
| Wa | off or once | off | either | Water |
| Wa | locked | off | either | WaTER |
| Wa | off or once | on | either | WaTER |
| Wa | locked | on | either | Water |
| WA | any | any | either | WATER |

### Retyping the prefix

A [nearby-key correction](#nearby-keys) replaces the whole prefix in the same way. Accepting a word with a capital the typed prefix lacks restores it by backspacing that prefix and typing the whole word, as “i” becomes “I’m”. When the case already matches, which is the usual case, nothing is deleted and only the missing suffix is typed. A capital the person typed is kept, and a word typed in capitals is never retyped.

The deletion is bounded. The prefix is text Switchify typed itself in the current window with no outside activity since. It is never more than one word, a correction replaces at most eight letters, and the executor refuses more than 32 deletions. Any keyboard or mouse activity not made by Switchify between choosing the suggestion and typing it cancels the acceptance, so nothing else is deleted.

Two things cannot be guaranteed. Deleting and typing cannot be atomic: if typing fails after the deletion, the prefix is lost and prediction context resets. The deletion also assumes one Backspace removes one typed character; an application that auto-pairs or autocorrects what was typed can break that, and Switchify cannot verify what an application accepted.

The runtime is not committed. `npm run prediction-model` downloads the pinned runtime and verifies its SHA-256. The Tauri dev and build commands and CI run it automatically. Run it once before `cargo test` or `cargo clippy` in a fresh checkout; the tests that need the runtime say so and pass without it.

## Worker process

A separate process owns the buffer and model. Private bounded inherited pipes carry successful edits and results to native rendering. Text and suggestions are not sent to the React UI, diagnostic history or telemetry. One request is outstanding at a time with a two-second deadline. When a reply misses it, the worker is killed and reaped with its text context and a new worker starts by itself, so suggestions return after the model loads. If a word was in progress, suggestions resume with the next word. A second missed deadline within 60 seconds of that replacement stops prediction and offers Retry predictions, whatever the replacement answered in between. So does a third missed deadline while the same keyboard is open, however far apart they are. Reopening the keyboard or selecting Retry predictions starts the count again. An acceptance that was waiting on the missed reply fails and types nothing; the keyboard shows its error state for that acceptance while prediction itself recovers. Ordinary keyboard operation remains available throughout. Ending scanning or exiting kills and reaps the worker.

### Loading before the keyboard opens

The model loads in a spare worker before the keyboard is first opened. Once scanning starts, while the keyboard is closed and Word prediction is on, the main process starts one spare worker, once per scan session. When it has put the worker in its kill-on-close job (Windows) or process group (macOS), it sends a warm-up request, and only then does the worker start the runtime, so the runtime can never outlive it. A warm-up gets no reply. The spare has received no text, so it holds none. Opening the keyboard adopts it, so suggestions are usually ready at once.

Closing the keyboard keeps the worker and its private buffer. On reopening, the main process checks the foreground window and activity, and starts afresh if either changed. Time spent closed does not count towards the query deadline. A pending selection is cancelled. If it has already reached the worker, the worker is discarded to prevent late insertion. It is killed and reaped whenever scanning ends or restarts, such as after saving settings, when Word prediction is turned off, on Retry predictions and on exit. If the spare cannot start, the keyboard starts its own worker when it opens, and no spare is retried until then.

The runtime has a 90-second allowance to load, for a cold disk or an antivirus scan of its files. Each request has 1.2 seconds within the worker's two-second reply deadline. A missed reply, an invalid reply or a helper that exited stops that helper and starts a fresh one, which reports loading until it is ready. After three failures in a row with no successful reply between them, the model stays unavailable for that worker and the keyboard shows Retry predictions. A request that takes the helper more than 30 seconds makes it exit; idle waiting has no limit.

Before a suggestion is accepted, the main process checks that nothing has moved and that the worker has all the typed text. The worker checks its token and edit revision. The main process then checks its generation, the foreground and, where letters are to be deleted, activity again before injection. Verification and native insertion cannot be atomic across applications; the target can still change in that short interval.

## Validation

Automated tests use fake predictors, foreground/activity sources, input adapters and sleeping subprocesses. They never inject desktop input. They cover first-letter completion, Unicode Backspace, bounded context, stale replies, foreground/external changes, failure cleanup and switch action compatibility. Tests in `src-tauri/src/prediction/worker/tests/textslinger.rs` also run the bundled runtime with fixed text, and synthetic faulty peers from `scripts/textslinger-bridge-test.py`. In the usual run they check what the app does with whatever words the runtime suggests: loading, inserting, stale suggestions, case restoring, nearby-key corrections and failures. Which words the model suggests, such as "coffee" after "I would like a cup of ", is the model's choice, and on a busy computer the nearby-key and case search can run past its 0.6-second budget and fall back to plain completions. The exact-word checks are `#[ignore]` tests; the usual tests that need a correction or a capital ask a few times before failing. Run them before a release, or after changing the runtime, with `cargo test --manifest-path src-tauri/Cargo.toml textslinger -- --ignored`.

For native validation, use disposable synthetic text in Notepad and a browser on Windows, and TextEdit and a browser on macOS. Launch macOS with `npm run macos:run` to retain its signed Accessibility identity.

1. Start scanning, wait a few seconds, then open the keyboard from the action menu and an assigned Open keyboard switch, including from idle, a paused scan and an active drag. Verify suggestions are available almost at once, and no click or focus change occurs.
2. Type `w`, then `a`, accept `water`, and continue typing. Existing or pasted text must never become prediction context.
3. Change pages and docking, type punctuation and numbers, and return to Letters. Verify context survives these layout changes and Backspace edits the tracked buffer.
4. Use external keyboard/mouse activity. Verify first words replace the suggestions and a new first letter starts fresh context. Then type `hel`, press an arrow key, and type `l`: verify no suggestions appear and the badge reads “Suggestions resume next word” until a space is typed.
5. Change foreground apps with locked modifiers selected. Verify the keyboard stays open, the modifiers stay locked, suggestions start afresh once the modifiers are off, and later keys go to the new app.
6. Close and reopen the keyboard mid-word. Check that suggestions continue, then press Enter and check for sentence starters. Verify input releases and worker shutdown on scan stop, disconnect and exit.

Compilation and fake-adapter tests do not establish native application compatibility. Record live results separately.
