"""Switchify PC's word-suggestion helper, run by the bundled TextSlinger runtime.

Speaks framed JSON over private inherited pipes: a 4-byte little-endian length,
then a UTF-8 JSON object of at most LIMIT bytes. It never opens a network
connection and never logs, saves or prints the text it receives.

Requests and replies:
  -> {"id": <1..2**64-1>, "before": <accepted text>, "prefix": <word being typed>,
      "keys": [[<letter>, <x>, <y>], ...]}
  <- {"id": <same>, "words": [<up to 20 words>]}
"keys" is optional: where each letter sits on the keyboard, in key widths.
With it, a prefix of two or more letters on those keys is read as presses
that may have landed on a nearby key, so a word can correct the prefix
instead of completing it. Without it, every word completes the prefix.
A model whose alphabet has capitals suggests words with their capitals, and
a typed lowercase letter may begin a capitalised word ("i" for I).
  -> {"shutdown": true}
  <- {"stopped": true}
On start it loads the model and sends {"ready": true}.
"""

import argparse
import json
import math
import os
from pathlib import Path
import struct
import sys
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
# Keep in step with prediction::SLOTS and prediction_reply in Rust.
SUGGESTIONS = 20
WORD_LIMIT = 128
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
# prefix grows, against the worker's 1.2 s reply deadline. Keep in step with
# nearby::correctable.
NEARBY_MIN_PREFIX = 2
NEARBY_MAX_PREFIX = 8
# Longest a nearby-key search may run before the prefix is completed instead,
# so a slow computer still answers well within the reply deadline: the
# completion that follows takes about 0.05 s more.
NEARBY_BUDGET_SECONDS = 0.6
# How widely the model searches: spellings this much less likely than the best
# word found (as a log probability) are dropped, and at most this many, or as
# many as the words asked for, are kept at each letter. TextSlinger's defaults,
# 8 and 100, take several times as long for almost the same words.
BEAM_BEST = 4.0
MAX_ACTIVE_HYPOTHESES = 20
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


def predict(model, cased, nbest, **kwargs):
    """The nbest likeliest words, with the search settings every request shares."""
    from textslinger.ngram import ConfigPredictWordsNGram

    return model.predict_words(
        config=ConfigPredictWordsNGram(beam_best=BEAM_BEST,
                                       max_active_hypotheses=max(MAX_ACTIVE_HYPOTHESES, nbest)),
        word_spelling_characters=CASED_SPELLING if cased else SPELLING,
        word_ending_characters=(" ",),
        predict_lower=not cased,
        nbest=nbest,
        **kwargs)


def merged(words):
    """Words with case variants of one word merged into the first, so they
    take one slot: "money" and "Money" are one suggestion."""
    seen, result = set(), []
    for word in words:
        # A long prefix repeated across a full batch can exceed the frame
        # limit. Rust would discard these words anyway.
        if not word or len(word) > WORD_LIMIT:
            continue
        key = word.lower()
        if key not in seen:
            seen.add(key)
            result.append(word)
            if len(result) == SUGGESTIONS:
                break
    return result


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
            result = predict(
                model, cased,
                left_context=(before or MID_SENTENCE) if cased else before.lower(),
                input_sequence=[press(character, positions, cased) for character in prefix],
                input_channel=InputChannelConfig(channel_insertion_probability=0.005,
                                                 channel_deletion_probability=0.005),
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
    result = predict(model, cased, left_context=context, nbest=CASED_CANDIDATES if cased else SUGGESTIONS)
    # TextSlinger splits words on spaces; Switchify uses Unicode word
    # boundaries. Keep the model's full context, but map only its completion
    # suffix onto the prefix Switchify owns.
    return [prefix + p.replacement.text for p in result.top(CASED_CANDIDATES if cased else SUGGESTIONS)]


def first_words(model):
    """Words that begin a sentence, for a cased model, each in the case it
    takes mid-sentence: "The" reads "the" but "I" stays "I". Switchify
    capitalises them when the keyboard knows a sentence starts here."""

    def words(context, count):
        return [p.word for p in predict(model, True, left_context=context, nbest=count).top(count)]

    middle = {word: rank for rank, word in enumerate(reversed(words(MID_SENTENCE, FIRST_WORDS_CASES)))}
    result = []
    for word in words("", CASED_CANDIDATES):
        lower = word[:1].lower() + word[1:]
        # The lowercase form must be the likelier one mid-sentence.
        if middle.get(lower, -1) > middle.get(word, -1):
            word = lower
        result.append(word)
    return merged(result)


def suggestions(model, before, prefix, positions=None, cased=False):
    """Up to SUGGESTIONS words for prefix, or none. Each completes prefix,
    unless positions are given, when a word may instead correct presses that
    landed on a nearby key. A lowercase model's words are lowercase; a cased
    model keeps the context's case and suggests words with their capitals."""
    if not cased:
        prefix = prefix.lower()
    # Nothing typed in this sentence: the keyboard has just opened, or a
    # sentence has just ended.
    if cased and not prefix and not before.strip():
        return first_words(model)
    spelling = CASED_SPELLING if cased else SPELLING
    # With no prefix, a non-space tail (an opening quote, a hyphen) is a
    # fragment in TextSlinger's word model, not the start of a fresh word.
    boundary_supported = bool(prefix) or not before or before.endswith(" ")
    # An unsupported prefix (digits, accents) is an ordinary empty result, so
    # the next supported word still gets suggestions.
    if not boundary_supported or not all(character in spelling for character in prefix):
        return []
    # Only at a word that starts after a space or at the start: TextSlinger
    # takes anything after the last space as part of the word, so after "(" or
    # a quote its words would carry that character.
    at_word_start = not before or before.endswith(" ")
    nearby = (positions and NEARBY_MIN_PREFIX <= len(prefix) <= NEARBY_MAX_PREFIX
              and all(character.lower() in positions for character in prefix))
    # With a cased model, every short prefix goes through the channel, so a
    # lowercase letter can still begin a capitalised word.
    case_only = cased and 0 < len(prefix) <= NEARBY_MAX_PREFIX
    if at_word_start and (nearby or case_only):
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
            return merged(words)
    words = completions(model, before, prefix, cased)
    return merged(words)


def serve(model, source, target, cased=False):
    send(target, {"ready": True})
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
            if not isinstance(request, dict) or set(request) - {"keys"} != {"id", "before", "prefix"}:
                raise ValueError
            sequence = request["id"]
            if type(sequence) is not int or not 0 < sequence < 2**64:
                raise ValueError
            before, prefix = request["before"], request["prefix"]
            if not isinstance(before, str) or not isinstance(prefix, str):
                raise ValueError
            if len(before) + len(prefix) > CONTEXT_LIMIT:
                raise ValueError
            positions = key_positions(request["keys"]) if "keys" in request else None
            words = suggestions(model, before, prefix, positions, cased)
            send(target, {"id": sequence, "words": words})
        finally:
            timer.cancel()


def runtime_model(runtime):
    """The model path and alphabet the runtime's manifest.json declares."""
    runtime = Path(runtime)
    manifest = json.loads((runtime / "manifest.json").read_text(encoding="utf-8"))
    if manifest.get("format_version") != 1:
        raise ValueError
    model = runtime / manifest["model"]
    if runtime.resolve() not in model.resolve().parents:
        raise ValueError
    return model, tuple(manifest["model_alphabet"])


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
    if not predict(model, is_cased(alphabet), left_context="the ca", nbest=SUGGESTIONS).top(1):
        raise ValueError
    return model


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--runtime", required=True)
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
        serve(model, sys.stdin.buffer, target, is_cased(alphabet))


if __name__ == "__main__":
    try:
        main()
    except EOFError:
        pass
    except Exception:
        # Never print exceptions once serving: they can contain typed text.
        sys.exit(1)
