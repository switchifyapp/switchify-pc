"""Switchify PC's word-suggestion helper, run by the bundled TextSlinger runtime.

Speaks framed JSON over private inherited pipes: a 4-byte little-endian length,
then a UTF-8 JSON object of at most LIMIT bytes. It never opens a network
connection and never logs, saves or prints the text it receives.

Requests and replies:
  -> {"id": <1..2**64-1>, "before": <accepted text>, "prefix": <word being typed>,
      "keys": [[<letter>, <x>, <y>], ...]}
  <- {"id": <same>, "words": [<up to five words>]}
"keys" is optional: where each letter sits on the keyboard, in key widths.
With it, a prefix of two or more letters on those keys is read as presses
that may have landed on a nearby key, so a word can correct the prefix
instead of completing it. Without it, every word completes the prefix.
A model whose alphabet has capitals suggests words with their capitals, and
a typed lowercase letter may begin a capitalised word ("i" for I).
"before" may hold earlier sentences too. When the runtime has a neural model,
neural.py runs it in a helper process that reads all of "before"; the n-gram
model only ever reads the current sentence. The n-gram model answers while
the neural model loads, when its answer would come too late, and for words
straight after punctuation.
With optional `refine` true, the first reply contains only n-gram words.
If it includes `pending` true, send {"poll": <same id>} for an update.
An empty final word list means to keep the first reply.
With --neural-on-request the neural model still loads, but ordinary requests
never use it. Ask it for words other than those already offered with
  -> {"id": <new>, "before": <accepted text>, "prefix": <word being typed>,
      "more": [<words already offered>]}
  <- {"id": <same>, "words": [], "pending": true}
and poll as above. An empty final list, or no "pending", means no more words.
{"id": <same>, "late": true} means the neural model ran out of time, or was
still busy or gone: asking again may help.
  -> {"neural": true}
  <- {"neural": "absent" | "unsupported" | "loading" | "ready" | "unavailable"}
"unsupported" means a computer the neural model cannot run usefully on:
Windows on Arm, where the Windows x64 runtime runs emulated, or macOS before
14, which the runtime's PyTorch needs.
  -> {"shutdown": true}
  <- {"stopped": true}
On start it loads the n-gram model, starts loading the neural model, and
sends {"ready": true}.
"""

import argparse
import json
import math
import os
from pathlib import Path
import queue
import re
import struct
import subprocess
import sys
import tempfile
import threading
import time
import traceback

LIMIT = 16384
# Longest accepted context, in characters, before and including the prefix.
CONTEXT_LIMIT = 1024
# A request that takes longer than this means the helper is stuck; exit so
# Switchify can report suggestions as unavailable. Idle time has no limit.
REQUEST_WATCHDOG_SECONDS = 30
SPELLING = tuple("abcdefghijklmnopqrstuvwxyz'")
CASED_SPELLING = tuple("abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ'")
SUGGESTIONS = 5
# With a cased model, how likely a press is to mean its key in the other case,
# so a lowercase "i" still offers "I". Case variants of one word share a slot,
# so twice as many words are asked for before they merge.
OTHER_CASE = math.log(0.2)
CASED_CANDIDATES = 2 * SUGGESTIONS
# A cased model reads an empty context as a sentence start and capitalises
# its words. Switchify decides sentence starts itself, so an empty context is
# given as a space: the middle of a sentence.
MID_SENTENCE = " "
# With nothing typed in the sentence yet, a cased model offers the words that
# begin sentences, each in the case it takes mid-sentence; that case comes
# from the model's FIRST_WORDS_CASES most likely mid-sentence words.
FIRST_WORDS_CASES = 100
# Nearby-key spread, in key widths. Tight enough that a correctly typed word
# keeps the suggestions it gets without nearby keys; keys further than RADIUS
# from a press are not considered.
SPREAD = 0.3
RADIUS = 1.5
# Prefixes outside this range are completed only. One letter says too little
# to tell a slip from the start of another word, and the search slows as the
# prefix grows: with the mixed-case model, about 0.4 s for eight letters on a
# fast PC, against the worker's 1.2 s reply deadline. Keep in step with
# nearby::correctable.
NEARBY_MIN_PREFIX = 2
NEARBY_MAX_PREFIX = 8
# Longest a nearby-key search may run before the prefix is completed instead,
# so a slow computer still answers well within the reply deadline: the
# completion that follows takes about 0.05 s more.
NEARBY_BUDGET_SECONDS = 0.6
# Words one "more" request may leave out: more than the neural model ranks.
# Keep in step with SEEN_LIMIT in src-tauri/src/prediction/worker.rs.
MORE_LIMIT = 100
# How long the neural helper may take over one request, measured in the
# helper, and the extra time the bridge waits for its answer to arrive. The
# n-gram answer, nearby-key search included, is worked out meanwhile, so a
# request takes at most this or the n-gram time, well inside the worker's
# 1.2 s reply deadline. On a fast PC most answers take 0.1-0.5 s. The
# runtime check, which has no reply deadline and runs on busy CI machines,
# raises it: it checks that the model answers, not how fast.
NEURAL_BUDGET_SECONDS = float(os.environ.get("SWITCHIFY_NEURAL_BUDGET_SECONDS") or 0.8)
NEURAL_GRACE_SECONDS = 0.05
# A helper still loading after this long is stopped: it holds up to about 2 GB.
# The runtime check and tests, on busy machines, raise it.
NEURAL_LOAD_SECONDS = float(os.environ.get("SWITCHIFY_NEURAL_LOAD_SECONDS") or 120)
# Once the helper is stopped as too slow, later bridges, including the fresh
# one started each time the keyboard closes, leave it off for this long.
NEURAL_SLOW_SECONDS = 24 * 3600
# Tests and the packaged runtime check use their own marker, so a busy test
# machine never turns the neural model off for the app. Only the user's own
# environment can set it.
NEURAL_SLOW_MARKER = Path(os.environ.get("SWITCHIFY_NEURAL_SLOW_MARKER")
                          or Path(tempfile.gettempdir()) / "switchify-pc-neural-too-slow")
# The helper times a few typical requests once loaded. A computer that needs
# longer than this for the fastest of them is too slow for it, and it is
# stopped. The runtime check and tests, which may run emulated or on a busy
# machine, raise it: they check that the model works, not how fast.
NEURAL_SPEED_SECONDS = float(os.environ.get("SWITCHIFY_NEURAL_SPEED_SECONDS") or 0.5)
# When the person asks for the neural model's words, they are waiting for them
# and no keystroke is held up, so it may take longer over a request, and
# slower computers may use it. Below NEURAL_STUCK_SECONDS and neural.py's
# MAX_BUDGET.
ON_REQUEST_BUDGET_SECONDS = max(3.0, NEURAL_BUDGET_SECONDS)
ON_REQUEST_SPEED_SECONDS = max(1.5, NEURAL_SPEED_SECONDS)
# A request the helper has not answered after this long means it is stuck.
NEURAL_STUCK_SECONDS = 5
# What the too-slow marker holds: one strike (a slow start, a load past its
# allowance or a stuck helper), which may only have been a busy moment, or
# the verdict that the computer is too slow, after a second strike or too
# many misses.
SLOW_START = b"slow start"
TOO_SLOW = b"too slow"
# A request that, n-gram search included, takes longer than this counts as a
# miss even when the helper's words arrived.
NEURAL_SLOW_REQUEST_SECONDS = 1.0
# Requests in a row the helper fails to answer in time after which it is
# stopped as too slow. Unusual words no longer cost a full search, so a run
# this long means the computer cannot keep up, not that a word was rare.
NEURAL_MISSES = 8
# Computers with less memory than this do not start the neural model, whose
# helper uses about 2 GB. 8 GB computers report a little under 8 GiB.
NEURAL_MIN_MEMORY = 6 * 1024**3
# The native machines Windows reports for Arm64 and x64 computers.
IMAGE_FILE_MACHINE_ARM64 = 0xAA64
IMAGE_FILE_MACHINE_AMD64 = 0x8664
# The oldest macOS the runtime's PyTorch runs on. Switchify PC itself, and the
# n-gram model, run on older versions. Keep in step with macos_before_14 in
# src-tauri/src/prediction/worker/tests/textslinger.rs and Darwin 23 in
# scripts/check-textslinger-runtime.mjs.
NEURAL_MIN_MACOS = 14
# Characters that end a sentence. Keep in step with SENTENCE_ENDS in
# src-tauri/src/prediction/context.rs.
SENTENCE_ENDS = ".!?\n\r。！？"
LETTERS = "abcdefghijklmnopqrstuvwxyz"
# Each letter at most once, so the list is short.
KEYS_LIMIT = len(LETTERS)


def read_exact(stream, size):
    result = bytearray()
    while len(result) < size:
        chunk = stream.read(size - len(result))
        if not chunk:
            raise EOFError
        result.extend(chunk)
    return bytes(result)


def receive(stream):
    size = struct.unpack("<I", read_exact(stream, 4))[0]
    if not 0 < size <= LIMIT:
        raise ValueError
    return json.loads(read_exact(stream, size))


def send(stream, value):
    payload = json.dumps(value, ensure_ascii=False).encode("utf-8")
    if not 0 < len(payload) <= LIMIT:
        raise ValueError
    stream.write(struct.pack("<I", len(payload)) + payload)
    stream.flush()


def key_positions(keys):
    """{letter: (x, y)} from a request's keys, or ValueError."""
    if not isinstance(keys, list) or len(keys) > KEYS_LIMIT:
        raise ValueError
    positions = {}
    for key in keys:
        if not isinstance(key, list) or len(key) != 3:
            raise ValueError
        letter, x, y = key
        if (not isinstance(letter, str) or len(letter) != 1 or letter not in LETTERS
                or letter in positions):
            raise ValueError
        if any(type(v) not in (int, float) for v in (x, y)):
            raise ValueError
        try:
            x, y = float(x), float(y)
        except OverflowError:
            raise ValueError
        if not (math.isfinite(x) and math.isfinite(y)):
            raise ValueError
        positions[letter] = (x, y)
    return positions


def press(letter, positions, cased=False):
    """One press of letter: the key itself and, with positions, the keys near
    it, typed in the case of the press; with a cased model, each in the other
    case too, less likely."""
    from textslinger import InputEvent

    key = letter.lower()
    if positions and key in positions:
        px, py = positions[key]
        near = []
        for other, (x, y) in positions.items():
            distance = (x - px) ** 2 + (y - py) ** 2
            if distance <= RADIUS ** 2:
                near.append((other, -distance / (2 * SPREAD ** 2)))
    else:
        near = [(key, 0.0)]
    alternatives = []
    for other, likelihood in near:
        typed = other.upper() if letter.isupper() else other
        alternatives.append((typed, likelihood))
        if cased and typed.isalpha():
            alternatives.append((typed.swapcase(), likelihood + OTHER_CASE))
    # The density of a stray press, which the channel can explain as an extra
    # event: any key, equally.
    keys = len(positions) if positions else len(LETTERS)
    return InputEvent(alternatives=tuple(alternatives),
                      channel_insertion_log_density=-math.log(keys * (2 if cased else 1)))


def merged(words):
    """Words with case variants of one word merged into the first, so they
    take one slot: "money" and "Money" are one suggestion."""
    seen, result = set(), []
    for word in words:
        if word.lower() not in seen:
            seen.add(word.lower())
            result.append(word)
    return result[:SUGGESTIONS]


def channel_words(model, before, prefix, positions, cased=False):
    """Words for the presses of prefix, each of which may have landed on a
    nearby key (with positions) or meant the other case (with a cased model),
    or None when the search runs past NEARBY_BUDGET_SECONDS."""
    from textslinger import InputChannelConfig
    from textslinger.cancellation import cancellation_scope
    from textslinger.exceptions import PredictionCancelled

    deadline = time.monotonic() + NEARBY_BUDGET_SECONDS
    try:
        with cancellation_scope(lambda: time.monotonic() > deadline):
            result = model.predict_words(
                left_context=(before or MID_SENTENCE) if cased else before.lower(),
                input_sequence=[press(character, positions, cased) for character in prefix],
                input_channel=InputChannelConfig(channel_insertion_probability=0.005,
                                                 channel_deletion_probability=0.005),
                word_spelling_characters=CASED_SPELLING if cased else SPELLING,
                word_ending_characters=(" ",),
                predict_lower=not cased,
                nbest=CASED_CANDIDATES if cased else SUGGESTIONS,
            )
            if cased:
                return [p.word for p in result.top(CASED_CANDIDATES)]
            return [p.word.lower() for p in result.top(SUGGESTIONS)]
    except PredictionCancelled:
        return None


def completions(model, before, prefix, cased=False):
    """Words that continue prefix as it was typed."""
    context = ((before or MID_SENTENCE) + prefix) if cased else (before + prefix).lower()
    result = model.predict_words(
        left_context=context,
        word_spelling_characters=CASED_SPELLING if cased else SPELLING,
        word_ending_characters=(" ",),
        predict_lower=not cased,
        nbest=CASED_CANDIDATES if cased else SUGGESTIONS,
    )
    # TextSlinger splits words on spaces; Switchify uses Unicode word
    # boundaries. Keep the model's full context, but map only its completion
    # suffix onto the prefix Switchify owns.
    return [prefix + p.replacement.text for p in result.top(CASED_CANDIDATES if cased else SUGGESTIONS)]


def cased_words(model, context, count):
    """A cased model's count likeliest next words after context, with their
    capitals."""
    return [p.word for p in model.predict_words(
        left_context=context,
        word_spelling_characters=CASED_SPELLING,
        word_ending_characters=(" ",),
        predict_lower=False,
        nbest=count,
    ).top(count)]


def first_words(model):
    """Words that begin a sentence, for a cased model, each in the case it
    takes mid-sentence: "The" reads "the" but "I" stays "I". Switchify
    capitalises them when the keyboard knows a sentence starts here."""
    middle = {word: rank for rank, word in
              enumerate(reversed(cased_words(model, MID_SENTENCE, FIRST_WORDS_CASES)))}
    result = []
    for word in cased_words(model, "", CASED_CANDIDATES):
        lower = word[:1].lower() + word[1:]
        # The lowercase form must be the likelier one mid-sentence.
        if middle.get(lower, -1) > middle.get(word, -1):
            word = lower
        result.append(word)
    return merged(result)


def current_sentence(before):
    """The part of before after its last sentence end."""
    end = max(before.rfind(character) for character in SENTENCE_ENDS)
    return before[end + 1:]


def at_word_start(before):
    """Whether a word typed after before starts a new word for TextSlinger,
    which takes anything after the last space as part of the word: after "("
    or a quote its words would carry that character."""
    return not before or before.endswith(" ")


def spaced(text):
    """text with each run of whitespace as one space, as TextSlinger splits
    words: a line break or tab would otherwise join the words around it."""
    return re.sub(r"\s+", " ", text)


def nearby_prefix(prefix, positions):
    """Whether the presses of prefix may have landed on nearby keys."""
    return bool(positions and NEARBY_MIN_PREFIX <= len(prefix) <= NEARBY_MAX_PREFIX
                and all(character.lower() in positions for character in prefix))


class Refinement:
    def __init__(self, neural, start, ngram, prefix):
        self.neural = neural
        self.start = start
        self.ngram = ngram
        self.prefix = prefix

    def result(self, *, wait):
        words = self.neural.receive(self.neural.deadline(self.start), wait=wait)
        if not words:
            return []
        if time.monotonic() - self.start > NEURAL_SLOW_REQUEST_SECONDS:
            self.neural.miss()
        merged_words = with_ngram(words, self.ngram, self.prefix)
        return merged_words if merged_words != self.ngram else []


class More:
    """The neural model's words for a "more" request, on their own: the n-gram
    model's were already offered."""

    def __init__(self, neural, start):
        self.neural = neural
        self.start = start

    def result(self, *, wait):
        """The words, or None when they did not come in time."""
        return self.neural.receive(self.neural.deadline(self.start), wait=wait)


def readable(context):
    """Whether the neural model can suggest a word after context: there is
    text to read, and the word starts a new one."""
    return bool(context.strip()) and at_word_start(context)


def more_words(before, prefix, shown, neural):
    """A handle to poll for the neural model's words other than shown, an empty
    list when there is nothing to read, or None when it cannot answer now."""
    context = spaced(before)
    if not readable(context):
        return []
    start = time.monotonic()
    if neural is None or not neural.send(context, prefix, shown):
        return None
    return More(neural, start)


def answer(sequence, words):
    """The final reply to a request, from its words or None when late."""
    return {"id": sequence, "late": True} if words is None else {"id": sequence, "words": words}


def shown_words(words):
    """The words a request leaves out, or ValueError."""
    if (not isinstance(words, list) or len(words) > MORE_LIMIT
            or not all(isinstance(word, str) for word in words)):
        raise ValueError
    return words


def suggestions(model, before, prefix, positions=None, cased=False, neural=None, *, refine=False):
    """Up to SUGGESTIONS words for prefix, or none.

    In refinement mode the n-gram search gets the CPU to itself before the
    helper starts reading all of before. The helper's words come first, then the n-gram
    model's best nearby-key correction in the last slot, and its completions
    in any slots left. When the helper is not ready, busy or late, the n-gram
    answer is already there. With refine, return the n-gram result and a
    handle to poll instead of waiting for the helper. With
    nothing typed yet, there is no context to read: the n-gram model offers
    the words that begin sentences.
    """
    context = spaced(before)
    def immediate():
        return ngram_suggestions(model, spaced(current_sentence(before)), prefix, positions, cased)

    if refine:
        ngram = immediate()
    start = time.monotonic()
    asked = neural is not None and readable(context) and neural.send(context, prefix)
    if not refine:
        ngram = immediate()
    if not asked:
        return ngram
    refinement = Refinement(neural, start, ngram, prefix)
    if refine:
        return refinement
    return refinement.result(wait=True) or ngram


def with_ngram(words, ngram, prefix):
    """The neural words, then the n-gram model's best word for presses of
    prefix that landed on nearby keys in the last slot, then its other words
    in any slots left: names and other words outside the neural model's word
    list still appear."""
    shown = {word.lower() for word in words}
    corrections = [word for word in ngram
                   if not word.lower().startswith(prefix.lower()) and word.lower() not in shown]
    first = words[:SUGGESTIONS - 1] if corrections else words
    return merged(first + corrections[:1] + ngram)


def ngram_suggestions(model, before, prefix, positions, cased):
    """Up to SUGGESTIONS words from the n-gram model. Each completes prefix,
    unless positions are given, when a word may instead correct presses that
    landed on a nearby key. A lowercase model's
    words are lowercase; a cased model keeps the context's case and suggests
    words with their capitals."""
    if not cased:
        prefix = prefix.lower()
    # Nothing typed in this sentence: the keyboard has just opened, or a
    # sentence has just ended.
    if cased and not prefix and not before.strip():
        return first_words(model)
    spelling = CASED_SPELLING if cased else SPELLING
    # With no prefix, a non-space tail (an opening quote, a hyphen) is a
    # fragment in TextSlinger's word model, not the start of a fresh word.
    boundary_supported = bool(prefix) or at_word_start(before)
    # An unsupported prefix (digits, accents) is an ordinary empty result, so
    # the next supported word still gets suggestions.
    if not boundary_supported or not all(character in spelling for character in prefix):
        return []
    nearby = nearby_prefix(prefix, positions)
    # With a cased model, every short prefix goes through the channel, so a
    # lowercase letter can still begin a capitalised word.
    case_only = cased and 0 < len(prefix) <= NEARBY_MAX_PREFIX
    if at_word_start(before) and (nearby or case_only):
        words = channel_words(model, before, prefix, positions if nearby else None, cased)
        if words is not None:
            if not nearby:
                # Only a change of case is allowed here, and Switchify shows
                # only words that continue the prefix, but the channel may
                # also add or drop a letter. Keep the continuations, and top
                # up from plain completion when they leave slots empty.
                words = [w for w in words if w.lower().startswith(prefix.lower())]
                if len(merged(words)) < SUGGESTIONS:
                    words += completions(model, before, prefix, cased)
            return merged(words) if cased else words
    words = completions(model, before, prefix, cased)
    return merged(words) if cased else words


def valid_request(request, optional=frozenset(), required=frozenset()):
    """(id, before, prefix) from a suggestion request that has exactly those
    keys and the required ones, plus any of the optional ones, or ValueError."""
    if not isinstance(request, dict) or set(request) - set(optional) != {"id", "before", "prefix", *required}:
        raise ValueError
    sequence, before, prefix = request["id"], request["before"], request["prefix"]
    if type(sequence) is not int or not 0 < sequence < 2**64:
        raise ValueError
    if not isinstance(before, str) or not isinstance(prefix, str):
        raise ValueError
    if len(before) + len(prefix) > CONTEXT_LIMIT:
        raise ValueError
    return sequence, before, prefix


def serve(model, source, target, cased=False, neural=None):
    send(target, {"ready": True})
    pending = None
    try:
        while True:
            # Idle waiting has no deadline; EOF from Switchify exits at once.
            request = receive(source)
            timer = threading.Timer(REQUEST_WATCHDOG_SECONDS, lambda: os._exit(1))
            timer.daemon = True
            timer.start()
            try:
                if request == {"shutdown": True}:
                    send(target, {"stopped": True})
                    return
                if request == {"neural": True}:
                    status = neural.state if pending is not None else neural.status() if neural else "absent"
                    send(target, {"neural": status})
                    continue
                if pending is not None and request == {"poll": sequence} and type(request["poll"]) is int:
                    try:
                        words = pending.result(wait=False)
                    except queue.Empty:
                        send(target, {"id": sequence, "pending": True})
                    else:
                        pending = None
                        send(target, answer(sequence, words))
                    continue
                if isinstance(request, dict) and "more" in request:
                    sequence, before, prefix = valid_request(request, required={"more"})
                    result = more_words(before, prefix, shown_words(request["more"]), neural)
                    pending = result if isinstance(result, More) else None
                    if pending is None:
                        send(target, answer(sequence, result))
                    else:
                        send(target, {"id": sequence, "words": [], "pending": True})
                    continue
                sequence, before, prefix = valid_request(request, optional={"keys", "refine"})
                refine = request.get("refine", False)
                if type(refine) is not bool:
                    raise ValueError
                positions = key_positions(request["keys"]) if "keys" in request else None
                automatic = None if neural is None or neural.on_request else neural
                result = suggestions(model, before, prefix, positions, cased, automatic, refine=refine)
                pending = result if isinstance(result, Refinement) else None
                if pending is None:
                    send(target, {"id": sequence, "words": result})
                else:
                    send(target, {"id": sequence, "words": pending.ngram, "pending": True})
            finally:
                timer.cancel()
    finally:
        if neural is not None:
            neural.stop()


def read_manifest(runtime):
    manifest = json.loads((Path(runtime) / "manifest.json").read_text(encoding="utf-8"))
    if manifest.get("format_version") != 1:
        raise ValueError
    return manifest


def inside(runtime, relative):
    """relative, under runtime, refusing a path that leads outside it."""
    runtime = Path(runtime)
    path = runtime / relative
    if runtime.resolve() not in path.resolve().parents:
        raise ValueError
    return path


def runtime_model(runtime):
    """The model path and alphabet the runtime's manifest.json declares."""
    manifest = read_manifest(runtime)
    return inside(runtime, manifest["model"]), tuple(manifest["model_alphabet"])


def runtime_neural(runtime):
    """The neural model folder and word list the runtime's manifest.json
    declares, or None when it has no neural model."""
    neural = read_manifest(runtime).get("neural")
    if neural is None:
        return None
    if not isinstance(neural, dict) or not all(isinstance(neural.get(k), str) for k in ("model", "words")):
        raise ValueError
    return inside(runtime, neural["model"]), inside(runtime, neural["words"])


def total_memory():
    """The computer's physical memory in bytes, or None when unknown."""
    if os.name == "nt":
        import ctypes

        class MemoryStatus(ctypes.Structure):
            _fields_ = [("dwLength", ctypes.c_ulong), ("dwMemoryLoad", ctypes.c_ulong)] + [
                (name, ctypes.c_ulonglong) for name in (
                    "ullTotalPhys", "ullAvailPhys", "ullTotalPageFile", "ullAvailPageFile",
                    "ullTotalVirtual", "ullAvailVirtual", "ullAvailExtendedVirtual")]

        status = MemoryStatus()
        status.dwLength = ctypes.sizeof(status)
        if not ctypes.windll.kernel32.GlobalMemoryStatusEx(ctypes.byref(status)):
            return None
        return status.ullTotalPhys
    try:
        return os.sysconf("SC_PAGE_SIZE") * os.sysconf("SC_PHYS_PAGES")
    except (ValueError, OSError):
        return None


def native_machine():
    """The IMAGE_FILE_MACHINE_* value of the computer Windows runs on, or
    None when it cannot be read: not Windows, or Windows 10 before version
    1511, which lacks IsWow64Process2 and predates x64 emulation on Arm."""
    if os.name != "nt":
        return None
    import ctypes
    from ctypes import wintypes

    # A private handle with the full signatures: without them ctypes passes
    # the process handle truncated, and the call fails on every computer.
    kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
    try:
        is_wow64_process2 = kernel32.IsWow64Process2
    except AttributeError:
        return None
    is_wow64_process2.argtypes = [wintypes.HANDLE, ctypes.POINTER(wintypes.USHORT),
                                  ctypes.POINTER(wintypes.USHORT)]
    is_wow64_process2.restype = wintypes.BOOL
    kernel32.GetCurrentProcess.restype = wintypes.HANDLE
    process, native = wintypes.USHORT(), wintypes.USHORT()
    if not is_wow64_process2(kernel32.GetCurrentProcess(), ctypes.byref(process), ctypes.byref(native)):
        return None
    return native.value


def emulated_on_arm():
    """Whether this x64 process runs emulated on an Arm computer, as the
    Windows x64 runtime does on Windows on Arm. The neural model is far too
    slow there: on an Arm CI runner its answers took several seconds. An
    emulated x64 process is not WOW64, but Windows still reports the Arm64
    computer underneath."""
    return native_machine() == IMAGE_FILE_MACHINE_ARM64


def macos_version():
    """macOS's version as numbers, such as (14, 5), or None when not on
    macOS or when it cannot be read."""
    if sys.platform != "darwin":
        return None
    import platform

    try:
        return tuple(int(part) for part in platform.mac_ver()[0].split("."))
    except ValueError:
        return None


def neural_unsupported():
    """Whether the neural model cannot run usefully here: Windows on Arm, or
    macOS before NEURAL_MIN_MACOS, where PyTorch does not load."""
    version = macos_version()
    return emulated_on_arm() or (version is not None and version[0] < NEURAL_MIN_MACOS)


def launch_neural(runtime):
    """Start neural.py with this interpreter. It inherits the bridge's
    containment: Switchify's kill-on-close job on Windows, or its process
    group on macOS."""
    return subprocess.Popen(
        [sys.executable, "-I", "-B", str(Path(__file__).with_name("neural.py")), "--runtime", str(runtime)],
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
        # CREATE_NO_WINDOW: the bridge has no console for it to share.
        creationflags=0x08000000 if os.name == "nt" else 0)


class NeuralHelper:
    """The neural model, run by neural.py in a helper process. Requests are
    answered one at a time; a request sent while an earlier one is still
    being answered gets no neural answer."""

    def __init__(self, process, slow_marker=NEURAL_SLOW_MARKER, state=None, on_request=False):
        self.process = process
        self.on_request = on_request
        self.budget = ON_REQUEST_BUDGET_SECONDS if on_request else NEURAL_BUDGET_SECONDS
        self.slowest_start = ON_REQUEST_SPEED_SECONDS if on_request else NEURAL_SPEED_SECONDS
        self.state = state or ("loading" if process else "unavailable")
        self.started = time.monotonic()
        self.slow_marker = slow_marker
        self.replies = queue.Queue()
        self.sequence = 0
        self.pending = None
        self.sent = 0.0
        self.misses = 0
        if process:
            threading.Thread(target=self.read, daemon=True).start()

    @classmethod
    def start(cls, runtime, launch=launch_neural, memory=total_memory, slow_marker=NEURAL_SLOW_MARKER,
              unsupported=None, on_request=False):
        """A helper for the runtime's neural model, or None when it has
        none. A helper that cannot run, or was recently too slow, is
        unavailable from the start; on Windows on Arm or macOS before 14 it is
        unsupported."""
        try:
            if runtime_neural(runtime) is None:
                return None
        except (ValueError, KeyError, OSError):
            return cls(None)
        if (unsupported or neural_unsupported)():
            return cls(None, state="unsupported")
        available = memory()
        if available is not None and available < NEURAL_MIN_MEMORY:
            return cls(None)
        if on_request:
            # Too slow to follow typing is not too slow to be asked, so each
            # way of using the model remembers its own verdict.
            slow_marker = slow_marker.with_name(slow_marker.name + "-on-request")
        if recently_too_slow(slow_marker):
            return cls(None)
        try:
            return cls(launch(runtime), slow_marker, on_request=on_request)
        except OSError:
            return cls(None)

    def deadline(self, start):
        """When to stop waiting for the answer to a request sent at start."""
        return start + self.budget + NEURAL_GRACE_SECONDS

    def read(self):
        """Pass each reply on, then None once the helper's output ends."""
        try:
            while True:
                self.replies.put(receive(self.process.stdout))
        except Exception:
            self.replies.put(None)

    def handle(self, reply):
        """Apply a reply that is not an answer to the current request."""
        if reply is None:
            self.stop()
        elif isinstance(reply, dict) and "ready" in reply and self.state == "loading":
            speed = reply.get("speed")
            if (set(reply) != {"ready", "speed"} or reply["ready"] is not True
                    or type(speed) not in (int, float) or not speed >= 0):
                self.stop()
            elif speed > self.slowest_start:
                self.strike()
            else:
                # A fast start: an earlier slow one was only a busy moment.
                if marker_state(self.slow_marker) == SLOW_START:
                    clear(self.slow_marker)
                self.state = "ready"
        elif isinstance(reply, dict) and reply.get("id") == self.pending:
            # A late answer to an earlier request: the helper is free again.
            self.pending = None

    def status(self):
        while True:
            try:
                self.handle(self.replies.get_nowait())
            except queue.Empty:
                break
        if self.state == "loading" and time.monotonic() - self.started > NEURAL_LOAD_SECONDS:
            self.strike()
        return self.state

    def send(self, before, prefix, shown=()):
        """Ask for words for prefix after before, other than shown. False when
        the helper is not ready, or still answering an earlier request."""
        if self.status() != "ready":
            return False
        if self.pending is not None:
            # Still finishing a request that already counted as a miss.
            if time.monotonic() - self.sent > NEURAL_STUCK_SECONDS:
                self.strike()
            return False
        self.sequence += 1
        self.pending = self.sequence
        self.sent = time.monotonic()
        try:
            send(self.process.stdin, {"id": self.sequence, "before": before, "prefix": prefix,
                                      "budget": self.budget, "shown": list(shown)})
        except (OSError, ValueError):
            self.stop()
            return False
        return True

    def receive(self, deadline, *, wait=True):
        """The words for the request just sent, or None when they do not
        arrive by deadline (time.monotonic())."""
        while True:
            try:
                reply = self.replies.get(timeout=max(0.0, deadline - time.monotonic()) if wait else 0)
            except queue.Empty:
                if not wait and time.monotonic() < deadline:
                    raise
                self.miss()
                return None
            if not isinstance(reply, dict) or reply.get("id") != self.sequence:
                self.handle(reply)
                if self.state != "ready":
                    return None
                continue
            self.pending = None
            return self.answer(reply)

    def answer(self, reply):
        if reply == {"id": self.sequence, "late": True}:
            self.miss()
            return None
        words = reply.get("words")
        if (set(reply) != {"id", "words"} or not isinstance(words, list) or len(words) > SUGGESTIONS
                or not all(isinstance(word, str) for word in words)):
            self.stop()
            return None
        self.misses = 0
        return words

    def strike(self):
        """Stop a helper that started slowly, loaded too long or got stuck.
        Once may have been a busy moment, such as signing in or a virus
        scan; a second time before a fast start, within NEURAL_SLOW_SECONDS,
        marks the computer too slow."""
        slow_before = marker_state(self.slow_marker) in (SLOW_START, TOO_SLOW)
        mark(self.slow_marker, TOO_SLOW if slow_before else SLOW_START)
        self.stop()

    def miss(self):
        self.misses += 1
        if self.misses >= NEURAL_MISSES:
            mark(self.slow_marker, TOO_SLOW)
            self.stop()

    def stop(self):
        self.state = "unavailable"
        if self.process is not None and self.process.poll() is None:
            self.process.kill()
            self.process.wait()


def mark(marker, state):
    """Remember, across bridges, how the helper last fared: SLOW_START or
    TOO_SLOW. The marker holds only that."""
    try:
        marker.write_bytes(state)
    except OSError:
        # Without the marker the next bridge only tries the helper again,
        # and stops it again if it is still too slow.
        return


def clear(marker):
    try:
        marker.unlink(missing_ok=True)
    except OSError:
        # A strike left behind only makes the next slow start count as the
        # second.
        return


def marker_state(marker):
    """What the marker holds, or None when it is missing or out of date."""
    try:
        if time.time() - marker.stat().st_mtime < NEURAL_SLOW_SECONDS:
            return marker.read_bytes()
    except OSError:
        # No marker, or none that can be read: nothing is remembered.
        return None
    return None


def recently_too_slow(marker):
    return marker_state(marker) == TOO_SLOW


def is_cased(alphabet):
    """Whether a model knows capitals, so it can suggest words with them."""
    return any(character.isupper() for character in alphabet)


def load_model(path, alphabet):
    if not Path(path).is_file():
        raise FileNotFoundError
    from textslinger import NGramLanguageModel

    # A KenLM binary does not record its characters, so the runtime supplies them.
    model = NGramLanguageModel(str(path), model_alphabet=alphabet)
    # Ready means a usable model, not just a constructor that returned.
    cased = is_cased(alphabet)
    if not model.predict_words(left_context="the ca",
                               word_spelling_characters=CASED_SPELLING if cased else SPELLING,
                               word_ending_characters=(" ",), predict_lower=not cased,
                               nbest=SUGGESTIONS).top(1):
        raise ValueError
    return model


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--runtime", required=True)
    # Never starts the neural model: tests that run many bridges at once use it.
    neural = parser.add_mutually_exclusive_group()
    neural.add_argument("--no-neural", action="store_true")
    # Loads the neural model, but uses it only for "more" requests.
    neural.add_argument("--neural-on-request", action="store_true")
    args = parser.parse_args()
    # Keep a private handle for frames, then point fd 1 at stderr, which
    # Switchify discards, so even native-library writes cannot corrupt frames.
    with os.fdopen(os.dup(sys.stdout.fileno()), "wb") as target:
        os.dup2(sys.stderr.fileno(), sys.stdout.fileno())
        try:
            path, alphabet = runtime_model(args.runtime)
            model = load_model(path, alphabet)
        except Exception:
            # Nothing has been received yet, so the error cannot hold typed
            # text. Shown by the packaged runtime check; the app discards it.
            traceback.print_exc()
            sys.exit(1)
        serve(model, sys.stdin.buffer, target, is_cased(alphabet),
              None if args.no_neural else NeuralHelper.start(args.runtime, on_request=args.neural_on_request))


if __name__ == "__main__":
    try:
        main()
    except EOFError:
        pass
    except Exception:
        # Never print exceptions once serving: they can contain typed text.
        sys.exit(1)
