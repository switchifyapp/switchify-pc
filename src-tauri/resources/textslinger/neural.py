"""Switchify PC's neural word-suggestion helper, started by bridge.py.

Runs TextSlinger's neural model in its own process, so that importing PyTorch,
loading the model and predicting never hold up the n-gram model the bridge
answers with. It speaks the bridge's framed JSON over stdin and stdout, never
opens a network connection, and never logs, saves or prints the text it
receives.

  <- {"ready": true, "speed": <seconds>} once the model has loaded, with the
                                         shortest time of a few typical requests
  -> {"id": <1..2**64-1>, "before": <accepted text>, "prefix": <word being typed>,
      "budget": <seconds>, "shown": [<words to leave out>]}
  <- {"id": <same>, "words": [<up to five words>]}
  <- {"id": <same>, "late": true}        when the budget ran out first
End of input ends it at once, even while the model is still loading.

"before" is all the text the keyboard has buffered, across sentences: the
model reads the whole of it.
"""

import argparse
import bisect
import importlib.util
import os
import platform
import queue
from pathlib import Path
import sys
import threading
import time


def sibling(name):
    """The module in name.py beside this file. Isolated mode (-I) leaves this
    folder off sys.path, so a plain import would not find it."""
    spec = importlib.util.spec_from_file_location(name, Path(__file__).with_name(f"{name}.py"))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


bridge = sibling("bridge")

# How many next words the model is asked for when choosing words that match a
# typed prefix in any case. Asking for 60 costs no more than asking for 5.
NEXT_WORDS = 60
# The model learned from chat. A frequency word list keeps these, since chat
# uses them often, but they are not words to suggest.
CHAT_SPEAK = frozenset({
    "u", "ur", "ya", "ye", "yo", "r", "m", "im", "Im", "cant", "Cant", "dont", "Dont",
    "wont", "didnt", "wil", "shud", "yiu", "goin",
})
# Threads PyTorch may use: enough for a prompt answer, while leaving cores
# for the rest of the computer, including Switchify itself.
MAX_THREADS = 4
# TextSlinger keeps model state for recent contexts, by default up to 2 GiB.
# Typing measured as fast with 64 MiB. With opt-125m-aac it kept the working
# set at about 1.5 GB against 2.9 GB; with GPT-Neo at bf16, through a typing
# session, it was about 2 GB either way.
CACHE_BYTES = 64 * 1024**2
# The precision check times the model's feed-forward multiplication, from its
# hidden size to four times it, for a few tokens: MATMUL_REPEATS of them a
# round, fastest of MATMUL_ROUNDS.
HIDDEN_SIZE = 768
MATMUL_TOKENS = 4
MATMUL_REPEATS = 50
MATMUL_ROUNDS = 5
# bf16 is chosen only when its multiplication takes less than this share of
# fp32's. The whole model gains less than the multiplication: with bf16
# instructions the share measured 0.42-0.50 and the model took 0.6-0.7 times
# as long. With AVX-512 but no bf16 instructions (many Intel laptops) the
# share measured 0.88-0.98 and the model was about 25% slower at bf16; with
# only AVX2, 3.6-3.8. fp32 keeps anything between.
BF16_MARGIN = 0.6
# Processors the check runs on: those it was measured on. Elsewhere, such as
# Apple Silicon, the model loads at fp32, which keeps well inside the speed
# check there; bf16 was slower on an M1, and M2 and later are unmeasured.
BF16_CHECKED_MACHINES = frozenset({"AMD64", "x86_64"})
# Typical requests, a next word and two completions in fresh contexts, timed
# once the model has loaded.
SPEED_CHECKS = (("Can you ", ""), ("I would like a ", "c"), ("Thank you for ", "th"))
# A budget longer than this is not a valid request.
MAX_BUDGET = 5.0
# The frequency of a word the word list does not have.
UNKNOWN = float("-inf")


class Neural:
    """The model and the word list it suggests from. The next words for the
    most recent context are kept, since they stay the same while a word is
    typed."""

    def __init__(self, model, known):
        self.model = model
        # {word: log10 frequency}, as the runtime's word list gives it.
        self.known = known
        # The words in lowercase and in order, to find whether any begins
        # with a prefix.
        self.sorted = sorted({word.lower() for word in known})
        self.cached_before = None
        self.cached_next = []

    def next_words(self, before):
        if before != self.cached_before:
            words = bridge.cased_words(self.model, before, NEXT_WORDS)
            # Only cached once complete: a cancelled search leaves no entry.
            self.cached_before, self.cached_next = before, words
        return self.cached_next

    def completions(self, before, prefix):
        """Words that continue prefix as typed, in the model's order."""
        return bridge.completions(self.model, before, prefix, cased=True)

    def begins_a_word(self, prefix):
        """Whether any word in the word list begins with prefix, in any case."""
        index = bisect.bisect_left(self.sorted, prefix.lower())
        return index < len(self.sorted) and self.sorted[index].startswith(prefix.lower())

    def is_word(self, word):
        return word not in CHAT_SPEAK and (word in self.known or word.lower() in self.known)

    def mid_sentence_case(self, word):
        """word in the case the word list mostly sees it: "What" reads "what",
        but "I" and "John" keep their capitals."""
        if not word[:1].isupper():
            return word
        lower = word[:1].lower() + word[1:]
        if self.known.get(lower, UNKNOWN) > self.known.get(word, UNKNOWN):
            return lower
        return word


def suggest(neural, before, prefix, shown=()):
    """Up to SUGGESTIONS words for prefix at the start of a word after before,
    leaving out those already shown, in any case.

    Words that match prefix in any case come first, in the order the model
    ranks them as the next word, so "i" offers "I" and "jo" offers "John".
    Completions of prefix as typed fill the rest; a lowercase prefix with few
    of them also offers the names it may begin ("paris" offers "Paris"). Every word is in
    the word list. At a sentence start each word takes its mid-sentence case,
    since the keyboard decides sentence capitals.
    """
    if not all(character in bridge.CASED_SPELLING for character in prefix):
        return []
    # A typo or a rare word: the model would search its whole budget for
    # words the list would then drop.
    if not neural.begins_a_word(prefix):
        return []
    folded = prefix.lower()
    left_out = {word.lower() for word in shown}
    words = [w for w in neural.next_words(before)
             if w.lower().startswith(folded) and w.lower() not in left_out and neural.is_word(w)]
    # With nothing typed, completions would only repeat the next words.
    if prefix and len(bridge.merged(words)) < bridge.SUGGESTIONS:
        words += [w for w in completions_and_names(neural, before, prefix) if w.lower() not in left_out]
    if prefix == folded and not bridge.current_sentence(before).strip():
        words = [neural.mid_sentence_case(w) for w in words]
    return bridge.merged(words)


def completions_and_names(neural, before, prefix):
    """Completions of prefix as typed, alternating with names it may begin
    when the completions leave slots empty, as a name typed in lowercase
    does: "paris" has few lowercase completions."""
    typed = [w for w in neural.completions(before, prefix) if neural.is_word(w)]
    names = []
    if prefix == prefix.lower() and len(prefix) >= 2 and len(bridge.merged(typed)) < bridge.SUGGESTIONS:
        names = [w for w in neural.completions(before, prefix[:1].upper() + prefix[1:])
                 if neural.is_word(w) and neural.mid_sentence_case(w) == w]
        # A name takes its capital: "paris" and "Paris" would share a slot.
        capitalised = {name.lower() for name in names}
        typed = [w for w in typed if w not in capitalised]
    words = []
    for index in range(max(len(typed), len(names))):
        words += typed[index:index + 1] + names[index:index + 1]
    return words


def read_words(path):
    """{word: log10 frequency} from the runtime's word list."""
    known = {}
    for line in Path(path).read_text(encoding="utf-8").splitlines():
        word, separator, frequency = line.partition("\t")
        if not separator or not word:
            raise ValueError
        known[word] = float(frequency)
    if not known:
        raise ValueError
    return known


def bf16_is_faster(torch, clock=None):
    """Whether this processor runs the model faster at bf16 than at fp32,
    told from one of its matrix multiplications, so only one precision is
    ever loaded. It takes about 0.1 s with bf16 instructions, 0.2 s with
    AVX2, and over a second with no vector instructions.

    The weights are stored as bf16, but most processors have no bf16
    instructions, and on them bf16 is far slower than the bridge's speed
    check allows (0.5 s). Speed checks, fastest of three: on an AVX2 EPYC
    7763 CI runner bf16 took 1.88 s against 0.42 s at fp32, and on an Apple
    M1 runner with 4 threads 0.51 s against 0.27 s. Where bf16 is native it
    is faster: 0.20 s against 0.34 s on an EPYC 9V74, and on a Ryzen AI 9
    HX 370, typing after a paragraph, a median of 182 ms a keystroke against
    261 ms. There this check's bf16 took 0.44-0.50 times as long as fp32;
    limited to AVX2, 3.8 times as long. Loaded and timed, the process peaked at
    about 1.4 GB at fp32 against 1.1 GB at bf16."""
    # Looked up on each call, so a test of load can replace time.perf_counter.
    clock = clock or time.perf_counter

    def fastest(dtype, rounds):
        inputs = torch.randn(MATMUL_TOKENS, HIDDEN_SIZE, dtype=dtype)
        weights = torch.randn(4 * HIDDEN_SIZE, HIDDEN_SIZE, dtype=dtype)
        times = []
        for _ in range(rounds):
            start = clock()
            for _ in range(MATMUL_REPEATS):
                torch.nn.functional.linear(inputs, weights)
            times.append(clock() - start)
        return min(times)

    # The first call of each picks and prepares its kernels.
    fastest(torch.float32, 1)
    fastest(torch.bfloat16, 1)
    return fastest(torch.bfloat16, MATMUL_ROUNDS) < BF16_MARGIN * fastest(torch.float32, MATMUL_ROUNDS)


def load(runtime):
    """The runtime's neural model and word list, warmed up, or an exception."""
    model_path, words_path = bridge.runtime_neural(runtime)
    # Model files and the tokenizer come only from the runtime.
    os.environ["HF_HUB_OFFLINE"] = "1"
    os.environ["TRANSFORMERS_OFFLINE"] = "1"
    import torch
    from textslinger import CausalSubwordLanguageModel, Device, Precision

    torch.set_num_threads(max(1, min(MAX_THREADS, (os.cpu_count() or 2) // 2)))
    checked = platform.machine() in BF16_CHECKED_MACHINES
    precision = Precision.BF16 if checked and bf16_is_faster(torch) else Precision.FP32
    neural = Neural(CausalSubwordLanguageModel(lang_model_name=str(model_path), device=Device.CPU,
                                               precision=precision, cache_max_bytes=CACHE_BYTES),
                    read_words(words_path))
    # Ready means a model that predicts, not just a constructor that returned.
    if not suggest(neural, "Have a nice ", ""):
        raise ValueError
    return neural


def speed(neural, clock=time.monotonic):
    """The shortest time the model takes for one of SPEED_CHECKS, which the
    bridge uses to tell whether this computer can keep up. The shortest, so
    a moment when something else is busy does not count."""
    times = []
    for before, prefix in SPEED_CHECKS:
        start = clock()
        suggest(neural, before, prefix)
        times.append(clock() - start)
    return min(times)


def valid_request(request):
    """(id, before, prefix, budget, shown) from a request, or ValueError."""
    sequence, before, prefix = bridge.valid_request(request, required={"budget", "shown"})
    budget = request["budget"]
    if type(budget) not in (int, float) or not 0 < budget <= MAX_BUDGET:
        raise ValueError
    return sequence, before, prefix, budget, bridge.shown_words(request["shown"])


def watch_input(source, requests, end=os._exit):
    """Pass each request on, and end the process as soon as the bridge goes,
    even while the model is still loading: a bridge killed for missing a
    reply deadline must not leave a helper loading beside its replacement."""
    try:
        while True:
            requests.put(bridge.receive(source))
    except EOFError:
        end(0)
    except Exception:
        end(1)


def serve(neural, requests, target, measured):
    from textslinger.cancellation import cancellation_scope
    from textslinger.exceptions import PredictionCancelled

    bridge.send(target, {"ready": True, "speed": measured})
    while True:
        sequence, before, prefix, budget, shown = valid_request(requests.get())
        deadline = time.monotonic() + budget
        try:
            with cancellation_scope(lambda: time.monotonic() > deadline):
                words = suggest(neural, before, prefix, shown)
        except PredictionCancelled:
            bridge.send(target, {"id": sequence, "late": True})
            continue
        bridge.send(target, {"id": sequence, "words": words})


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--runtime", required=True)
    args = parser.parse_args()
    # As in the bridge: frames go to a private handle, and fd 1 goes to
    # stderr, which the bridge discards.
    with os.fdopen(os.dup(sys.stdout.fileno()), "wb") as target, \
            os.fdopen(os.dup(sys.stdin.fileno()), "rb") as source:
        os.dup2(sys.stderr.fileno(), sys.stdout.fileno())
        # The watcher keeps a read waiting on the pipe. On Windows, other
        # calls on that pipe wait for it, and the imports check stdin, so
        # stdin itself becomes the null device.
        with open(os.devnull, "rb") as null:
            os.dup2(null.fileno(), sys.stdin.fileno())
        requests = queue.Queue()
        threading.Thread(target=watch_input, args=(source, requests), daemon=True).start()
        neural = load(args.runtime)
        serve(neural, requests, target, speed(neural))


if __name__ == "__main__":
    try:
        main()
    except EOFError:
        pass
    except Exception:
        # Never print exceptions: once serving they can contain typed text.
        # The bridge sees the exit and answers from the n-gram model.
        sys.exit(1)
