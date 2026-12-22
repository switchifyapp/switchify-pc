"""Dependency-free tests for the bundled TextSlinger bridge.

Run with any Python 3.10 or newer: python scripts/textslinger-bridge-test.py
`--fault <mode>` runs a synthetic peer for the Rust adapter's fault tests.
"""

import contextlib
import importlib.util
import io
import json
import os
import queue
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from types import SimpleNamespace
from unittest.mock import patch

sys.dont_write_bytecode = True

BRIDGE = Path(__file__).resolve().parent.parent / "src-tauri/resources/textslinger/bridge.py"
spec = importlib.util.spec_from_file_location("bridge", BRIDGE)
bridge = importlib.util.module_from_spec(spec)
spec.loader.exec_module(bridge)
# These tests also run on Windows on Arm CI, emulated: a helper must start
# there unless a test says otherwise.
neural_unsupported = bridge.neural_unsupported
bridge.neural_unsupported = lambda: False
spec = importlib.util.spec_from_file_location("neural", BRIDGE.with_name("neural.py"))
neural = importlib.util.module_from_spec(spec)
bridge_receive = bridge.receive
spec.loader.exec_module(neural)


def completions(*suffixes):
    return lambda **kwargs: SimpleNamespace(top=lambda n: [
        SimpleNamespace(replacement=SimpleNamespace(text=suffix)) for suffix in suffixes
    ])


class Cancelled(Exception):
    """Stands in for TextSlinger's PredictionCancelled."""


class Transport(unittest.TestCase):
    def test_fragmented_frames_and_invalid_lengths(self):
        class Fragmented(io.BytesIO):
            def read(self, count):
                return super().read(min(count, 1))

        stream = Fragmented()
        bridge.send(stream, {"prefix": "café"})
        stream.seek(0)
        self.assertEqual(bridge.receive(stream), {"prefix": "café"})
        for size in (0, bridge.LIMIT + 1):
            with self.assertRaises(ValueError):
                bridge.receive(io.BytesIO(struct.pack("<I", size)))
        with self.assertRaises(EOFError):
            bridge.receive(io.BytesIO(struct.pack("<I", 10) + b"{}"))

    def test_oversized_reply_is_refused(self):
        with self.assertRaises(ValueError):
            bridge.send(io.BytesIO(), {"words": ["x" * bridge.LIMIT]})


class Serving(unittest.TestCase):
    def run_requests(self, model, requests, cased=False, neural=None):
        source, target = io.BytesIO(), io.BytesIO()
        for request in requests:
            bridge.send(source, request)
        bridge.send(source, {"shutdown": True})
        source.seek(0)
        bridge.serve(model, source, target, cased, neural)
        target.seek(0)
        replies = []
        while target.tell() < len(target.getvalue()):
            replies.append(bridge.receive(target))
        return replies

    def test_literal_context_and_clean_shutdown(self):
        calls = []

        class Model:
            def predict_words(self, **kwargs):
                calls.append(kwargs)
                return completions("ffee")()

        replies = self.run_requests(Model(), [{"id": 7, "before": "I want ", "prefix": "CO"}])
        self.assertEqual(replies, [{"ready": True}, {"id": 7, "words": ["coffee"]}, {"stopped": True}])
        self.assertEqual(calls[0]["left_context"], "i want co")
        self.assertEqual(calls[0]["nbest"], 5)

    def test_boundaries_use_completion_suffix_and_unsupported_prefix_recovers(self):
        calls = []

        class Model:
            def predict_words(self, **kwargs):
                calls.append(kwargs["left_context"])
                return completions("ow")()

        fixtures = [("she is well-", "kn"), ('he said "', "he"), ("a,", "b"),
                    ("I am ", "2"), ("", "café"), ('he said "', ""),
                    ("she is well-", ""), ("hello,", ""), ("it costs $", ""),
                    ("look (", ""), ("she is well-", "kn")]
        requests = [{"id": i, "before": b, "prefix": p} for i, (b, p) in enumerate(fixtures, 1)]
        replies = self.run_requests(Model(), requests)[1:-1]
        expected = (["know"], ["heow"], ["bow"], [], [], [], [], [], [], [], ["know"])
        self.assertEqual(replies, [{"id": i, "words": w} for i, w in enumerate(expected, 1)])
        self.assertEqual(calls, ["she is well-kn", 'he said "he', "a,b", "she is well-kn"])

    def test_rejects_unexpected_or_oversized_context_before_model_call(self):
        for request in (
            [],
            {"id": 1, "before": "", "prefix": [], "extra": True},
            {"id": 1, "before": "", "prefix": []},
            {"id": 1, "before": "x" * (bridge.CONTEXT_LIMIT + 1), "prefix": ""},
            {"id": True, "before": "", "prefix": ""},
            {"id": 0, "before": "", "prefix": ""},
            {"id": 2**64, "before": "", "prefix": ""},
        ):
            source = io.BytesIO()
            bridge.send(source, request)
            source.seek(0)
            with self.assertRaises(ValueError, msg=repr(request)):
                bridge.serve(None, source, io.BytesIO())

    def nearby_model(self, calls):
        class Model:
            def predict_words(self, **kwargs):
                calls.append(kwargs)
                if "input_sequence" in kwargs:
                    return SimpleNamespace(top=lambda n: [SimpleNamespace(word="Help")])
                return completions("y")()

        return Model()

    def textslinger_types(self):
        self.scopes = []

        @contextlib.contextmanager
        def cancellation_scope(is_cancelled):
            self.scopes.append(is_cancelled)
            yield

        return {
            "textslinger": SimpleNamespace(
                InputEvent=lambda **kwargs: SimpleNamespace(**kwargs),
                InputChannelConfig=lambda **kwargs: SimpleNamespace(**kwargs)),
            "textslinger.cancellation": SimpleNamespace(cancellation_scope=cancellation_scope),
            "textslinger.exceptions": SimpleNamespace(PredictionCancelled=Cancelled),
        }

    def test_a_nearby_search_past_its_budget_falls_back_to_completion(self):
        calls = []

        class Model:
            def predict_words(self, **kwargs):
                calls.append(kwargs)
                if "input_sequence" in kwargs:
                    raise Cancelled
                return completions("lo")()

        with patch.dict(sys.modules, self.textslinger_types()):
            replies = self.run_requests(Model(), [
                {"id": 1, "before": "", "prefix": "hel", "keys": [["h", 0, 0], ["e", 1, 0], ["l", 2, 0]]}])
        self.assertEqual(replies[1], {"id": 1, "words": ["hello"]})
        self.assertEqual(["input_sequence" in call for call in calls], [True, False])
        # The scope cancels once the budget has passed, and not before.
        is_cancelled = self.scopes[0]
        self.assertFalse(is_cancelled())
        with patch.object(bridge.time, "monotonic", return_value=float("inf")):
            self.assertTrue(is_cancelled())

    def test_a_word_after_punctuation_is_only_completed(self):
        calls = []
        keys = [["h", 0, 0], ["e", 1, 0], ["r", 2, 0], ["l", 3, 0]]
        with patch.dict(sys.modules, self.textslinger_types()):
            replies = self.run_requests(self.nearby_model(calls), [
                {"id": 1, "before": "(", "prefix": "hrl", "keys": keys},
                {"id": 2, "before": "he said '", "prefix": "hrl", "keys": keys},
                {"id": 3, "before": "well-", "prefix": "hrl", "keys": keys}])
        self.assertEqual([r["words"] for r in replies[1:-1]], [["hrly"]] * 3)
        self.assertTrue(all("input_sequence" not in call for call in calls))

    def test_nearby_keys_turn_each_press_into_likely_keys(self):
        calls = []
        keys = [["q", 0, 0], ["w", 1, 0], ["e", 2, 0], ["r", 3, 0], ["t", 4, 0], ["y", 5, 0],
                ["a", 0.25, 1], ["s", 1.25, 1], ["d", 2.25, 1], ["f", 3.25, 1], ["g", 4.25, 1],
                ["h", 5.25, 1], ["j", 6.25, 1], ["k", 7.25, 1], ["l", 8.25, 1], ["p", 9, 0],
                ["u", 6, 0], ["i", 7, 0], ["o", 8, 0], ["n", 5.75, 2], ["b", 4.75, 2]]
        with patch.dict(sys.modules, self.textslinger_types()):
            replies = self.run_requests(self.nearby_model(calls), [
                {"id": 1, "before": "Can you ", "prefix": "HRL", "keys": keys}])
        self.assertEqual(replies[1], {"id": 1, "words": ["help"]})
        call = calls[0]
        # The context is the text before the word; the word is the presses.
        self.assertEqual(call["left_context"], "can you ")
        self.assertEqual(len(call["input_sequence"]), 3)
        press = dict(call["input_sequence"][0].alternatives)
        self.assertEqual(press["h"], 0.0)
        self.assertLess(press["g"], press["h"])
        self.assertIn("y", press)
        self.assertNotIn("q", press)
        self.assertNotIn("p", press)

    def test_short_or_unplaced_prefixes_are_only_completed(self):
        calls = []
        keys = [["h", 0, 0], ["e", 1, 0]]
        with patch.dict(sys.modules, self.textslinger_types()):
            replies = self.run_requests(self.nearby_model(calls), [
                {"id": 1, "before": "", "prefix": "h", "keys": keys},
                {"id": 2, "before": "", "prefix": "hex", "keys": keys},
                {"id": 3, "before": "", "prefix": "he'", "keys": keys},
                {"id": 4, "before": "", "prefix": "he", "keys": []}])
        self.assertEqual([r["words"] for r in replies[1:-1]], [["hy"], ["hexy"], ["he'y"], ["hey"]])
        self.assertTrue(all("input_sequence" not in call for call in calls))

    def cased_model(self, calls, channel=("money", "Money", "month", "Monday", "monkey", "mon"),
                    completion="ey"):
        class Model:
            def predict_words(self, **kwargs):
                calls.append(kwargs)
                if "input_sequence" in kwargs:
                    return SimpleNamespace(top=lambda n: [SimpleNamespace(word=w) for w in channel][:n])
                return completions(completion, "EY", "ey")()

        return Model()

    def test_a_cased_model_keeps_case_and_lets_a_letter_mean_its_capital(self):
        calls = []
        with patch.dict(sys.modules, self.textslinger_types()):
            replies = self.run_requests(self.cased_model(calls), [
                {"id": 1, "before": "See you on ", "prefix": "mon"},
                {"id": 2, "before": "", "prefix": "i"}], cased=True)
        # Case variants of one word share a slot, the first one kept.
        self.assertEqual(replies[1], {"id": 1, "words": ["money", "month", "Monday", "monkey", "mon"]})
        # The second channel search leaves no word that continues "i", so
        # plain completion tops it up.
        first, second, top_up = calls
        self.assertNotIn("input_sequence", top_up)
        self.assertEqual(first["left_context"], "See you on ")
        self.assertFalse(first["predict_lower"])
        self.assertEqual(first["word_spelling_characters"], bridge.CASED_SPELLING)
        self.assertEqual(first["nbest"], bridge.CASED_CANDIDATES)
        press = dict(first["input_sequence"][0].alternatives)
        self.assertEqual(press, {"m": 0.0, "M": bridge.OTHER_CASE})
        # Nothing before the word is the middle of a sentence, never a start.
        self.assertEqual(second["left_context"], bridge.MID_SENTENCE)
        self.assertEqual(dict(second["input_sequence"][0].alternatives), {"i": 0.0, "I": bridge.OTHER_CASE})

    def test_a_case_only_search_keeps_continuations_and_tops_them_up(self):
        calls = []
        model = self.cased_model(calls, channel=("can't", "cant", "can", "Can't", "cat"),
                                 completion="t")
        with patch.dict(sys.modules, self.textslinger_types()):
            replies = self.run_requests(model, [{"id": 1, "before": "I ", "prefix": "can'"}], cased=True)
        # The channel's "cant", "can" and "cat" do not continue "can'", and
        # "Can't" is "can't" again. Completion's "can't" and "can'ey" are
        # repeats too, so it adds only "can'EY".
        self.assertEqual(replies[1], {"id": 1, "words": ["can't", "can'EY"]})
        self.assertEqual(["input_sequence" in call for call in calls], [True, False])

    def test_a_cased_model_with_nearby_keys_offers_both_cases_of_each_key(self):
        calls = []
        keys = [["h", 0, 0], ["j", 1, 0], ["e", 5, 0]]
        with patch.dict(sys.modules, self.textslinger_types()):
            replies = self.run_requests(self.cased_model(calls), [
                {"id": 1, "before": "", "prefix": "He", "keys": keys}], cased=True)
        press = dict(calls[0]["input_sequence"][0].alternatives)
        self.assertEqual(set(press), {"H", "h", "J", "j"})
        self.assertEqual(press["H"], 0.0)
        self.assertEqual(press["h"], bridge.OTHER_CASE)
        self.assertLess(press["j"], press["J"])
        # With nearby keys a word may replace the prefix, so the channel's
        # words are kept whether or not they continue "He", and nothing is
        # topped up.
        self.assertEqual(replies[1], {"id": 1, "words": ["money", "month", "Monday", "monkey", "mon"]})
        self.assertEqual(len(calls), 1)

    def test_a_cased_model_only_completes_long_or_unspaced_prefixes(self):
        calls = []
        with patch.dict(sys.modules, self.textslinger_types()):
            replies = self.run_requests(self.cased_model(calls), [
                {"id": 1, "before": "(", "prefix": "Mon"},
                {"id": 2, "before": "", "prefix": "internati"}], cased=True)
        self.assertTrue(all("input_sequence" not in call for call in calls))
        self.assertEqual([c["left_context"] for c in calls], ["(Mon", " internati"])
        self.assertTrue(all(c["predict_lower"] is False for c in calls))
        # The typed prefix keeps its case; "ey" and "EY" are one word.
        self.assertEqual(replies[1], {"id": 1, "words": ["Money"]})

    def test_a_cased_model_offers_first_words_in_their_mid_sentence_case(self):
        calls = []

        class Model:
            def predict_words(self, **kwargs):
                calls.append(kwargs)
                if kwargs["left_context"] == "":
                    words = ["I", "The", "You", "I'm", "the", "If", "So"]
                else:
                    # Mid-sentence, most likely first: "i" ranks below "I".
                    words = ["the", "you", "I", "if", "I'm", "i"]
                return SimpleNamespace(top=lambda n: [SimpleNamespace(word=w) for w in words][:n])

        with patch.dict(sys.modules, self.textslinger_types()):
            replies = self.run_requests(Model(), [
                {"id": 1, "before": "", "prefix": ""},
                {"id": 2, "before": " ", "prefix": ""}], cased=True)
        # "The", "You" and "If" are likelier lowercase mid-sentence; "I" and
        # "I'm" are not, and "So" is not among the mid-sentence words at all.
        # "the" repeats "the", so it takes no slot.
        self.assertEqual(replies[1], {"id": 1, "words": ["I", "the", "you", "I'm", "if"]})
        self.assertEqual(replies[2], {"id": 2, "words": ["I", "the", "you", "I'm", "if"]})
        middle, sentence_start = calls[:2]
        self.assertEqual((sentence_start["nbest"], middle["nbest"]),
                         (bridge.CASED_CANDIDATES, bridge.FIRST_WORDS_CASES))
        self.assertEqual(middle["left_context"], bridge.MID_SENTENCE)
        self.assertTrue(all(c["predict_lower"] is False and "input_sequence" not in c for c in calls))

    def test_a_cased_search_past_its_budget_falls_back_to_completion(self):
        calls = []

        class Model:
            def predict_words(self, **kwargs):
                calls.append(kwargs)
                if "input_sequence" in kwargs:
                    raise Cancelled
                return completions("n")()

        with patch.dict(sys.modules, self.textslinger_types()):
            replies = self.run_requests(Model(), [{"id": 1, "before": "", "prefix": "i"}], cased=True)
        self.assertEqual(replies[1], {"id": 1, "words": ["in"]})
        self.assertEqual(calls[1]["left_context"], " i")

    def test_malformed_keys_are_rejected_before_model_call(self):
        for keys in ({}, [["h", 0]], [["h", 0, 0], ["h", 1, 0]], [["H", 0, 0]], [["1", 0, 0]],
                     [["h", True, 0]], [["h", "0", 0]], [["h", float("nan"), 0]],
                     [["h", float("inf"), 0]], [["'", 0, 0]], [["", 0, 0]],
                     [[c, 0, 0] for c in bridge.LETTERS] + [["a", 0, 0]]):
            source = io.BytesIO()
            bridge.send(source, {"id": 1, "before": "", "prefix": "he", "keys": keys})
            source.seek(0)
            with self.assertRaises(ValueError, msg=repr(keys)):
                bridge.serve(None, source, io.BytesIO())
        # An integer too large for a float.
        for raw in (b'{"id": 1, "before": "", "prefix": "he", "keys": [["h", 1' + b"0" * 400 + b', 0]]}',):
            source = io.BytesIO(struct.pack("<I", len(raw)) + raw)
            with self.assertRaises(ValueError, msg=repr(keys)):
                bridge.serve(None, source, io.BytesIO())

    def test_watchdog_covers_requests_but_not_idle_waiting(self):
        source = io.BytesIO()
        bridge.send(source, {"id": 1, "before": "", "prefix": "2"})
        boundary = source.tell()
        bridge.send(source, {"shutdown": True})
        checks = {0: 0, boundary: 1}
        with patch.object(bridge.threading, "Timer") as timer:
            class CheckedInput(io.BytesIO):
                def read(self, count):
                    if self.tell() in checks and timer.call_count != checks[self.tell()]:
                        raise AssertionError("watchdog started while idle")
                    return super().read(count)
            bridge.serve(None, CheckedInput(source.getvalue()), io.BytesIO())
            self.assertEqual(timer.call_count, 2)
            self.assertEqual(timer.call_args.args[0], bridge.REQUEST_WATCHDOG_SECONDS)


class Runtime(unittest.TestCase):
    @staticmethod
    def write_manifest(runtime, **manifest):
        values = {"format_version": 1, "model": "model/m.kenlm", "model_alphabet": "ab "}
        values.update(manifest)
        (Path(runtime) / "manifest.json").write_text(json.dumps(values), encoding="utf-8")

    @staticmethod
    def write_runtime(directory, **manifest):
        runtime = Path(directory)
        (runtime / "model").mkdir()
        (runtime / "model/m.kenlm").write_bytes(b"model")
        Runtime.write_manifest(runtime, **manifest)
        return runtime

    def test_manifest_may_name_a_neural_model_inside_the_runtime(self):
        with tempfile.TemporaryDirectory() as directory:
            runtime = self.write_runtime(directory)
            self.assertIsNone(bridge.runtime_neural(runtime))
            self.write_manifest(runtime, neural={"model": "model/neural", "words": "model/words.tsv"})
            self.assertEqual(bridge.runtime_neural(runtime),
                             (runtime / "model/neural", runtime / "model/words.tsv"))
            for entry in ({"model": "../x", "words": "w"}, {"model": "m"}, {"model": 1, "words": "w"}, []):
                self.write_manifest(runtime, neural=entry)
                with self.assertRaises(ValueError, msg=repr(entry)):
                    bridge.runtime_neural(runtime)

    def test_manifest_gives_model_and_alphabet(self):
        with tempfile.TemporaryDirectory() as directory:
            runtime = self.write_runtime(directory)
            path, alphabet = bridge.runtime_model(runtime)
            self.assertEqual(path, runtime / "model/m.kenlm")
            self.assertEqual(alphabet, ("a", "b", " "))

    def test_manifest_must_be_understood_and_stay_inside_the_runtime(self):
        for manifest in ({"format_version": 2}, {"model": "../outside.kenlm"}):
            with tempfile.TemporaryDirectory() as directory:
                runtime = self.write_runtime(directory, **manifest)
                with self.assertRaises(ValueError, msg=repr(manifest)):
                    bridge.runtime_model(runtime)

    def test_missing_model_is_rejected_before_import(self):
        with tempfile.TemporaryDirectory() as directory:
            with patch.dict(sys.modules, {"textslinger": None}):
                with self.assertRaises(FileNotFoundError):
                    bridge.load_model(Path(directory) / "missing.kenlm", ("a",))

    def test_loading_passes_the_alphabet_and_warms_up_with_the_serving_settings(self):
        calls = []
        created = []

        def model_class(path, model_alphabet):
            created.append((path, model_alphabet))
            return SimpleNamespace(predict_words=lambda **kwargs: (
                calls.append(kwargs) or SimpleNamespace(top=lambda n: ["ready"])))

        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "m.kenlm"
            path.write_bytes(b"model")
            with patch.dict(sys.modules, {"textslinger": SimpleNamespace(NGramLanguageModel=model_class)}):
                bridge.load_model(path, ("a", " "))
        self.assertEqual(created, [(str(path), ("a", " "))])
        self.assertEqual(calls[0]["word_spelling_characters"], bridge.SPELLING)
        self.assertEqual(calls[0]["word_ending_characters"], (" ",))
        self.assertEqual(calls[0]["nbest"], 5)
        self.assertTrue(calls[0]["predict_lower"])

    def test_a_model_with_capitals_is_cased(self):
        self.assertTrue(bridge.is_cased(tuple("abcABC' ")))
        self.assertFalse(bridge.is_cased(tuple("!',. ?abc")))
        calls = []

        def model_class(path, model_alphabet):
            return SimpleNamespace(predict_words=lambda **kwargs: (
                calls.append(kwargs) or SimpleNamespace(top=lambda n: ["ready"])))

        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "m.kenlm"
            path.write_bytes(b"model")
            with patch.dict(sys.modules, {"textslinger": SimpleNamespace(NGramLanguageModel=model_class)}):
                bridge.load_model(path, tuple("aA "))
        self.assertEqual(calls[0]["word_spelling_characters"], bridge.CASED_SPELLING)
        self.assertFalse(calls[0]["predict_lower"])


class FakeHelper:
    """A neural helper process run on a thread: it says it is ready, then
    answers each request with the replies respond(request) gives, which may
    take as long as respond does."""

    def __init__(self, respond, ready=True):
        requests_in, requests_out = os.pipe()
        replies_in, replies_out = os.pipe()
        self.stdin = os.fdopen(requests_out, "wb")
        self.stdout = os.fdopen(replies_in, "rb")
        self.requests = []
        self.killed = False
        self.replies = os.fdopen(replies_out, "wb")
        threading.Thread(target=self.run, args=(os.fdopen(requests_in, "rb"), respond, ready),
                         daemon=True).start()

    def run(self, source, respond, ready):
        try:
            if ready:
                bridge.send(self.replies, READY)
            while True:
                request = bridge.receive(source)
                self.requests.append(request)
                for reply in respond(request):
                    bridge.send(self.replies, reply)
        except (EOFError, OSError, ValueError):
            pass

    def poll(self):
        return 0 if self.killed else None

    def kill(self):
        self.killed = True
        self.replies.close()

    def wait(self):
        return 0


# A ready frame from a helper fast enough to use.
READY = {"ready": True, "speed": 0.1}


def answer(*words):
    return lambda request: [{"id": request["id"], "words": list(words)}]


# The tests' own too-slow marker, so they never turn the app's neural model off.
SLOW_MARKER = Path(tempfile.mkdtemp()) / "too-slow"


def ready_helper(respond, on_request=False):
    """A NeuralHelper for a FakeHelper that has reported ready."""
    process = FakeHelper(respond)
    helper = bridge.NeuralHelper(process, SLOW_MARKER, on_request=on_request)
    wait_for(lambda: helper.status() == "ready")
    return helper, process


def ask(helper, before, prefix):
    """The helper's words, as suggestions() waits for them, or None."""
    if not helper.send(before, prefix):
        return None
    return helper.receive(time.monotonic() + bridge.NEURAL_BUDGET_SECONDS + bridge.NEURAL_GRACE_SECONDS)


def wait_for(condition, seconds=5):
    end = time.monotonic() + seconds
    while not condition():
        if time.monotonic() > end:
            raise AssertionError("condition not reached")
        time.sleep(0.01)


class NeuralHelperClient(unittest.TestCase):
    def test_loading_then_ready_then_answers_with_a_budget(self):
        process = FakeHelper(answer("day", "time"), ready=False)
        helper = bridge.NeuralHelper(process, SLOW_MARKER)
        self.assertEqual(helper.status(), "loading")
        self.assertIsNone(ask(helper, "Have a nice ", ""))
        self.assertEqual(process.requests, [])
        bridge.send(process.replies, READY)
        wait_for(lambda: helper.status() == "ready")
        self.assertEqual(ask(helper, "Hi. Have a nice ", "d"), ["day", "time"])
        self.assertEqual(process.requests, [{"id": 1, "before": "Hi. Have a nice ", "prefix": "d",
                                             "budget": bridge.NEURAL_BUDGET_SECONDS, "shown": []}])

    def setUp(self):
        SLOW_MARKER.unlink(missing_ok=True)

    def test_late_answers_count_and_enough_in_a_row_stop_the_helper_for_a_day(self):
        helper, process = ready_helper(lambda request: [{"id": request["id"], "late": True}])
        for _ in range(bridge.NEURAL_MISSES - 1):
            self.assertIsNone(ask(helper, "", "a"))
            self.assertEqual(helper.status(), "ready")
        self.assertFalse(SLOW_MARKER.exists())
        self.assertIsNone(ask(helper, "", "a"))
        self.assertEqual(helper.status(), "unavailable")
        self.assertTrue(process.killed)
        # The next bridge, as after the keyboard closes, does not start one.
        launched = []
        with tempfile.TemporaryDirectory() as directory:
            runtime = Runtime.write_runtime(directory, neural={"model": "model/n", "words": "model/w"})
            later = bridge.NeuralHelper.start(runtime, launched.append, slow_marker=SLOW_MARKER)
            self.assertEqual((later.status(), launched), ("unavailable", []))
            # A day later it is tried again.
            day = time.time() - bridge.NEURAL_SLOW_SECONDS - 1
            os.utime(SLOW_MARKER, (day, day))
            bridge.NeuralHelper.start(runtime, lambda runtime: launched.append(runtime) or FakeHelper(answer()),
                                      slow_marker=SLOW_MARKER)
            self.assertEqual(launched, [runtime])

    def slow_start(self, ready):
        process = FakeHelper(answer(), ready=False)
        helper = bridge.NeuralHelper(process, SLOW_MARKER)
        bridge.send(process.replies, ready)
        wait_for(lambda: helper.status() == "unavailable")
        self.assertTrue(process.killed)

    def test_a_malformed_ready_stops_the_helper_without_a_verdict(self):
        for ready in ({"ready": True}, {"ready": True, "speed": "fast"}, {"ready": True, "speed": -1}):
            self.slow_start(ready)
            self.assertFalse(SLOW_MARKER.exists(), ready)

    def test_a_helper_used_on_request_may_start_slower(self):
        speed = (bridge.NEURAL_SPEED_SECONDS + bridge.ON_REQUEST_SPEED_SECONDS) / 2
        try:
            for on_request, status in ((False, "unavailable"), (True, "ready")):
                process = FakeHelper(answer(), ready=False)
                helper = bridge.NeuralHelper(process, SLOW_MARKER, on_request=on_request)
                bridge.send(process.replies, {"ready": True, "speed": speed})
                wait_for(lambda: helper.status() == status)
        finally:
            bridge.clear(SLOW_MARKER)

    def test_two_slow_starts_in_a_row_stop_the_helper_for_a_day(self):
        too_slow = {"ready": True, "speed": bridge.NEURAL_SPEED_SECONDS + 0.1}
        with tempfile.TemporaryDirectory() as directory:
            runtime = Runtime.write_runtime(directory, neural={"model": "model/n", "words": "model/w"})

            def start():
                return bridge.NeuralHelper.start(runtime, lambda runtime: FakeHelper(answer(), ready=False),
                                                 slow_marker=SLOW_MARKER)

            # One slow start may have been a busy moment: the next bridge tries again.
            self.slow_start(too_slow)
            self.assertEqual(bridge.marker_state(SLOW_MARKER), bridge.SLOW_START)
            self.assertEqual(start().status(), "loading")
            # A second slow start is the computer.
            self.slow_start(too_slow)
            self.assertEqual(bridge.marker_state(SLOW_MARKER), bridge.TOO_SLOW)
            self.assertEqual(start().status(), "unavailable")
            # A fast start in between forgives an earlier slow one.
            SLOW_MARKER.unlink()
            self.slow_start(too_slow)
            fast = FakeHelper(answer(), ready=False)
            helper = bridge.NeuralHelper(fast, SLOW_MARKER)
            bridge.send(fast.replies, READY)
            wait_for(lambda: helper.status() == "ready")
            self.assertIsNone(bridge.marker_state(SLOW_MARKER))
            self.slow_start(too_slow)
            self.assertEqual(bridge.marker_state(SLOW_MARKER), bridge.SLOW_START)
            # A day-old slow start is forgotten.
            SLOW_MARKER.write_bytes(bridge.SLOW_START)
            day = time.time() - bridge.NEURAL_SLOW_SECONDS - 1
            os.utime(SLOW_MARKER, (day, day))
            self.slow_start(too_slow)
            self.assertEqual(bridge.marker_state(SLOW_MARKER), bridge.SLOW_START)

    def test_a_helper_stuck_on_a_request_is_stopped(self):
        release = threading.Event()
        helper, process = ready_helper(lambda request: release.wait(5) and [])
        with patch.object(bridge, "NEURAL_BUDGET_SECONDS", 0.05):
            self.assertIsNone(ask(helper, "", "w"))
            self.assertFalse(helper.send("", "w"))
            self.assertEqual(helper.status(), "ready")
            with patch.object(bridge.time, "monotonic", return_value=time.monotonic() + bridge.NEURAL_STUCK_SECONDS + 1):
                self.assertFalse(helper.send("", "w"))
        self.assertEqual(helper.status(), "unavailable")
        self.assertTrue(process.killed)
        self.assertEqual(bridge.marker_state(SLOW_MARKER), bridge.SLOW_START)
        release.set()

    def test_a_helper_still_loading_after_its_allowance_is_stopped(self):
        process = FakeHelper(answer(), ready=False)
        helper = bridge.NeuralHelper(process, SLOW_MARKER)
        self.assertEqual(helper.status(), "loading")
        with patch.object(bridge.time, "monotonic", return_value=time.monotonic() + bridge.NEURAL_LOAD_SECONDS + 1):
            self.assertEqual(helper.status(), "unavailable")
        self.assertTrue(process.killed)
        # Once may have been a busy moment, such as a virus scan of the new
        # files; a second time, the model is left off for a day.
        self.assertEqual(bridge.marker_state(SLOW_MARKER), bridge.SLOW_START)
        process = FakeHelper(answer(), ready=False)
        helper = bridge.NeuralHelper(process, SLOW_MARKER)
        with patch.object(bridge.time, "monotonic", return_value=time.monotonic() + bridge.NEURAL_LOAD_SECONDS + 1):
            self.assertEqual(helper.status(), "unavailable")
        self.assertEqual(bridge.marker_state(SLOW_MARKER), bridge.TOO_SLOW)

    def test_an_answer_in_time_forgives_earlier_misses(self):
        replies = iter([[{"late": True}], [{"words": ["ok"]}]] * bridge.NEURAL_MISSES)
        helper, _ = ready_helper(lambda request: [dict(r, id=request["id"]) for r in next(replies)])
        for _ in range(bridge.NEURAL_MISSES):
            self.assertIsNone(ask(helper, "", "o"))
            self.assertEqual(ask(helper, "", "o"), ["ok"])
        self.assertEqual(helper.status(), "ready")

    def test_no_answer_in_time_leaves_the_helper_busy_until_its_answer_arrives(self):
        release = threading.Event()

        def respond(request):
            if request["id"] == 1:
                release.wait(5)
            return [{"id": request["id"], "words": [f"w{request['id']}"]}]

        helper, process = ready_helper(respond)
        with patch.object(bridge, "NEURAL_BUDGET_SECONDS", 0.05):
            self.assertIsNone(ask(helper, "", "w"))
            # Still answering the first request: the second is not sent, and
            # does not count as another miss.
            self.assertIsNone(ask(helper, "", "w"))
            self.assertEqual((len(process.requests), helper.misses), (1, 1))
            release.set()
            wait_for(lambda: helper.status() == "ready" and helper.pending is None)
            self.assertEqual(ask(helper, "", "w"), ["w2"])

    def test_a_malformed_answer_stops_the_helper(self):
        for reply in ({"words": ["a"] * (bridge.SUGGESTIONS + 1)}, {"words": [1]},
                      {"words": ["a"], "extra": True}, {"words": "a"}):
            helper, process = ready_helper(lambda request, reply=reply: [dict(reply, id=request["id"])])
            self.assertIsNone(ask(helper, "", "a"), reply)
            self.assertEqual(helper.status(), "unavailable", reply)
            self.assertTrue(process.killed)

    def test_a_helper_that_exits_is_unavailable(self):
        helper, process = ready_helper(answer("a"))
        process.replies.close()
        wait_for(lambda: helper.status() == "unavailable")
        self.assertIsNone(ask(helper, "", "a"))

    def test_start_needs_a_declared_model_enough_memory_and_a_launch(self):
        launched = []

        def launch(runtime):
            launched.append(runtime)
            return FakeHelper(answer())

        with tempfile.TemporaryDirectory() as directory:
            runtime = Runtime.write_runtime(directory)
            self.assertIsNone(bridge.NeuralHelper.start(runtime, launch, slow_marker=SLOW_MARKER))
            runtime = Path(directory)
            for neural_entry in ({"model": "../outside", "words": "w.tsv"}, {"model": "m"}, "m"):
                Runtime.write_manifest(runtime, neural=neural_entry)
                self.assertEqual(bridge.NeuralHelper.start(runtime, launch, slow_marker=SLOW_MARKER).status(),
                                 "unavailable")
            Runtime.write_manifest(runtime, neural={"model": "model/neural", "words": "model/words.tsv"})
            low = bridge.NeuralHelper.start(runtime, launch, memory=lambda: bridge.NEURAL_MIN_MEMORY - 1,
                                            slow_marker=SLOW_MARKER)
            self.assertEqual(low.status(), "unavailable")
            self.assertEqual(launched, [])

            def fails(runtime):
                raise OSError

            self.assertEqual(bridge.NeuralHelper.start(runtime, fails, slow_marker=SLOW_MARKER).status(),
                             "unavailable")
            # Windows on Arm and macOS before 14: no helper there.
            arm = bridge.NeuralHelper.start(runtime, launch, slow_marker=SLOW_MARKER, unsupported=lambda: True)
            self.assertEqual((arm.status(), launched), ("unsupported", []))
            unknown = bridge.NeuralHelper.start(runtime, launch, memory=lambda: None, slow_marker=SLOW_MARKER)
            self.assertEqual(launched, [runtime])
            wait_for(lambda: unknown.status() == "ready")
            # Too slow to follow typing does not rule out being asked.
            bridge.mark(SLOW_MARKER, bridge.TOO_SLOW)
            try:
                for on_request, status in ((False, "unavailable"), (True, "ready")):
                    helper = bridge.NeuralHelper.start(runtime, launch, slow_marker=SLOW_MARKER,
                                                       on_request=on_request)
                    wait_for(lambda: helper.status() == status)
                bridge.mark(helper.slow_marker, bridge.TOO_SLOW)
                self.assertEqual(bridge.NeuralHelper.start(runtime, launch, slow_marker=SLOW_MARKER,
                                                           on_request=True).status(), "unavailable")
            finally:
                bridge.clear(SLOW_MARKER)
                bridge.clear(helper.slow_marker)


class NeuralSuggestions(Serving):
    def test_refinement_never_waits_or_counts_an_early_poll_as_a_miss(self):
        helper, _ = ready_helper(lambda request: [])
        request = {"id": 1, "before": "That is ", "prefix": "co", "refine": True}
        replies = self.run_requests(self.ngram([]), [request, {"poll": 1},
                                    dict(request, id=2, prefix="ca")], neural=helper)
        self.assertEqual(replies[1:-1], [{"id": 1, "words": ["cop"], "pending": True},
                                        {"id": 1, "pending": True}, {"id": 2, "words": ["cap"]}])
        self.assertEqual(helper.misses, 0)

    def test_refinement_returns_only_changed_words_and_expires(self):
        for word, expected in (("cool", ["cool", "cop"]), ("cop", [])):
            helper, _ = ready_helper(answer(word))
            pending = bridge.suggestions(self.ngram([]), "That is ", "co", neural=helper, refine=True)
            wait_for(lambda: not helper.replies.empty())
            self.assertEqual(pending.result(wait=False), expected)
            helper.stop()
        helper, _ = ready_helper(lambda request: [])
        pending = bridge.suggestions(self.ngram([]), "That is ", "co", neural=helper, refine=True)
        budget_end = pending.start + bridge.NEURAL_BUDGET_SECONDS
        with patch.object(bridge.time, "monotonic", return_value=budget_end) as clock:
            with self.assertRaises(queue.Empty):
                pending.result(wait=False)
            self.assertEqual(helper.misses, 0)
            clock.return_value += bridge.NEURAL_GRACE_SECONDS
            self.assertEqual(pending.result(wait=False), [])
        self.assertEqual(helper.misses, 1)
        helper.stop()

    def test_a_helper_used_on_request_answers_only_when_asked_for_more(self):
        helper, process = ready_helper(answer("cool", "cost"), on_request=True)
        source, replies_in, replies_out = queue.Queue(), *os.pipe()
        target, replies = os.fdopen(replies_out, "wb"), os.fdopen(replies_in, "rb")

        def ask_bridge(request):
            source.put(request)
            return bridge.receive(replies)

        typed = {"id": 1, "before": "That is ", "prefix": "co"}
        with patch.object(bridge, "receive", lambda stream: source.get() if stream is source else bridge_receive(stream)):
            thread = threading.Thread(target=bridge.serve, args=(self.ngram([]), source, target, False, helper),
                                      daemon=True)
            thread.start()
            self.assertEqual(bridge.receive(replies), {"ready": True})
            # Ordinary requests, waiting for the neural model or not, never use it.
            for change in ({}, {"refine": True}):
                self.assertEqual(ask_bridge(dict(typed, **change)), {"id": 1, "words": ["cop"]})
            self.assertEqual(process.requests, [])
            self.assertEqual(ask_bridge(dict(typed, id=2, more=["cop"])), {"id": 2, "words": [], "pending": True})
            end = time.monotonic() + 5
            while (reply := ask_bridge({"poll": 2})) == {"id": 2, "pending": True} and time.monotonic() < end:
                time.sleep(0.01)
            # Its words come alone: the n-gram model's were already offered.
            self.assertEqual(reply, {"id": 2, "words": ["cool", "cost"]})
            self.assertEqual(process.requests[0]["shown"], ["cop"])
            self.assertEqual(process.requests[0]["budget"], bridge.ON_REQUEST_BUDGET_SECONDS)
            # Nothing to read, or the middle of a word: there is nothing to wait for.
            for before in ("", " ", "well-"):
                self.assertEqual(ask_bridge(dict(typed, id=3, before=before, more=[])), {"id": 3, "words": []})
            self.assertEqual(ask_bridge({"shutdown": True}), {"stopped": True})
            thread.join(5)

    def test_more_words_allow_longer_than_typing_does_and_then_give_up(self):
        self.assertLess(bridge.ON_REQUEST_BUDGET_SECONDS + bridge.NEURAL_GRACE_SECONDS, bridge.NEURAL_STUCK_SECONDS)
        self.assertLessEqual(bridge.ON_REQUEST_BUDGET_SECONDS, neural.MAX_BUDGET)
        helper, _ = ready_helper(lambda request: [], on_request=True)
        more = bridge.more_words("That is ", "co", ["cop"], helper)
        with patch.object(bridge.time, "monotonic") as clock:
            clock.return_value = more.start + bridge.ON_REQUEST_BUDGET_SECONDS
            with self.assertRaises(queue.Empty):
                more.result(wait=False)
            clock.return_value += bridge.NEURAL_GRACE_SECONDS
            self.assertIsNone(more.result(wait=False))
        # Still busy with that request, then stopped, then never there.
        self.assertIsNone(bridge.more_words("That is ", "co", [], helper))
        helper.stop()
        self.assertIsNone(bridge.more_words("That is ", "co", [], helper))
        self.assertEqual(self.run_requests(None, [{"id": 1, "before": "That is ", "prefix": "", "more": []}])[1],
                         {"id": 1, "late": True})

    def test_finding_no_more_words_is_not_being_late(self):
        for respond, words in ((answer(), []), (lambda request: [{"id": request["id"], "late": True}], None)):
            helper, _ = ready_helper(respond, on_request=True)
            more = bridge.more_words("That is ", "co", [], helper)
            self.assertEqual(more.result(wait=True), words)
            helper.stop()

    def test_malformed_more_requests_are_refused(self):
        for more in ("cop", [1], ["a"] * (bridge.MORE_LIMIT + 1)):
            with self.assertRaises(ValueError):
                self.run_requests(self.ngram([]), [{"id": 1, "before": "a ", "prefix": "", "more": more}])

    def ngram(self, calls):
        class Model:
            def predict_words(self, **kwargs):
                calls.append(kwargs)
                if "input_sequence" in kwargs:
                    return SimpleNamespace(top=lambda n: [SimpleNamespace(word="help")])
                return completions("p")()

        return Model()

    def test_the_helper_reads_every_sentence_and_the_ngram_model_adds_a_correction(self):
        calls = []
        helper, process = ready_helper(answer("hwlp", "hello", "how"))
        keys = [["h", 0, 0], ["w", 1, 0], ["l", 2, 0], ["e", 1, 1]]
        with patch.dict(sys.modules, self.textslinger_types()):
            words = bridge.suggestions(self.ngram(calls), "Hi. Can you ", "hwl", bridge.key_positions(keys),
                                       True, helper)
        self.assertEqual(words, ["hwlp", "hello", "how", "help"])
        self.assertEqual(process.requests[0]["before"], "Hi. Can you ")
        # The n-gram model reads only the current sentence.
        self.assertEqual(calls[0]["left_context"], " Can you ")

    def test_without_an_answer_the_ngram_model_answers_for_the_current_sentence(self):
        calls = []
        helper, _ = ready_helper(lambda request: [{"id": request["id"], "late": True}])
        words = bridge.suggestions(self.ngram(calls), "Hi. I would like a co", "", None, False, helper)
        self.assertEqual(words, [])
        words = bridge.suggestions(self.ngram(calls), "Hi. I would like a ", "co", None, False, helper)
        self.assertEqual(words, ["cop"])
        self.assertEqual(calls[-1]["left_context"], " i would like a co")

    def test_few_neural_words_are_topped_up_from_the_ngram_model(self):
        calls = []
        helper, _ = ready_helper(answer("cool"))
        with patch.dict(sys.modules, self.textslinger_types()):
            words = bridge.suggestions(self.ngram(calls), "That is ", "co", None, True, helper)
        self.assertEqual(words, ["cool", "cop"])

    def test_with_nothing_typed_the_ngram_model_offers_first_words(self):
        calls = []
        helper, process = ready_helper(answer("the"))
        for before in ("", " ", "\n"):
            bridge.suggestions(self.ngram(calls), before, "", None, False, helper)
            bridge.suggestions(self.ngram(calls), before, "ho", None, False, helper)
        self.assertEqual(process.requests, [])
        bridge.suggestions(self.ngram(calls), "Done. ", "", None, False, helper)
        self.assertEqual(len(process.requests), 1)

    def test_a_request_that_ran_long_counts_against_the_helper(self):
        helper, _ = ready_helper(answer("cool"))
        words = bridge.suggestions(self.ngram([]), "That is ", "co", None, False, helper)
        self.assertEqual((words, helper.misses), (["cool", "cop"], 0))
        with patch.object(bridge, "NEURAL_SLOW_REQUEST_SECONDS", -1.0):
            words = bridge.suggestions(self.ngram([]), "That is ", "co", None, False, helper)
        # Its words are still shown.
        self.assertEqual((words, helper.misses), (["cool", "cop"], 1))

    def test_a_line_break_or_tab_counts_as_a_space(self):
        calls = []
        helper, process = ready_helper(answer("day"))
        bridge.suggestions(self.ngram(calls), "Hi.\nHave a\tnice\t", "", None, False, helper)
        self.assertEqual(process.requests[0]["before"], "Hi. Have a nice ")
        # The n-gram model still gets only the sentence after the line break.
        self.assertEqual(calls[0]["left_context"], "have a nice ")

    def test_the_ngram_answer_is_worked_out_while_the_helper_answers(self):
        slow = 0.3

        class SlowModel:
            def predict_words(self, **kwargs):
                time.sleep(slow)
                return completions("p")()

        def late(request):
            time.sleep(bridge.NEURAL_BUDGET_SECONDS + 1)
            return [{"id": request["id"], "late": True}]

        for respond, expected in ((answer("cool"), ["cool", "cop"]), (late, ["cop"])):
            helper, _ = ready_helper(respond)
            start = time.monotonic()
            words = bridge.suggestions(SlowModel(), "That is ", "co", None, False, helper)
            elapsed = time.monotonic() - start
            self.assertEqual(words, expected)
            # Never the helper's wait plus the n-gram time.
            self.assertLess(elapsed, bridge.NEURAL_BUDGET_SECONDS + bridge.NEURAL_GRACE_SECONDS + 0.2)
        # A prompt helper answer arrives while the n-gram model works.
        helper, _ = ready_helper(answer("cool"))
        start = time.monotonic()
        bridge.suggestions(SlowModel(), "That is ", "co", None, False, helper)
        self.assertLess(time.monotonic() - start, 2 * slow)

    def test_a_word_after_punctuation_goes_to_the_ngram_model(self):
        calls = []
        helper, process = ready_helper(answer("x"))
        for before in ("she is well-", 'he said "', "Done."):
            bridge.suggestions(self.ngram(calls), before, "kn", None, False, helper)
        self.assertEqual(process.requests, [])
        self.assertEqual(len(calls), 3)

    def test_status_requests_and_shutdown_stop_the_helper(self):
        helper, process = ready_helper(answer())
        source, target = io.BytesIO(), io.BytesIO()
        for request in ({"neural": True}, {"shutdown": True}):
            bridge.send(source, request)
        source.seek(0)
        bridge.serve(None, source, target, True, helper)
        target.seek(0)
        self.assertEqual([bridge.receive(target) for _ in range(3)],
                         [{"ready": True}, {"neural": "ready"}, {"stopped": True}])
        self.assertTrue(process.killed)
        replies = self.run_requests(None, [{"neural": True}])
        self.assertEqual(replies[1], {"neural": "absent"})

    def test_switchify_going_away_stops_the_helper(self):
        helper, process = ready_helper(answer())
        with self.assertRaises(EOFError):
            bridge.serve(None, io.BytesIO(), io.BytesIO(), True, helper)
        self.assertTrue(process.killed)


class NeuralProcess(unittest.TestCase):
    def test_windows_on_arm_and_macos_before_14_are_unsupported(self):
        cases = [(False, None, False), (True, None, True), (False, (13, 7, 2), True), (False, (14,), False),
                 (False, (14, 0), False), (False, (15, 1), False)]
        for emulated, version, expected in cases:
            with (self.subTest(emulated=emulated, version=version),
                  patch.object(bridge, "emulated_on_arm", lambda: emulated),
                  patch.object(bridge, "macos_version", lambda: version)):
                self.assertEqual(neural_unsupported(), expected)

    def test_macos_version_reads_numbers_only_on_macos(self):
        with patch.object(bridge.sys, "platform", "win32"):
            self.assertIsNone(bridge.macos_version())
        with patch.object(bridge.sys, "platform", "darwin"):
            # "10.16" is what macOS 11 and later report in compatibility mode.
            for release, expected in (("14.5", (14, 5)), ("13.6.1", (13, 6, 1)), ("10.16", (10, 16)), ("", None)):
                with (self.subTest(release=release),
                      patch("platform.mac_ver", return_value=(release, ("", "", ""), "arm64"))):
                    self.assertEqual(bridge.macos_version(), expected)

    @unittest.skipUnless(os.name == "nt", "asks Windows which computer it runs on")
    def test_windows_says_which_computer_it_runs_on(self):
        # The real call: a failed one would read as "not emulated" everywhere.
        self.assertIn(bridge.native_machine(), (bridge.IMAGE_FILE_MACHINE_AMD64, bridge.IMAGE_FILE_MACHINE_ARM64))

    def test_the_helper_starts_in_isolated_mode_beside_the_bridge(self):
        # -I leaves the script's folder off sys.path; the helper must still
        # find bridge.py, which it needs before parsing its arguments.
        result = subprocess.run([sys.executable, "-I", "-B", str(BRIDGE.with_name("neural.py")), "--help"],
                                capture_output=True, text=True, timeout=60)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("--runtime", result.stdout)


class FakeNeuralModel:
    """Next words for an empty prefix, and completions keyed by the text
    after the last space."""

    def __init__(self, next_words, completions=None):
        self.next = next_words
        self.completions = completions or {}
        self.calls = []

    def predict_words(self, left_context, nbest, **kwargs):
        self.calls.append(left_context)
        word = left_context.rsplit(" ", 1)[-1]
        words = self.completions.get(word, []) if word else self.next
        items = [SimpleNamespace(word=w, replacement=SimpleNamespace(text=w[len(word):])) for w in words]
        return SimpleNamespace(top=lambda n: items[:n])


KNOWN = {"I": -1.6, "i": -3.2, "I'm": -2.5, "it": -2.0, "is": -2.1, "what": -2.7, "What": -2.9,
         "John": -4.3, "john": -5.6, "Paris": -4.7, "paris": -6.0, "party": -4.0, "park": -4.1,
         "Parker": -5.0, "u": -4.3, "day": -2.9, "date": -3.9}


class NeuralModel(unittest.TestCase):
    def test_typed_letters_match_next_words_in_any_case_from_the_word_list(self):
        model = FakeNeuralModel(["I", "it", "u", "itx", "is", "I'm"])
        helper = neural.Neural(model, KNOWN)
        self.assertEqual(neural.suggest(helper, "and then ", "i"), ["I", "it", "is", "I'm"])

    def test_words_already_shown_are_left_out_in_any_case_and_replaced(self):
        model = FakeNeuralModel(["I", "it", "is", "what"], {"i": ["it", "is"]})
        helper = neural.Neural(model, KNOWN)
        self.assertEqual(neural.suggest(helper, "and then ", "", ["i", "IT"]), ["is", "what"])
        self.assertEqual(neural.suggest(helper, "and then ", "i", ["it", "is"]), ["I"])

    def test_completions_fill_the_rest_and_lowercase_names_get_their_capital(self):
        model = FakeNeuralModel([], {"par": ["party", "park", "parx"], "Par": ["Paris", "Parker", "Party"],
                                     "paris": ["paris"], "Paris": ["Paris"]})
        helper = neural.Neural(model, KNOWN)
        self.assertEqual(neural.suggest(helper, "we went to ", "par"), ["party", "Paris", "park", "Parker"])
        self.assertEqual(neural.suggest(helper, "we went to ", "paris"), ["Paris"])
        # A capitalised prefix is only completed as typed, after the next words.
        model.calls.clear()
        neural.suggest(neural.Neural(model, KNOWN), "we went to ", "Par")
        self.assertEqual(model.calls, ["we went to ", "we went to Par"])

    def test_sentence_starts_take_the_mid_sentence_case(self):
        helper = neural.Neural(FakeNeuralModel(["What", "I", "John"]), KNOWN)
        for before in ("", "Done. ", "Hi! "):
            self.assertEqual(neural.suggest(helper, before, ""), ["what", "I", "John"], before)
        self.assertEqual(neural.suggest(helper, "and ", ""), ["What", "I", "John"])

    def test_next_words_are_asked_once_per_context(self):
        model = FakeNeuralModel(["day", "date", "I", "it", "is", "what"])
        helper = neural.Neural(model, KNOWN)
        for prefix in ("", "d", "da"):
            neural.suggest(helper, "Have a nice ", prefix)
        self.assertEqual(model.calls.count("Have a nice "), 1)

    def test_a_prefix_no_word_begins_with_costs_no_model_call(self):
        model = FakeNeuralModel(["day"])
        helper = neural.Neural(model, KNOWN)
        for prefix in ("xq", "dayz", "Jx"):
            self.assertEqual(neural.suggest(helper, "Have a nice ", prefix), [])
        self.assertEqual(model.calls, [])
        self.assertTrue(helper.begins_a_word("Da"))
        self.assertTrue(helper.begins_a_word("paRI"))

    def test_speed_is_the_fastest_of_the_typical_requests(self):
        helper = neural.Neural(FakeNeuralModel(["can"], {"c": ["can"], "th": ["the"]}), {**KNOWN, "can": -2, "the": -1})
        # 0.4 s, 0.5 s and 0.2 s: a busy moment slows only some of them.
        ticks = iter([0.0, 0.4, 1.0, 1.5, 2.0, 2.2])
        self.assertAlmostEqual(neural.speed(helper, clock=lambda: next(ticks)), 0.2)

    def test_unsupported_prefixes_suggest_nothing(self):
        helper = neural.Neural(FakeNeuralModel(["day"]), KNOWN)
        for prefix in ("café", "2", "a-b"):
            self.assertEqual(neural.suggest(helper, "a ", prefix), [])

    def serve(self, helper, requests):
        source, target = queue.Queue(), io.BytesIO()
        for request in requests:
            source.put(request)
        # Something that is not a request ends serving.
        source.put(None)

        @contextlib.contextmanager
        def cancellation_scope(is_cancelled):
            if is_cancelled():
                raise Cancelled
            yield

        modules = {"textslinger.cancellation": SimpleNamespace(cancellation_scope=cancellation_scope),
                   "textslinger.exceptions": SimpleNamespace(PredictionCancelled=Cancelled)}
        with patch.dict(sys.modules, modules), self.assertRaises(ValueError):
            neural.serve(helper, source, target, 0.2)
        target.seek(0)
        replies = []
        while target.tell() < len(target.getvalue()):
            replies.append(bridge.receive(target))
        return replies

    def test_serving_answers_within_the_budget_or_says_it_was_late(self):
        helper = neural.Neural(FakeNeuralModel(["day"]), KNOWN)
        request = {"id": 3, "before": "Have a nice ", "prefix": "", "budget": 0.5, "shown": []}
        self.assertEqual(self.serve(helper, [request]),
                         [{"ready": True, "speed": 0.2}, {"id": 3, "words": ["day"]}])
        self.assertEqual(self.serve(helper, [dict(request, shown=["Day"])])[1], {"id": 3, "words": []})
        with patch.object(neural.time, "monotonic", side_effect=[0.0, 1.0]):
            self.assertEqual(self.serve(helper, [request])[1], {"id": 3, "late": True})

    def test_input_ending_ends_the_helper_even_while_it_loads(self):
        for frames, code in ((b"", 0), (struct.pack("<I", 0), 1)):
            source = io.BytesIO()
            bridge.send(source, {"id": 1})
            source = io.BytesIO(source.getvalue() + frames)
            requests, ended = queue.Queue(), []
            neural.watch_input(source, requests, ended.append)
            self.assertEqual((requests.get_nowait(), ended), ({"id": 1}, [code]))

    def test_malformed_requests_are_refused(self):
        valid = {"id": 1, "before": "", "prefix": "", "budget": 0.5, "shown": ["a"]}
        for change in ({"budget": 0}, {"budget": neural.MAX_BUDGET + 1}, {"budget": "1"}, {"id": 0},
                       {"id": True}, {"before": None}, {"extra": 1}, {"shown": "a"}, {"shown": [1]},
                       {"shown": ["a"] * (bridge.MORE_LIMIT + 1)},
                       {"before": "x" * (bridge.CONTEXT_LIMIT + 1)}):
            with self.assertRaises(ValueError, msg=repr(change)):
                neural.valid_request(dict(valid, **change))
        self.assertEqual(neural.valid_request(valid), (1, "", "", 0.5, ["a"]))

    def test_the_word_list_must_have_a_frequency_on_every_line(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "words.tsv"
            path.write_text("I\t-1.6\nday\t-2.9\n", encoding="utf-8")
            self.assertEqual(neural.read_words(path), {"I": -1.6, "day": -2.9})
            for text in ("I\n", "", "\t-1\n", "I\tx\n"):
                path.write_text(text, encoding="utf-8")
                with self.assertRaises(ValueError, msg=repr(text)):
                    neural.read_words(path)

    @staticmethod
    def fake_torch(seconds, clock, threads=None):
        """A torch whose multiplications at each dtype take seconds[dtype] on
        clock, a list holding the time."""
        def linear(inputs, weights):
            clock[0] += seconds[inputs]

        return SimpleNamespace(set_num_threads=(threads if threads is not None else []).append,
                               float32="fp32", bfloat16="bf16", randn=lambda *shape, dtype: dtype,
                               nn=SimpleNamespace(functional=SimpleNamespace(linear=linear)))

    def test_bf16_is_chosen_only_where_it_is_clearly_faster(self):
        for bf16, faster in ((0.44, True), (0.59, True), (0.61, False), (0.88, False), (3.8, False)):
            clock = [0.0]
            torch = self.fake_torch({"fp32": 1.0, "bf16": bf16}, clock)
            self.assertEqual(neural.bf16_is_faster(torch, clock=lambda: clock[0]), faster, bf16)

    def test_loading_stays_offline_bounds_threads_and_warms_up(self):
        # Apple Silicon keeps fp32 without the check, however fast bf16 is.
        for machine, bf16, precision in (("AMD64", 3.8, "fp32"), ("AMD64", 0.44, "bf16"),
                                         ("x86_64", 0.44, "bf16"), ("arm64", 0.44, "fp32")):
            with self.subTest(machine=machine, bf16=bf16):
                self.check_loading(machine, bf16, precision)

    def check_loading(self, machine, bf16_seconds, precision):
        created, threads, clock = [], [], [0.0]

        def model_class(**kwargs):
            created.append(kwargs)
            return FakeNeuralModel(["day"])

        modules = {
            "torch": self.fake_torch({"fp32": 1.0, "bf16": bf16_seconds}, clock, threads),
            "textslinger": SimpleNamespace(CausalSubwordLanguageModel=model_class,
                                           Device=SimpleNamespace(CPU="cpu"),
                                           Precision=SimpleNamespace(FP32="fp32", BF16="bf16")),
        }
        imported_offline = {}
        real_import = __import__

        def watched_import(name, *args, **kwargs):
            if name in ("torch", "textslinger"):
                imported_offline[name] = (os.environ.get("HF_HUB_OFFLINE"), os.environ.get("TRANSFORMERS_OFFLINE"))
            return real_import(name, *args, **kwargs)

        with tempfile.TemporaryDirectory() as directory:
            runtime = Path(directory)
            (runtime / "model/neural").mkdir(parents=True)
            (runtime / "model/words.tsv").write_text("day\t-2.9\n", encoding="utf-8")
            Runtime.write_manifest(runtime, neural={"model": "model/neural", "words": "model/words.tsv"})
            offline = {"HF_HUB_OFFLINE": "", "TRANSFORMERS_OFFLINE": ""}
            with patch.dict(sys.modules, modules), patch.dict(os.environ, offline), \
                    patch.object(neural.os, "cpu_count", return_value=32), \
                    patch.object(neural.time, "perf_counter", lambda: clock[0]), \
                    patch.object(neural.platform, "machine", return_value=machine), \
                    patch("builtins.__import__", watched_import):
                loaded = neural.load(runtime)
        # Set before the imports, so nothing they do at import reaches the network.
        self.assertEqual(imported_offline, {"torch": ("1", "1"), "textslinger": ("1", "1")})
        self.assertEqual(loaded.known, {"day": -2.9})
        self.assertEqual(threads, [neural.MAX_THREADS])
        # One model, at the precision this processor runs faster.
        self.assertEqual(created, [{"lang_model_name": str(runtime / "model/neural"), "device": "cpu",
                                    "precision": precision, "cache_max_bytes": neural.CACHE_BYTES}])


def fault_bridge(mode):
    """Synthetic peer for the Rust adapter's fault-injection tests."""
    source, target = sys.stdin.buffer, sys.stdout.buffer
    bridge.send(target, {"ready": True})
    if mode == "extra":
        bridge.send(target, {"id": 0, "words": ["couple"]})
    # In "more" mode, each request for more words gets the next of these.
    answers = [None, ["cold"], []]
    while True:
        request = bridge.receive(source)
        if request == {"shutdown": True}:
            bridge.send(target, {"stopped": True})
            return
        if mode == "timeout":
            time.sleep(2.5)
        if mode == "stall":
            time.sleep(10)
        if mode == "refine" and "poll" in request:
            bridge.send(target, {"id": request["poll"], "words": ["cold", "tea"]})
            continue
        if mode == "more":
            if request == {"neural": True}:
                bridge.send(target, {"neural": "ready" if answers else "unavailable"})
                continue
            if "poll" in request:
                bridge.send(target, bridge.answer(request["poll"], answers.pop(0)))
                continue
            if "more" in request:
                bridge.send(target, {"id": request["id"], "words": [], "pending": True})
                continue
        reply = {"id": request["id"], "words": ["coffee"]}
        if mode == "refine" and request.get("refine"):
            reply["pending"] = True
        if mode == "malformed":
            reply["unexpected"] = True
        bridge.send(target, reply)


if __name__ == "__main__":
    if len(sys.argv) >= 3 and sys.argv[1] == "--fault":
        try:
            fault_bridge(sys.argv[2])
        except (EOFError, BrokenPipeError):
            pass
    else:
        unittest.main()
