# Bundled TextSlinger runtime

Switchify PC's word suggestions come from the n-gram model in
[TextSlinger](https://github.com/kdv123/textslinger). The app
bundles a self-contained runtime for it, signs and checks it, and runs it for the
scanning keyboard's word suggestions; see [word prediction](word-prediction.md).

## Where it comes from

[switchify-prediction](https://github.com/switchifyapp/switchify-prediction) builds
the runtime for each platform and publishes it with each release. See its
`docs/textslinger-runtime.md` for its contents and build. `scripts/textslinger-runtime.json`
pins the release and each archive's size and SHA-256.

`npm run prediction-model` runs `scripts/fetch-textslinger-runtime.mjs`, which:

- downloads the archive for the build target (`TAURI_ENV_TARGET_TRIPLE`, or rustc's host);
- checks its size and hash and that every path stays inside the runtime;
- unpacks it to `src-tauri/resources/textslinger/runtime`, replacing any earlier copy all at once and leaving out static libraries (`.a`, `.lib`) that nothing loads;
- records the archive's hash in `runtime.sha256`, so later runs skip the download.

Windows ARM64 bundles the Windows x64 runtime and runs it under Windows' x64
emulation, because switchify-prediction does not build an ARM64 runtime yet. The
bridge leaves the neural model off there (see below). macOS
releases are Apple Silicon only. On Linux, where Switchify PC is not packaged, the fetch writes a placeholder so development builds still compile.

## The bridge

`src-tauri/resources/textslinger/bridge.py` is the helper the app will run with the
bundled Python: `python -I -B bridge.py --runtime <runtime folder>`. It reads the
model path and alphabet from the runtime's `manifest.json`. It loads the model, sends
`{"ready": true}`, then answers framed JSON requests (a 4-byte little-endian length,
then at most 16 KiB of JSON) over private pipes:

- `{"id": n, "before": text, "prefix": word}` gets `{"id": n, "words": [...]}`, with up to five words: completions of the prefix, or, with `keys`, nearby-key corrections. With a model that has capitals in its alphabet, the words have their capitals; see [capitals](word-prediction.md#capitals). `before` holds all the text the keyboard has buffered, across sentences;
- `{"neural": true}` gets `{"neural": status}`, where status is `absent` (the runtime has no neural model), `unsupported` (Windows on Arm, or macOS before 14), `loading`, `ready` or `unavailable`;
- The worker adds `"refine": true` to suggestion requests. The bridge returns the n-gram words first. If the reply includes `"pending": true`, `{"poll": n}` returns `{"id": n, "pending": true}` until the final `{"id": n, "words": [...]}`. An empty update keeps the first words. A new request supersedes the previous one. Without `refine`, the runtime check still gets a single combined reply.
- `{"shutdown": true}` gets `{"stopped": true}`.

### The neural model

When the runtime's `manifest.json` has a `neural` entry (the Windows x64 and Apple
Silicon runtimes from switchify-prediction v0.10.0 on: GPT-Neo 125M and a word list), the
bridge starts
`neural.py` in a second process with the same interpreter, and loads it there so the
n-gram model is never held up. The helper inherits the bridge's containment and
exits as soon as the bridge goes. It loads offline (`HF_HUB_OFFLINE`,
`TRANSFORMERS_OFFLINE`).

- **Precision.** The weights ship as bf16. On Apple Silicon the helper loads at fp32: bf16 was slower on an M1, and later chips have not been measured. On Windows x64, before loading, the helper times one of the model's matrix multiplications at bf16 and at fp32, and loads at bf16 only when that takes less than 0.6 times as long as fp32. The check takes about 0.1 s with bf16 instructions, 0.2 s with AVX2 and over a second with no vector instructions. Processors with bf16 instructions run the model faster at bf16. On processors without them it runs slower at bf16: about 25% slower with AVX-512, and several times slower with only AVX2.
- **Answers.** The worker gets the current sentence's n-gram suggestions without waiting for the helper. The bridge starts the helper's 0.8 s search after the n-gram search to avoid competing for CPU during the first reply. In a refinement the helper's words come first, then the n-gram model's best nearby-key correction, then its completions in any empty slots. With nothing typed, straight after punctuation or another character with no space (as in "well-kn"), or when the helper is loading, busy or late, the n-gram answer is used alone.
- **When it is left off.** On Windows on Arm, where the Windows x64 runtime runs emulated (it was far too slow on an Arm CI runner); on macOS before 14, which the runtime's PyTorch needs (Switchify PC and the n-gram model run on macOS 13.3); and on computers with less than 6 GiB of memory.
- **When it switches itself off.** A start slower than 0.5 s (the fastest of three timed requests), a load past 120 s, or a request unanswered for 5 s stops the helper and counts one strike, which a fast start clears. A second strike, or 8 misses in a row (a late answer, or one that arrives after the request has taken more than 1 s), marks the computer too slow in `switchify-pc-neural-too-slow` in the system temp folder (`%TEMP%` on Windows, `$TMPDIR` on macOS), which holds only that state; bridges then leave the helper off for 24 hours. Tests and the runtime check use their own marker (`SWITCHIFY_NEURAL_SLOW_MARKER`) and higher limits (`SWITCHIFY_NEURAL_SPEED_SECONDS`, `SWITCHIFY_NEURAL_LOAD_SECONDS`, and for the runtime check `SWITCHIFY_NEURAL_BUDGET_SECONDS`).

It never opens a network connection, and never logs, saves or prints the text it
receives. If it cannot load the runtime or model, it prints that error to stderr
before reading any request, so it holds no typed text; the app discards the
helper's stderr, and the packaged runtime check shows it. It waits while idle with no time limit. A request that takes more than
30 seconds makes it exit, so the app can report suggestions as unavailable.

## Packaging and signing

`src-tauri/tauri.conf.json` bundles `resources/textslinger/bridge.py`,
`resources/textslinger/neural.py` and `resources/textslinger/runtime/**/*`.

- **macOS release:** `scripts/sign-macos-textslinger-runtime.sh` signs every Mach-O file in the runtime with the Developer ID, hardened runtime and a secure timestamp before `tauri build`. The release then runs the signed runtime once. `scripts/verify-macos-release.sh` already rejects any nested binary not signed with the release identity.
- **Windows release:** `scripts/Build-WindowsUiAccess.ps1` signs every `.exe`, `.dll` and `.pyd` in the runtime that isn't already validly signed, such as Microsoft's C runtime, because Smart App Control can block unsigned DLLs. `scripts/Verify-WindowsUiAccessPackage.ps1` checks every one in the installer and runs the installed runtime once. CI runs the same script with unsigned files allowed.

## Checks

- `scripts/textslinger-bridge-test.py`: dependency-free bridge tests. CI runs them with the bundled Python.
- `scripts/check-textslinger-runtime.mjs <folder>`: finds `textslinger/runtime` and `bridge.py` under a folder and runs them once with fixed text. When the neural model is ready it requires "eat" after "I'm hungry. Can I have something to " and "dentist" after "My tooth hurts. I need to go to the ", which only reading the earlier sentence gives; otherwise "door" for "please open the ". CI runs it after fetching, and on the packaged app on macOS, Windows x64 and Windows ARM64. The ARM64 run covers x64 emulation, where the neural model is unsupported.
- `scripts/fetch-textslinger-runtime.node-test.mjs`: pins, target mapping, archive checks and the all-at-once replacement.

An installer update adds and replaces files but does not remove any, so files an
older runtime shipped, such as an earlier Python, would stay beside the new one. The
Windows installer's `NSIS_HOOK_PREINSTALL` in `src-tauri/windows/installer-hooks.nsh`
removes the installed runtime folder first, once it has checked that the app is not
running. macOS updates replace the whole app bundle.

To update the runtime, publish a switchify-prediction release, then update
`scripts/textslinger-runtime.json` with its asset URLs, sizes and SHA-256 digests.
