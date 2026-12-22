//! The worker with the real bundled TextSlinger runtime, and with synthetic
//! faulty peers. Desktop input is always faked; only fixed text is used.
//!
//! The runtime is fetched by `npm run prediction-model`. Where it is missing,
//! as on Linux, the tests that need it report that and pass.
use super::*;
use crate::prediction::database::Status;
use crate::prediction::model::Predict;
use crate::prediction::textslinger::{
    command, prediction_reply, TextSlinger, NEURAL_ON_REQUEST, NO_NEURAL,
};
use crate::prediction::Model;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn runtime() -> Option<PathBuf> {
    let runtime = Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/textslinger/runtime");
    if runtime.join("manifest.json").is_file() {
        Some(runtime)
    } else {
        eprintln!("No bundled TextSlinger runtime; run npm run prediction-model to test it.");
        None
    }
}

/// The bundled Python running the bridge's synthetic faulty peer.
fn faulty(runtime: &Path, mode: &str) -> Vec<String> {
    let mut argv = command(runtime, Model::Small).unwrap();
    let script =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/textslinger-bridge-test.py");
    // [python, -I, -B, bridge, --runtime, folder] -> [python, -I, -B, script, --fault, mode]
    argv.truncate(3);
    argv.extend([
        script.to_string_lossy().into_owned(),
        "--fault".into(),
        mode.into(),
    ]);
    argv
}

fn ready(e: &mut Engine) -> Batch {
    let until = Instant::now() + Duration::from_secs(95);
    loop {
        if let Response::Suggestions {
            status: Status::Ready,
            batch: Some(batch),
            ..
        } = e.respond(request(vec![], e.revision, None))
        {
            return batch;
        }
        assert!(Instant::now() < until, "TextSlinger did not become ready");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The words in a batch, in order.
fn shown(batch: &Batch) -> Vec<String> {
    batch.words.iter().flatten().cloned().collect()
}

/// The last word of `text`, still being typed.
fn typed(text: &str) -> &str {
    text.rsplit(' ').next().unwrap_or_default()
}

/// What accepting `word` types after `typed`: the rest of the word, or, when
/// it changes the typed letters' case, the whole word in their place.
fn insert_for(word: &str, typed: &str) -> (usize, String) {
    match word.strip_prefix(typed) {
        Some(rest) => (0, format!("{rest} ")),
        None => (typed.chars().count(), format!("{word} ")),
    }
}

/// The suggestions after `text`, typed afresh.
fn batch_for(e: &mut Engine, text: &str, layout: Option<KeyboardLayout>) -> Batch {
    answered(e, |revision| layout_request(text, revision, layout))
}

/// The suggestions after `text`, with the keyboard saying a sentence starts.
fn sentence_start(e: &mut Engine, text: &str) -> Batch {
    answered(e, |revision| Request::Query {
        abbreviations: None,
        generation: 0,
        edits: vec![edit(Edit::Reset), append(text)],
        revision,
        displayed: None,
        shift: Shift::Off,
        caps: false,
        sentence_start: true,
        layout: None,
    })
}

/// The batch a ready model gives for the query `at` builds. A stalled
/// computer can miss the 1.2-second reply deadline, which restarts the bridge
/// as the app does; the query is asked again once it is ready.
fn answered(e: &mut Engine, at: impl Fn(u64) -> Request) -> Batch {
    for _ in 0..ATTEMPTS {
        let revision = e.revision + 1;
        if let Response::Suggestions {
            status: Status::Ready,
            batch: Some(batch),
            ..
        } = e.respond(at(revision))
        {
            return batch;
        }
        ready(e);
    }
    panic!("TextSlinger kept restarting");
}

/// Times a query is asked again: after a missed reply restarted the bridge,
/// or when a search ran past its time budget.
const ATTEMPTS: usize = 5;

/// A word found by the bridge's nearby-key and case search, and the batch
/// holding it. A busy computer can run past the search's time budget, and
/// then gets plain completions, so the search is asked again a few times.
fn searched(e: &mut Engine, text: &str, found: impl Fn(&str) -> bool) -> Option<(Batch, usize)> {
    (0..ATTEMPTS).find_map(|_| {
        let batch = batch_for(e, text, Some(KeyboardLayout::Qwerty));
        let index = batch
            .words
            .iter()
            .position(|word| word.as_deref().is_some_and(&found))?;
        Some((batch, index))
    })
}

/// Whether this Mac runs a macOS older than 14, which the runtime's PyTorch
/// needs; the bridge then reports the neural model unsupported.
fn macos_before_14() -> bool {
    if !cfg!(target_os = "macos") {
        return false;
    }
    let output = std::process::Command::new("sw_vers")
        .arg("-productVersion")
        .output()
        .expect("sw_vers runs on macOS");
    let version = String::from_utf8_lossy(&output.stdout);
    let major: u32 = version
        .trim()
        .split('.')
        .next()
        .and_then(|major| major.parse().ok())
        .expect("sw_vers prints the macOS version");
    major < 14
}

/// The bundled runtime, when it has a neural model this computer can run.
/// Windows on Arm runs the x64 runtime emulated, where the bridge leaves the
/// neural model off.
fn neural_runtime() -> Option<PathBuf> {
    let runtime = runtime()?;
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(runtime.join("manifest.json")).unwrap()).unwrap();
    if manifest.get("neural").is_none() {
        eprintln!("This TextSlinger runtime has no neural model.");
        return None;
    }
    if macos_before_14() {
        eprintln!("The bridge leaves the neural model off before macOS 14.");
        return None;
    }
    Some(runtime)
}

/// Asks the real neural model for more words, which can take minutes while
/// it loads.
#[test]
#[ignore = "checks the model's own words; run with --ignored before a release"]
fn the_bundled_neural_model_gives_more_words_only_when_asked() {
    let Some(runtime) = neural_runtime() else {
        return;
    };
    let mut e = engine();
    e.database = Database::open(&runtime, Model::OnRequest);
    ready(&mut e);
    let mut batch = batch_for(&mut e, "I'm hungry. Can I have something to ", None);
    let until = Instant::now() + Duration::from_secs(180);
    while e.more() == More::Unavailable {
        assert!(Instant::now() < until, "the neural model did not load");
        std::thread::sleep(Duration::from_millis(200));
    }
    // It has loaded, and still nothing arrives by itself.
    std::thread::sleep(Duration::from_secs(1));
    let same = response_batch(e.respond(request_at(&e, Some(batch.token))));
    assert_eq!(same.token, batch.token);
    let mut seen = std::collections::HashSet::new();
    for _ in 0..3 {
        for word in shown(&batch) {
            assert!(seen.insert(word.to_lowercase()), "{word} was shown again");
        }
        e.respond(Request::More {
            generation: e.generation + 1,
            revision: e.revision,
        });
        assert_eq!(e.more(), More::Finding);
        while e.more() == More::Finding {
            std::thread::sleep(Duration::from_millis(20));
            batch = response_batch(e.respond(request_at(&e, Some(batch.token))));
        }
        assert_eq!(e.more(), More::Offered);
    }
    assert!(seen.contains("eat"), "{seen:?}");
}

/// Checks what the neural model suggests, which depends on the model, and can
/// take minutes while it loads.
#[test]
#[ignore = "checks the model's own words; run with --ignored before a release"]
fn the_bundled_neural_model_reads_earlier_sentences() {
    let Some(runtime) = neural_runtime() else {
        return;
    };
    let mut e = engine();
    e.database = Database::open(&runtime, Model::Automatic);
    ready(&mut e);
    // The n-gram model answers while the neural model loads. It reads only
    // the current sentence, so only the neural model knows this is about food.
    let until = Instant::now() + Duration::from_secs(180);
    loop {
        let mut batch = response_batch(e.respond(request(
            vec![
                edit(Edit::Reset),
                append("I'm hungry. Can I have something to "),
            ],
            e.revision + 1,
            None,
        )));
        while e.database.pending() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
            batch = response_batch(e.respond(request(vec![], e.revision, Some(batch.token))));
        }
        if batch.refined && batch.words.iter().flatten().any(|word| word == "eat") {
            break;
        }
        assert!(Instant::now() < until, "{:?}", batch.words);
        std::thread::sleep(Duration::from_millis(500));
    }
    // With the neural model ready, an empty keyboard still offers the words
    // that begin sentences: there is no context for it to read.
    let batch = response_batch(e.respond(request(vec![edit(Edit::End)], e.revision + 1, None)));
    assert!(shown(&batch).contains(&"I".to_owned()), "{:?}", batch.words);
}

#[test]
fn a_runtime_command_needs_a_manifest_an_interpreter_inside_and_the_bridge() {
    let root = std::env::temp_dir().join(format!("switchify-ts-command-{}", std::process::id()));
    let runtime = root.join("runtime");
    std::fs::create_dir_all(runtime.join("bin")).unwrap();
    std::fs::write(runtime.join("bin/python"), b"").unwrap();
    assert!(command(&runtime, Model::Small).is_err(), "no manifest");
    std::fs::write(
        runtime.join("manifest.json"),
        r#"{"format_version":1,"python":"bin/python"}"#,
    )
    .unwrap();
    assert!(
        command(&runtime, Model::Small).is_err(),
        "no bridge beside the runtime"
    );
    std::fs::write(root.join("bridge.py"), b"").unwrap();
    let argv = command(&runtime, Model::Small).unwrap();
    assert_eq!(argv[1..3], ["-I".to_owned(), "-B".to_owned()]);
    assert!(argv[3].ends_with("bridge.py"));
    assert_eq!(argv[4], "--runtime");
    assert_eq!(argv[6], NO_NEURAL);
    assert_eq!(command(&runtime, Model::Automatic).unwrap(), argv[..6]);
    let on_request = command(&runtime, Model::OnRequest).unwrap();
    assert_eq!(on_request[..6], argv[..6]);
    assert_eq!(on_request[6..], [NEURAL_ON_REQUEST]);
    for (manifest, why) in [
        (
            r#"{"format_version":2,"python":"bin/python"}"#,
            "unknown format",
        ),
        (
            r#"{"format_version":1,"python":"../outside"}"#,
            "interpreter outside",
        ),
    ] {
        std::fs::write(runtime.join("manifest.json"), manifest).unwrap();
        std::fs::write(root.join("outside"), b"").unwrap();
        assert!(command(&runtime, Model::Small).is_err(), "{why}");
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_runtime_that_cannot_start_is_unavailable() {
    let mut db = Database::textslinger(vec!["".into()]);
    let until = Instant::now() + Duration::from_secs(2);
    while db.status() == Status::Loading && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(db.status(), Status::Unavailable);
}

#[test]
fn reply_ids_and_envelopes_fail_closed() {
    for value in [
        serde_json::json!({"id": 1, "words": ["coffee"]}),
        serde_json::json!({"id": 2, "words": ["coffee"], "extra": true}),
        serde_json::json!({"id": 2, "words": ["a", "b", "c", "d", "e", "f"]}),
        serde_json::json!({"id": 2, "words": [null]}),
    ] {
        assert!(prediction_reply(value, 2, "", false).is_err());
    }
}

#[test]
fn invalid_candidates_do_not_break_a_valid_reply() {
    let result = prediction_reply(
        serde_json::json!({"id": 3, "words": ["coffee", "2", "café", "wrong", ""]}),
        3,
        "co",
        false,
    )
    .unwrap();
    assert_eq!(result.words, crate::prediction::slots(["coffee"]));
    // Case differs from the typed prefix only where the model has a capital.
    let result = prediction_reply(
        serde_json::json!({"id": 4, "words": ["I", "in", "Iñigo", "I'm", "it2"]}),
        4,
        "i",
        false,
    )
    .unwrap();
    assert_eq!(result.words, crate::prediction::slots(["I", "in", "I'm"]));
    let result = prediction_reply(
        serde_json::json!({"id": 5, "words": ["London", "Paris"]}),
        5,
        "lon",
        false,
    )
    .unwrap();
    assert_eq!(result.words, crate::prediction::slots(["London"]));
}

#[test]
fn the_bundled_runtime_loads_suggests_and_inserts() {
    let Some(runtime) = runtime() else { return };
    let mut e = engine();
    e.database = Database::open(&runtime, Model::Small);
    // The model loads in the background; the keyboard is answered at once.
    let start = Instant::now();
    let first = e.respond(request(vec![append("I would like a cup of ")], 1, None));
    assert!(matches!(
        first,
        Response::Suggestions {
            status: Status::Loading,
            ..
        }
    ));
    assert!(start.elapsed() < Duration::from_millis(500));
    // Text typed while it loaded is predicted once it is ready.
    assert!(ready(&mut e).words[0].is_some());
    for text in [
        "I would like a co",
        "please open the ",
        "I would like a cup of CO",
    ] {
        let batch = response_batch(e.respond(request(
            vec![edit(Edit::Reset), append(text)],
            e.revision + 1,
            None,
        )));
        let typed = typed(text);
        let word = batch.words[0].clone().unwrap_or_else(|| panic!("{text}"));
        // Without key positions, every word completes what was typed.
        assert!(
            word.to_lowercase().starts_with(&typed.to_lowercase()),
            "{text}: {word}"
        );
        assert!(batch.words.iter().flatten().all(|word| !word.contains(' ')));
        let response = e.respond(Request::Accept {
            generation: e.generation,
            token: batch.token,
            revision: e.revision,
            index: 0,
        });
        let (deleted, inserted) = insert_for(&word, typed);
        assert!(
            matches!(response, Response::Insert { backspaces, text: Some(ref text), foreground: Some(1), .. } if backspaces == deleted && *text == inserted),
            "{text}: {word}"
        );
        assert!(e.accept(batch.token, 0).is_none(), "accepted only once");
    }
    // Backspacing recomputes; an earlier token cannot insert afterwards.
    let old = response_batch(e.respond(request(
        vec![edit(Edit::Reset), append("I would like a cup of co")],
        e.revision + 1,
        None,
    )));
    let current =
        response_batch(e.respond(request(vec![edit(Edit::Backspace)], e.revision + 1, None)));
    assert_ne!(current.token, old.token);
    assert!(current.words[0].is_some());
    assert!(e.accept(old.token, 0).is_none());
    // Losing the foreground invalidates even a valid suggestion.
    e.foreground = || Ok(2);
    assert!(e.accept(current.token, 0).is_none());
}

#[test]
fn the_bundled_runtime_corrects_a_nearby_key_and_keeps_correct_typing() {
    let Some(runtime) = runtime() else { return };
    let mut e = engine();
    e.database = Database::open(&runtime, Model::Small);
    e.respond(request(vec![append("hello ")], 1, None));
    ready(&mut e);
    let layout = Some(KeyboardLayout::Qwerty);
    // With key positions, a word may replace letters that landed on a nearby
    // key; accepting it deletes them and types the whole word.
    let mut corrections = 0;
    for text in ["can you hrl", "thank yoi", "i lobe"] {
        let typed = typed(text);
        let Some((batch, index)) =
            searched(&mut e, text, |word| !word.to_lowercase().starts_with(typed))
        else {
            continue;
        };
        corrections += 1;
        let word = batch.words[index].clone().unwrap();
        assert_eq!(
            e.accept(batch.token, index),
            Some((typed.len(), format!("{word} "))),
            "{text}"
        );
    }
    assert!(corrections > 0, "no slip was corrected");
    // Correctly typed words get the suggestions they get without nearby keys.
    for text in [
        "hello wor",
        "I would like a cup of co",
        "see you tomo",
        "i want to fo",
    ] {
        let near = shown(&batch_for(&mut e, text, layout));
        let exact = shown(&batch_for(&mut e, text, None));
        assert_eq!(near.first(), exact.first(), "{text}: {near:?} {exact:?}");
    }
}

#[test]
fn the_bundled_runtime_suggests_capitals_and_restores_them() {
    let Some(runtime) = runtime() else { return };
    let mut e = engine();
    e.database = Database::open(&runtime, Model::Small);
    e.respond(request(vec![append("hello ")], 1, None));
    ready(&mut e);
    // A lowercase letter can begin a capitalised word; accepting it deletes
    // the typed prefix and types the word with its capital.
    let mut capitals = 0;
    for text in ["Yesterday i", "see you on mon", "we went to paris"] {
        let typed = typed(text);
        let Some((batch, index)) = searched(&mut e, text, |word| {
            word.to_lowercase().starts_with(typed) && !word.starts_with(typed)
        }) else {
            continue;
        };
        capitals += 1;
        let word = batch.words[index].clone().unwrap();
        assert_eq!(
            e.accept(batch.token, index),
            Some(insert_for(&word, typed)),
            "{text}"
        );
    }
    assert!(capitals > 0, "no capital was restored");
    // The model never capitalises a word for a sentence start itself: with
    // nothing before the word, as here after a reset, it suggests as if
    // mid-sentence, and the keyboard alone decides sentence starts.
    for text in ["w", "Done. w"] {
        let batch = batch_for(&mut e, text, Some(KeyboardLayout::Qwerty));
        let first = batch.words[0].as_deref().unwrap();
        assert_eq!(first, first.to_lowercase(), "{text}: {:?}", batch.words);
    }
}

#[test]
fn the_bundled_runtime_suggests_first_words_when_the_keyboard_opens() {
    let Some(runtime) = runtime() else { return };
    let mut e = engine();
    e.database = Database::open(&runtime, Model::Small);
    // Nothing typed yet: the keyboard has just opened.
    let batch = ready(&mut e);
    let words = shown(&batch);
    assert!(!words.is_empty());
    let insert = e.respond(Request::Accept {
        generation: 0,
        token: batch.token,
        revision: e.revision,
        index: 0,
    });
    assert!(
        matches!(insert, Response::Insert { backspaces: 0, text: Some(ref t), .. } if *t == format!("{} ", words[0])),
        "{words:?}"
    );
    // After a full stop the keyboard says a sentence starts, so every word
    // takes a capital.
    let words = shown(&sentence_start(&mut e, "Done. "));
    assert!(!words.is_empty());
    assert!(
        words
            .iter()
            .all(|word| word.chars().next().is_some_and(char::is_uppercase)),
        "{words:?}"
    );
}

#[test]
fn unsupported_text_leaves_the_model_ready_for_the_next_word() {
    let Some(runtime) = runtime() else { return };
    let mut e = engine();
    e.database = Database::with_predictor(Box::new(
        TextSlinger::launch(&command(&runtime, Model::Small).unwrap()).unwrap(),
    ));
    for (text, prefix) in [
        ("I am 2", None),
        ("café", None),
        ("she is well-kn", Some("kn")),
        ("he said \"he", Some("he")),
        ("a,b", Some("b")),
        ("he said \"", None),
        ("she is well-", None),
        ("hello,", None),
        ("it costs $", None),
        ("look (", None),
    ] {
        let batch = response_batch(e.respond(request(
            vec![edit(Edit::Reset), append(text)],
            e.revision + 1,
            None,
        )));
        assert_eq!(e.status, Status::Ready);
        if let Some(prefix) = prefix {
            let word = batch.words[0].as_ref().expect("a completion");
            assert!(word.starts_with(prefix), "{word}");
            assert_eq!(
                e.accept(batch.token, 0),
                Some((0, format!("{} ", &word[prefix.len()..])))
            );
        } else {
            assert!(batch.words.iter().all(Option::is_none));
        }
        let next = response_batch(e.respond(request(
            vec![edit(Edit::Reset), append("I would like a cup of ")],
            e.revision + 1,
            None,
        )));
        assert!(next.words[0].is_some(), "{text}");
    }
}

#[test]
fn a_bridge_that_stopped_makes_suggestions_unavailable() {
    let Some(runtime) = runtime() else { return };
    let mut adapter = TextSlinger::launch(&command(&runtime, Model::Small).unwrap()).unwrap();
    assert!(adapter.predict("I would like a cup of ", "").unwrap().words[0].is_some());
    send(
        adapter.input.as_mut().unwrap(),
        &serde_json::json!({"shutdown": true}),
    )
    .unwrap();
    assert_eq!(
        adapter.reply(Duration::from_secs(2)).unwrap(),
        serde_json::json!({"stopped": true})
    );
    adapter.child.wait().unwrap();
    let mut e = engine();
    e.database = Database::with_predictor(Box::new(adapter));
    let response = e.respond(request(vec![append("I would like a co")], 1, None));
    assert!(
        matches!(response, Response::Suggestions { status: Status::Unavailable, batch: Some(ref batch), .. } if batch.words.iter().all(Option::is_none))
    );
}

#[test]
fn a_runtime_without_its_model_never_reports_ready() {
    let Some(runtime) = runtime() else { return };
    // A copy of the manifest naming a model that does not exist.
    let root = std::env::temp_dir().join(format!("switchify-ts-nomodel-{}", std::process::id()));
    let copy = root.join("runtime");
    std::fs::create_dir_all(&copy).unwrap();
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(runtime.join("manifest.json")).unwrap()).unwrap();
    manifest["model"] = "model/missing.kenlm".into();
    std::fs::write(copy.join("manifest.json"), manifest.to_string()).unwrap();
    let mut argv = command(&runtime, Model::Small).unwrap();
    argv[5] = copy.to_string_lossy().into_owned();
    assert!(TextSlinger::launch_within(&argv, Duration::from_secs(60)).is_err());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_refinement_cannot_change_what_a_displayed_slot_inserts() {
    let Some(runtime) = runtime() else { return };
    let mut adapter = TextSlinger::launch(&faulty(&runtime, "refine")).unwrap();
    adapter.predict("", "co").unwrap();
    assert!(adapter.pending());
    adapter.reset();
    assert!(!adapter.pending());
    assert!(adapter.poll().is_none());
    let mut worker = engine();
    worker.database = Database::with_predictor(Box::new(adapter));
    let first = response_batch(worker.respond(request(vec![append("co")], 1, None)));
    assert_eq!(first.words, crate::prediction::slots(["coffee"]));
    let refined = response_batch(worker.respond(request(vec![], 1, Some(first.token))));
    assert!(refined.refined);
    assert_eq!(refined.words, crate::prediction::slots(["cold"]));
    assert!(!worker.database.pending());
    assert_eq!(worker.accept(first.token, 0), Some((0, "ffee ".into())));
}

#[test]
fn more_words_understands_every_answer_from_the_bridge() {
    let Some(runtime) = runtime() else { return };
    let argv = faulty(&runtime, "more");
    // A bridge not started for it is never asked.
    assert!(!TextSlinger::launch(&argv).unwrap().offers_more());
    let mut adapter =
        TextSlinger::launch(&[argv, vec![NEURAL_ON_REQUEST.into()]].concat()).unwrap();
    let shown = ["coffee".to_owned()];
    adapter.predict("a cup of ", "co").unwrap();
    for (words, late) in [(None, true), (Some("cold"), false), (None, false)] {
        assert!(adapter.offers_more());
        assert!(adapter.more("a cup of ", "co", &shown));
        assert!(adapter.pending());
        let found = adapter.poll();
        assert_eq!(
            found.map(|prediction| prediction.words),
            words.map(|word| crate::prediction::slots([word]))
        );
        assert!(!adapter.pending());
        assert_eq!(adapter.more_was_late(), late);
    }
    // The neural model has stopped; ordinary suggestions go on.
    assert!(!adapter.offers_more());
    assert!(!adapter.more("a cup of ", "co", &shown));
    assert!(adapter.predict("a cup of ", "co").is_ok());
}

#[test]
fn faulty_replies_cannot_answer_another_request() {
    let Some(runtime) = runtime() else { return };
    for mode in ["extra", "timeout", "malformed"] {
        let mut adapter = TextSlinger::launch(&faulty(&runtime, mode)).unwrap();
        assert!(
            adapter.predict("I would like a cup of ", "").is_err(),
            "{mode}"
        );
        let start = Instant::now();
        assert!(adapter.predict("please open the ", "").is_err(), "{mode}");
        assert!(start.elapsed() < Duration::from_secs(1), "{mode}");
    }
}

#[test]
fn a_stalled_bridge_is_unavailable_before_the_parent_deadline() {
    let Some(runtime) = runtime() else { return };
    let adapter = TextSlinger::launch(&faulty(&runtime, "stall")).unwrap();
    let mut e = engine();
    e.database = Database::with_predictor(Box::new(adapter));
    let start = Instant::now();
    let response = e.respond(request(vec![append("I would like a cup of ")], 1, None));
    let elapsed = start.elapsed();
    assert!(
        matches!(response, Response::Suggestions { status: Status::Unavailable, batch: Some(ref batch), .. } if batch.words.iter().all(Option::is_none))
    );
    assert!(elapsed < Duration::from_secs(2), "cleanup took {elapsed:?}");
}

#[test]
fn a_missed_reply_restarts_the_bridge_until_it_fails_three_times_in_a_row() {
    let Some(runtime) = runtime() else { return };
    // A peer that always answers too late.
    let mut e = engine();
    e.database = Database::textslinger(faulty(&runtime, "timeout"));
    let wait_ready = |e: &mut Engine| {
        let until = Instant::now() + Duration::from_secs(60);
        while e.database.status() != Status::Ready {
            assert!(Instant::now() < until, "the bridge did not start");
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    let mut revision = 0;
    for expected in [Status::Loading, Status::Loading, Status::Unavailable] {
        wait_ready(&mut e);
        revision += 1;
        let start = Instant::now();
        let response = e.respond(request(
            vec![edit(Edit::Reset), append("I would like a cup of ")],
            revision,
            None,
        ));
        assert!(
            start.elapsed() < Duration::from_secs(2),
            "within the parent's deadline"
        );
        assert!(
            matches!(response, Response::Suggestions { status, batch: Some(ref batch), .. } if status == expected && batch.words.iter().all(Option::is_none)),
            "expected {expected:?}"
        );
        if expected == Status::Unavailable {
            break;
        }
    }
    assert_eq!(e.database.status(), Status::Unavailable);
}

/// The words the bundled model is expected to suggest. They are the model's
/// choice, not the app's, so this is not part of the usual run.
#[test]
#[ignore = "checks the model's own words; run with --ignored before a release"]
fn the_bundled_runtime_suggests_the_expected_words() {
    let Some(runtime) = runtime() else { return };
    let mut e = engine();
    e.database = Database::open(&runtime, Model::Small);
    e.respond(request(vec![append("I would like a cup of ")], 1, None));
    assert_eq!(ready(&mut e).words[0].as_deref(), Some("tea"));
    for (text, word) in [
        ("I would like a co", "couple"),
        ("please open the ", "app"),
        ("I would like a cup of CO", "COFFEE"),
        ("I would like a cup of co", "coffee"),
    ] {
        let found = shown(&batch_for(&mut e, text, None));
        assert_eq!(found.first().map(String::as_str), Some(word), "{text}");
    }
    // Slips on a nearby key, and lowercase letters that begin a capitalised
    // word.
    for (text, word) in [
        ("can you hrl", "help"),
        ("thank yoi", "you"),
        ("i lobe", "love"),
        ("Yesterday i", "I"),
        ("see you on mon", "Monday"),
        ("we went to paris", "Paris"),
        ("I think ", "I"),
    ] {
        let found = searched(&mut e, text, |w| w == word);
        assert!(found.is_some(), "{text}");
    }
    // Words that begin sentences, in the case they take mid-sentence until
    // the keyboard says a capital is due.
    let revision = e.revision + 1;
    let first = shown(&response_batch(e.respond(request(
        vec![edit(Edit::End)],
        revision,
        None,
    ))));
    assert_eq!(first.len(), 5, "{first:?}");
    assert!(first.contains(&"I".to_owned()), "{first:?}");
    assert!(first.contains(&"the".to_owned()), "{first:?}");
    let capitals = shown(&sentence_start(&mut e, "Done. "));
    assert!(capitals.contains(&"The".to_owned()), "{capitals:?}");
}
