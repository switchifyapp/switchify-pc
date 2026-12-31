use super::*;
use crate::custom_panels::{sample, Contents};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};

/// The store in memory, changed through the same plans the app's store
/// uses, floors included, so these tests exercise the real checks.
#[derive(Default)]
struct Fake {
    folder: std::sync::OnceLock<tempfile::TempDir>,
    allowed: AtomicBool,
    contents: Mutex<Contents>,
    listening: Mutex<ListeningState>,
    /// Every pause and resume that reached the app.
    listening_changes: Mutex<Vec<Listening>>,
    deferred: Option<tokio::sync::mpsc::UnboundedSender<Box<dyn FnOnce() + Send>>>,
}

impl Fake {
    fn allowed() -> Self {
        let fake = Self::default();
        fake.allowed.store(true, Ordering::SeqCst);
        fake
    }
    fn with(panels: Vec<CustomPanel>) -> Self {
        let fake = Self::allowed();
        *fake.contents.lock().unwrap() = Contents::with_panels(panels);
        fake
    }
    fn saved(&self) -> Vec<CustomPanel> {
        self.contents.lock().unwrap().panels().to_vec()
    }
}

impl Store for Fake {
    fn abbreviations(
        &self,
        action: crate::abbreviations::Action,
    ) -> Result<Vec<crate::abbreviations::Entry>, Failure> {
        crate::abbreviations::run(
            self.folder
                .get_or_init(|| tempfile::tempdir().unwrap())
                .path(),
            action,
        )
    }
    fn dispatch(&self, job: Box<dyn FnOnce() + Send>) -> bool {
        if let Some(queue) = &self.deferred {
            return queue.send(job).is_ok();
        }
        job();
        true
    }
    fn allowed(&self) -> bool {
        self.allowed.load(Ordering::SeqCst)
    }
    fn listening(&self) -> ListeningState {
        *self.listening.lock().unwrap()
    }
    fn set_listening(&self, next: Listening) -> ListeningState {
        self.listening_changes.lock().unwrap().push(next);
        let state = ListeningState {
            paused: next.released(),
            resumes_at_ms: match next {
                Listening::Until { display_ms, .. } => Some(display_ms),
                Listening::Paused | Listening::Active => None,
            },
        };
        *self.listening.lock().unwrap() = state;
        state
    }
    fn app_version(&self) -> String {
        "9.9.9".into()
    }
    fn panels(&self) -> Vec<CustomPanel> {
        self.saved()
    }
    fn overrides(&self) -> BTreeMap<String, CustomPanel> {
        self.contents.lock().unwrap().overrides().clone()
    }
    fn save_panel(&self, panel: CustomPanel, expect: Expect) -> Result<CustomPanel, Refusal> {
        let mut contents = self.contents.lock().unwrap();
        let (next, saved) = contents.saving(panel, expect)?;
        *contents = next;
        Ok(saved)
    }
    fn delete_panel(&self, id: &str, expect: Expect) -> Result<(), Refusal> {
        let mut contents = self.contents.lock().unwrap();
        *contents = contents.deleting(id, expect)?;
        Ok(())
    }
    fn save_menu(
        &self,
        kind: Kind,
        panel: CustomPanel,
        expected: u32,
    ) -> Result<CustomPanel, Refusal> {
        let mut contents = self.contents.lock().unwrap();
        let (next, saved) = contents.saving_override(kind, panel, Some(expected))?;
        *contents = next;
        Ok(saved)
    }
    fn extras(&self) -> panel_extras::Extras {
        self.contents.lock().unwrap().extras().clone()
    }
    fn save_extras(
        &self,
        target: Target,
        extras: PanelExtras,
        expected: &str,
    ) -> Result<(), Refusal> {
        let mut contents = self.contents.lock().unwrap();
        *contents = contents.saving_extras(target, extras, Some(expected))?;
        Ok(())
    }
    fn reset_menu(&self, kind: Kind, expected: u32) -> Result<(), Refusal> {
        let mut contents = self.contents.lock().unwrap();
        *contents = contents.resetting_override(kind, Some(expected))?.0;
        Ok(())
    }
}

fn call(store: &dyn Store, request: Value) -> Value {
    handle(store, &serde_json::to_vec(&request).unwrap())
}

fn ok(reply: Value) -> Value {
    assert_eq!(reply["ok"], true, "{reply}");
    reply["result"].clone()
}

fn code(reply: &Value) -> &str {
    assert_eq!(reply["ok"], false, "{reply}");
    reply["error"]["code"].as_str().unwrap()
}

fn simple_panel(name: &str) -> Value {
    json!({
        "name": name,
        "rows": [
            [{ "label": "Copy", "action": { "type": "command", "command": "copy" } }],
            [{ "action": { "type": "back" } }, { "label": "Close", "action": { "type": "close" }, "span": 2, "showIcon": true }],
        ],
    })
}

#[test]
fn status_answers_without_permission_and_says_whether_it_is_given() {
    let fake = Fake::default();
    let status = ok(call(&fake, json!({ "op": "status" })));
    assert_eq!(status["allowed"], false);
    assert_eq!(status["protocol"], PROTOCOL);
    assert_eq!(status["version"], "9.9.9");
    fake.allowed.store(true, Ordering::SeqCst);
    assert_eq!(ok(call(&fake, json!({ "op": "status" })))["allowed"], true);
}

#[test]
fn reading_or_changing_panels_needs_permission_and_changes_nothing() {
    let fake = Fake::with(vec![sample("a", "Mine")]);
    fake.allowed.store(false, Ordering::SeqCst);
    let requests = [
        json!({ "op": "listening", "action": { "kind": "status" } }),
        json!({ "op": "listening", "action": { "kind": "pause" } }),
        json!({ "op": "listening", "action": { "kind": "resume" } }),
        json!({ "op": "listPanels" }),
        json!({ "op": "getPanel", "id": "a" }),
        json!({ "op": "createPanel", "panel": simple_panel("New") }),
        json!({ "op": "updatePanel", "id": "a", "ifVersion": 1, "panel": simple_panel("New") }),
        json!({ "op": "deletePanel", "id": "a", "ifVersion": 1 }),
        json!({ "op": "listExtras" }),
        json!({ "op": "getExtras", "target": "keyboard" }),
        json!({ "op": "setExtras", "target": "keyboard", "ifRevision": "old", "extras": { "rows": [], "columns": [] } }),
        json!({ "op": "listMenus" }),
        json!({ "op": "getMenu", "kind": "editing" }),
        json!({ "op": "setMenu", "kind": "editing", "ifVersion": 0, "panel": simple_panel("Editing") }),
        json!({ "op": "resetMenu", "kind": "editing", "ifVersion": 0 }),
    ];
    for request in requests {
        let reply = call(&fake, request.clone());
        assert_eq!(code(&reply), "notAllowed", "{request}");
        // The refusal never carries panel contents.
        assert!(!reply.to_string().contains("Hello there"));
    }
    assert_eq!(fake.saved(), vec![sample("a", "Mine")]);
    assert!(fake.overrides().is_empty());
    assert!(fake.listening_changes.lock().unwrap().is_empty());
}

fn listening(store: &dyn Store, action: Value) -> Value {
    call(store, json!({ "op": "listening", "action": action }))
}

#[test]
fn listening_pauses_until_resumed_and_says_how_it_is_left() {
    let fake = Fake::allowed();
    let active = json!({ "paused": false, "resumesAtMs": null });
    let paused = json!({ "paused": true, "resumesAtMs": null });
    assert_eq!(ok(listening(&fake, json!({ "kind": "status" }))), active);
    assert_eq!(ok(listening(&fake, json!({ "kind": "pause" }))), paused);
    assert_eq!(ok(listening(&fake, json!({ "kind": "status" }))), paused);
    assert_eq!(ok(listening(&fake, json!({ "kind": "resume" }))), active);
    assert_eq!(ok(listening(&fake, json!({ "kind": "status" }))), active);
    // Resuming again leaves the app alone.
    assert_eq!(ok(listening(&fake, json!({ "kind": "resume" }))), active);
    assert!(matches!(
        fake.listening_changes.lock().unwrap()[..],
        [Listening::Paused, Listening::Active]
    ));
}

#[test]
fn a_timed_pause_says_when_it_ends_and_the_last_pause_wins() {
    let fake = Fake::allowed();
    let pause = |seconds: u32| {
        listening(
            &fake,
            json!({ "kind": "pause", "resumeAfterSeconds": seconds }),
        )
    };
    let before = crate::state::now_ms();
    let state = ok(pause(MAX_PAUSE_SECONDS));
    let after = crate::state::now_ms();
    let length = i64::from(MAX_PAUSE_SECONDS) * 1000;
    assert_eq!(state["paused"], true);
    assert!((before + length..=after + length).contains(&state["resumesAtMs"].as_i64().unwrap()));
    // A refused time leaves the pause as it was.
    for seconds in [0, MAX_PAUSE_SECONDS + 1] {
        assert_eq!(code(&pause(seconds)), "badRequest", "{seconds}");
    }
    assert_eq!(ok(listening(&fake, json!({ "kind": "status" }))), state);
    let untimed = ok(listening(&fake, json!({ "kind": "pause" })));
    assert_eq!(untimed, json!({ "paused": true, "resumesAtMs": null }));
}

#[test]
fn the_reference_is_built_from_the_checks_and_needs_no_permission() {
    let fake = Fake::default();
    let reference = ok(call(&fake, json!({ "op": "reference" })));
    assert_eq!(reference["limits"]["rows"], custom_panels::MAX_ROWS);
    assert_eq!(reference["limits"]["panels"], custom_panels::MAX_PANELS);
    assert_eq!(reference["listening"]["maxPauseSeconds"], MAX_PAUSE_SECONDS);
    assert_eq!(reference["tileColors"].as_array().unwrap().len(), 8);
    assert!(reference["keys"]
        .as_array()
        .unwrap()
        .contains(&json!("Enter")));
    let menus = reference["menus"].as_array().unwrap();
    assert_eq!(menus.len(), builtin_panels::EDITABLE.len());
    // Every complete action it lists is one a tile may hold.
    let actions = reference["actions"].as_array().unwrap();
    assert!(actions.len() > 20);
    for entry in actions
        .iter()
        .filter(|entry| entry.get("parameter").is_none())
    {
        let action: PanelAction = serde_json::from_value(entry["action"].clone()).unwrap();
        action.validate().unwrap();
    }
    // The schema's limits are the store's.
    let rows = &reference["panel"]["properties"]["rows"];
    assert_eq!(rows["maxItems"], custom_panels::MAX_ROWS);
    assert_eq!(rows["items"]["maxItems"], custom_panels::MAX_CELLS_PER_ROW);
}

#[test]
fn checking_a_panel_needs_no_permission_and_with_it_checks_names_too() {
    let fake = Fake::default();
    let checked = ok(call(
        &fake,
        json!({ "op": "validatePanel", "panel": simple_panel("  Mine  ") }),
    ));
    assert_eq!(checked["valid"], true);
    assert_eq!(checked["panel"]["name"], "Mine");
    assert_eq!(checked["panel"]["rows"][1][0]["label"], "Back");
    let fake = Fake::with(vec![sample("a", "Mine")]);
    let clash = call(
        &fake,
        json!({ "op": "validatePanel", "panel": simple_panel("mine") }),
    );
    assert_eq!(code(&clash), "invalid");
    assert!(clash["error"]["message"]
        .as_str()
        .unwrap()
        .contains("unique"));
    assert_eq!(fake.saved().len(), 1, "checking never saves");
}

#[test]
fn creating_makes_an_id_and_version_one_and_fills_in_the_usual_parts() {
    let fake = Fake::allowed();
    let saved = ok(call(
        &fake,
        json!({ "op": "createPanel", "panel": simple_panel("Mine") }),
    ));
    let id = saved["id"].as_str().unwrap();
    assert!(uuid::Uuid::parse_str(id).is_ok());
    assert_eq!(saved["version"], 1);
    assert_eq!(saved["description"], "");
    assert_eq!(saved["rows"][0][0]["span"], 1);
    assert_eq!(saved["rows"][1][0]["label"], "Back");
    assert_eq!(saved["rows"][1][1]["span"], 2);
    assert_eq!(saved["rows"][1][1]["showIcon"], true);
    assert!(saved["rows"][0][0].get("showIcon").is_none());
    assert_eq!(fake.saved().len(), 1);
    // Got back exactly as listed.
    let listed = ok(call(&fake, json!({ "op": "listPanels" })));
    assert_eq!(listed[0], saved);
    assert_eq!(
        ok(call(&fake, json!({ "op": "getPanel", "id": id }))),
        saved
    );
}

#[test]
fn creating_keeps_a_chosen_id_ignores_a_sent_version_and_never_replaces() {
    let fake = Fake::allowed();
    let mut panel = simple_panel("Mine");
    panel["id"] = json!("my-panel");
    panel["version"] = json!(40);
    let saved = ok(call(&fake, json!({ "op": "createPanel", "panel": panel })));
    assert_eq!(saved["id"], "my-panel");
    assert_eq!(saved["version"], 1);
    let mut again = simple_panel("Other");
    again["id"] = json!("my-panel");
    let reply = call(&fake, json!({ "op": "createPanel", "panel": again }));
    assert_eq!(code(&reply), "conflict");
    assert_eq!(reply["error"]["currentVersion"], 1);
    assert_eq!(fake.saved()[0].name, "Mine");
}

#[test]
fn updating_needs_the_version_that_was_read() {
    let fake = Fake::with(vec![sample("a", "Mine")]);
    let changed = ok(call(
        &fake,
        json!({ "op": "updatePanel", "id": "a", "ifVersion": 1, "panel": simple_panel("Renamed") }),
    ));
    assert_eq!(changed["version"], 2);
    assert_eq!(changed["id"], "a");
    // A second tool still holding version 1 is refused, and told where it is.
    let stale = call(
        &fake,
        json!({ "op": "updatePanel", "id": "a", "ifVersion": 1, "panel": simple_panel("Lost") }),
    );
    assert_eq!(code(&stale), "conflict");
    assert_eq!(stale["error"]["currentVersion"], 2);
    assert_eq!(fake.saved()[0].name, "Renamed");
    // Nothing with that id.
    let missing = call(
        &fake,
        json!({ "op": "updatePanel", "id": "b", "ifVersion": 1, "panel": simple_panel("B") }),
    );
    assert_eq!(code(&missing), "notFound");
    // The body may repeat the id, but not name another.
    let mut other = simple_panel("Other");
    other["id"] = json!("b");
    let mismatch = call(
        &fake,
        json!({ "op": "updatePanel", "id": "a", "ifVersion": 2, "panel": other }),
    );
    assert_eq!(code(&mismatch), "invalid");
    let bad_id = call(
        &fake,
        json!({ "op": "updatePanel", "id": "A B", "ifVersion": 1, "panel": simple_panel("B") }),
    );
    assert_eq!(code(&bad_id), "badRequest");
}

#[test]
fn deleting_needs_the_version_and_names_panels_that_linked_to_it() {
    let mut linker = sample("b", "Start");
    linker.rows[0][0].action = PanelAction::OpenCustomPanel { id: "a".into() };
    let fake = Fake::with(vec![sample("a", "Mine"), linker, sample("c", "Plain")]);
    let stale = call(
        &fake,
        json!({ "op": "deletePanel", "id": "a", "ifVersion": 7 }),
    );
    assert_eq!(code(&stale), "conflict");
    assert_eq!(fake.saved().len(), 3);
    let deleted = ok(call(
        &fake,
        json!({ "op": "deletePanel", "id": "a", "ifVersion": 1 }),
    ));
    assert_eq!(deleted["deleted"], "a");
    let warnings = deleted["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].as_str().unwrap().starts_with("Start "));
    assert_eq!(fake.saved().len(), 2);
    let again = call(
        &fake,
        json!({ "op": "deletePanel", "id": "a", "ifVersion": 1 }),
    );
    assert_eq!(code(&again), "notFound");
}

#[test]
fn invalid_panels_say_why_without_echoing_typed_text() {
    let fake = Fake::allowed();
    let cases = [
        (json!({ "name": "No rows", "rows": [] }), "rows"),
        (
            json!({ "name": "", "rows": [[{ "action": { "type": "close" } }]] }),
            "name",
        ),
        (
            json!({ "name": "Unknown", "rows": [[{ "action": { "type": "launchRockets" } }]] }),
            "shape",
        ),
        (
            json!({ "name": "Extra", "colour": "red", "rows": [[{ "action": { "type": "close" } }]] }),
            "shape",
        ),
        (
            json!({ "name": "Wide", "rows": [[{ "action": { "type": "close" }, "span": 9 }]] }),
            "width",
        ),
        (
            json!({ "name": "Keys", "rows": [[{ "action": { "type": "key", "keys": ["Ctrl"] } }]] }),
            "modifiers",
        ),
    ];
    for (panel, about) in cases {
        let reply = call(
            &fake,
            json!({ "op": "createPanel", "panel": panel.clone() }),
        );
        assert_eq!(code(&reply), "invalid", "{panel}");
        let message = reply["error"]["message"].as_str().unwrap();
        assert!(message.contains(about), "{message} should mention {about}");
    }
    let secret = json!({ "name": "Typing", "rows": [[{ "label": "Pin", "action": { "type": "text", "text": "secret\u{7}4321" } }]] });
    let reply = call(&fake, json!({ "op": "createPanel", "panel": secret }));
    assert_eq!(code(&reply), "invalid");
    assert!(!reply.to_string().contains("secret"));
    assert!(
        call(
            &fake,
            json!({ "op": "createPanel", "panel": "not a panel" })
        )["error"]["code"]
            == "invalid"
    );
    assert!(fake.saved().is_empty());
}

#[test]
fn ids_of_the_built_in_menus_and_panels_are_kept_for_them() {
    let fake = Fake::allowed();
    for id in ["builtin-home", "builtin-editing", "extras-mouse"] {
        let mut panel = simple_panel("Mine");
        panel["id"] = json!(id);
        let reply = call(&fake, json!({ "op": "createPanel", "panel": panel }));
        assert_eq!(code(&reply), "invalid", "{id}");
    }
    assert!(fake.saved().is_empty());
}

#[test]
fn shape_errors_never_repeat_the_values_they_were_sent() {
    let fake = Fake::allowed();
    for panel in [
        json!({ "name": "A", "rows": [[{ "action": { "type": "key", "keys": "my secret words" } }]] }),
        json!({ "name": "A", "rows": [[{ "action": { "type": "close" }, "span": "my secret words" }]] }),
        json!({ "name": "A", "rows": [[{ "label": ["my secret words"], "action": { "type": "close" } }]] }),
    ] {
        let reply = call(&fake, json!({ "op": "createPanel", "panel": panel }));
        assert_eq!(code(&reply), "invalid");
        assert!(!reply.to_string().contains("secret"), "{reply}");
    }
    let reply = handle(
        &fake,
        br#"{"op":"deletePanel","id":"a","ifVersion":"my secret words"}"#,
    );
    assert_eq!(code(&reply), "badRequest");
    assert!(!reply.to_string().contains("secret"), "{reply}");
    assert_eq!(without_values(r#"a "b \" c" d "e""#), r#"a "…""#);
    // A quote inside a value never lets part of it through.
    assert_eq!(
        without_values("unknown variant `te`secret`xt`, expected one of `key`"),
        "unknown variant \"…\", expected one of `key`"
    );
    let reply = call(
        &fake,
        json!({ "op": "createPanel", "panel": { "name": "A", "rows": [[{ "action": { "type": "te`my secret`xt" } }]] } }),
    );
    assert!(!reply.to_string().contains("secret"), "{reply}");
    assert_eq!(
        without_values("duplicate field `id` at line 1 column 30"),
        "duplicate field `id` at line 1 column 30"
    );
    // Missing fields are named, so an agent knows what to add.
    assert_eq!(
        without_values("missing field `name`"),
        "missing field `name`"
    );
    let reply = call(
        &fake,
        json!({ "op": "createPanel", "panel": { "rows": [[{ "action": { "type": "close" } }]] } }),
    );
    assert!(
        reply["error"]["message"]
            .as_str()
            .unwrap()
            .contains("missing field `name`"),
        "{reply}"
    );
    // A value with the words in it never splits the message early.
    let reply = call(
        &fake,
        json!({ "op": "createPanel", "panel": { "name": "A", "rows": [[{ "action": { "type": "foo expected my secret" } }]] } }),
    );
    assert!(!reply.to_string().contains("secret"), "{reply}");
    // What was sent is hidden; what serde expected is the app's own and stays.
    assert_eq!(
        without_values("unknown variant `my secret`, expected one of `key`, `text`"),
        "unknown variant \"…\", expected one of `key`, `text`"
    );
    let reply = call(
        &fake,
        json!({ "op": "createPanel", "panel": { "name": "A", "rows": [[{ "action": { "type": "my secret words" } }]] } }),
    );
    assert!(!reply.to_string().contains("secret"), "{reply}");
    let reply = call(
        &fake,
        json!({ "op": "createPanel", "panel": { "name": "A", "my secret words": 1, "rows": [[{ "action": { "type": "close" } }]] } }),
    );
    assert!(!reply.to_string().contains("secret"), "{reply}");
}

#[test]
fn a_menu_put_back_and_rearranged_again_never_reuses_a_version() {
    let fake = Fake::allowed();
    let editing = ok(call(&fake, json!({ "op": "getMenu", "kind": "editing" })));
    let panel = editing["panel"].clone();
    ok(call(
        &fake,
        json!({ "op": "setMenu", "kind": "editing", "ifVersion": 0, "panel": panel.clone() }),
    ));
    ok(call(
        &fake,
        json!({ "op": "resetMenu", "kind": "editing", "ifVersion": 1 }),
    ));
    let again = ok(call(
        &fake,
        json!({ "op": "setMenu", "kind": "editing", "ifVersion": 0, "panel": panel.clone() }),
    ));
    assert_eq!(again["version"], 2);
    // A tool still holding version 1 from before the reset is refused.
    let stale = call(
        &fake,
        json!({ "op": "setMenu", "kind": "editing", "ifVersion": 1, "panel": panel }),
    );
    assert_eq!(code(&stale), "conflict");
}

#[test]
fn a_panel_made_again_with_an_old_id_never_reuses_a_version() {
    let fake = Fake::allowed();
    let mut panel = simple_panel("Mine");
    panel["id"] = json!("mine");
    ok(call(
        &fake,
        json!({ "op": "createPanel", "panel": panel.clone() }),
    ));
    ok(call(
        &fake,
        json!({ "op": "updatePanel", "id": "mine", "ifVersion": 1, "panel": panel.clone() }),
    ));
    ok(call(
        &fake,
        json!({ "op": "deletePanel", "id": "mine", "ifVersion": 2 }),
    ));
    let again = ok(call(
        &fake,
        json!({ "op": "createPanel", "panel": panel.clone() }),
    ));
    assert_eq!(again["version"], 3);
    // A tool still holding version 1 or 2 of the first one is refused.
    for stale in [1, 2] {
        let reply = call(
            &fake,
            json!({ "op": "deletePanel", "id": "mine", "ifVersion": stale }),
        );
        assert_eq!(code(&reply), "conflict");
    }
}

#[test]
fn panels_from_other_apps_need_a_way_out() {
    let fake = Fake::allowed();
    let trapped =
        json!({ "name": "Trapped", "rows": [[{ "action": { "type": "text", "text": "Hello" } }]] });
    for op in ["createPanel", "validatePanel"] {
        let reply = call(&fake, json!({ "op": op, "panel": trapped.clone() }));
        assert_eq!(code(&reply), "invalid", "{op}");
        assert!(reply["error"]["message"]
            .as_str()
            .unwrap()
            .contains("Back or Close"));
    }
    // Other problems are named first.
    let both = json!({ "name": "", "rows": [[{ "action": { "type": "text", "text": "Hi" } }]] });
    let reply = call(&fake, json!({ "op": "createPanel", "panel": both }));
    assert!(reply["error"]["message"].as_str().unwrap().contains("name"));
    assert!(fake.saved().is_empty());
}

#[test]
fn deleting_warns_about_menus_and_extra_rows_that_opened_it_too() {
    let fake = Fake::with(vec![sample("a", "Mine")]);
    let editing = ok(call(&fake, json!({ "op": "getMenu", "kind": "editing" })));
    let mut panel = editing["panel"].clone();
    panel["rows"][0][0]["action"] = json!({ "type": "openCustomPanel", "id": "a" });
    ok(call(
        &fake,
        json!({ "op": "setMenu", "kind": "editing", "ifVersion": 0, "panel": panel }),
    ));
    let deleted = ok(call(
        &fake,
        json!({ "op": "deletePanel", "id": "a", "ifVersion": 1 }),
    ));
    let warnings = deleted["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 1, "{deleted}");
    assert!(warnings[0]
        .as_str()
        .unwrap()
        .starts_with("The Editing menu "));
}

#[test]
fn a_menu_reply_is_the_copy_that_was_saved() {
    let fake = Fake::allowed();
    let editing = ok(call(&fake, json!({ "op": "getMenu", "kind": "editing" })));
    let set = ok(call(
        &fake,
        json!({ "op": "setMenu", "kind": "editing", "ifVersion": 0, "panel": editing["panel"].clone() }),
    ));
    assert_eq!(set["version"], set["panel"]["version"]);
    let reset = ok(call(
        &fake,
        json!({ "op": "resetMenu", "kind": "editing", "ifVersion": 1 }),
    ));
    assert_eq!(reset["version"], 0);
    assert_eq!(reset["rearranged"], false);
}

#[test]
fn names_stay_unique_and_the_panel_limit_holds() {
    let fake = Fake::allowed();
    ok(call(
        &fake,
        json!({ "op": "createPanel", "panel": simple_panel("Mine") }),
    ));
    let clash = call(
        &fake,
        json!({ "op": "createPanel", "panel": simple_panel("MINE") }),
    );
    assert_eq!(code(&clash), "invalid");
    for n in 1..custom_panels::MAX_PANELS {
        ok(call(
            &fake,
            json!({ "op": "createPanel", "panel": simple_panel(&format!("Panel {n}")) }),
        ));
    }
    let full = call(
        &fake,
        json!({ "op": "createPanel", "panel": simple_panel("One more") }),
    );
    assert_eq!(code(&full), "invalid");
    assert_eq!(fake.saved().len(), custom_panels::MAX_PANELS);
}

#[test]
fn menus_are_read_rearranged_and_put_back_with_versions() {
    let fake = Fake::allowed();
    let menus = ok(call(&fake, json!({ "op": "listMenus" })));
    assert_eq!(
        menus.as_array().unwrap().len(),
        builtin_panels::EDITABLE.len()
    );
    let editing = ok(call(&fake, json!({ "op": "getMenu", "kind": "editing" })));
    assert_eq!(editing["version"], 0);
    assert_eq!(editing["rearranged"], false);
    assert_eq!(editing["panel"], editing["default"]);

    // Rearrange: reverse the rows of the menu as shipped.
    let mut panel = editing["panel"].clone();
    let mut rows = panel["rows"].as_array().unwrap().clone();
    rows.reverse();
    panel["rows"] = json!(rows);
    panel.as_object_mut().unwrap().remove("id");
    let stale = call(
        &fake,
        json!({ "op": "setMenu", "kind": "editing", "ifVersion": 3, "panel": panel.clone() }),
    );
    assert_eq!(code(&stale), "conflict");
    assert_eq!(stale["error"]["currentVersion"], 0);
    let set = ok(call(
        &fake,
        json!({ "op": "setMenu", "kind": "editing", "ifVersion": 0, "panel": panel.clone() }),
    ));
    assert_eq!(set["version"], 1);
    assert_eq!(set["rearranged"], true);
    assert_eq!(set["panel"]["id"], builtin_panels::id(Kind::Editing));
    let read = ok(call(&fake, json!({ "op": "getMenu", "kind": "editing" })));
    assert_eq!(read["panel"]["rows"], json!(rows));

    // Older clients could omit the version. Never discard changes in that case.
    for request in [
        json!({ "op": "resetMenu", "kind": "editing" }),
        json!({ "op": "resetMenu", "kind": "editing", "ifVersion": null }),
    ] {
        assert_eq!(code(&call(&fake, request)), "badRequest");
    }
    let stale = call(
        &fake,
        json!({ "op": "resetMenu", "kind": "editing", "ifVersion": 0 }),
    );
    assert_eq!(code(&stale), "conflict");
    let reset = ok(call(
        &fake,
        json!({ "op": "resetMenu", "kind": "editing", "ifVersion": 1 }),
    ));
    assert_eq!(reset["version"], 0);
    assert!(fake.overrides().is_empty());
    ok(call(
        &fake,
        json!({ "op": "resetMenu", "kind": "editing", "ifVersion": 0 }),
    ));
}

#[test]
fn menus_keep_their_rules_and_unknown_menus_are_named_as_such() {
    let fake = Fake::allowed();
    let no_way_out = json!({ "name": "Editing", "rows": [[{ "action": { "type": "command", "command": "copy" } }]] });
    let reply = call(
        &fake,
        json!({ "op": "setMenu", "kind": "editing", "ifVersion": 0, "panel": no_way_out }),
    );
    assert_eq!(code(&reply), "invalid");
    assert!(reply["error"]["message"]
        .as_str()
        .unwrap()
        .contains("Back or Close"));
    let home = json!({ "name": "Home", "rows": [[{ "action": { "type": "back" } }]] });
    let reply = call(
        &fake,
        json!({ "op": "setMenu", "kind": "home", "ifVersion": 0, "panel": home }),
    );
    assert_eq!(code(&reply), "invalid");
    for kind in ["nonsense", "more", ""] {
        let reply = call(&fake, json!({ "op": "getMenu", "kind": kind }));
        assert_eq!(code(&reply), "notFound", "{kind}");
    }
    assert!(fake.overrides().is_empty());
}

#[test]
fn requests_it_cannot_read_are_bad_requests() {
    let fake = Fake::allowed();
    for bytes in [
        b"not json".as_slice(),
        br#"{"op":"launch"}"#,
        br#"{"id":"a"}"#,
        br#"{"op":"getPanel"}"#,
        br#"{"op":"getPanel","id":"a","extra":1}"#,
        br#"{"op":"updatePanel","id":"a","panel":{}}"#,
        br#"{"op":"deletePanel","id":"a"}"#,
        br#"{"op":"setMenu","kind":"editing","panel":{}}"#,
    ] {
        let reply = handle(&fake, bytes);
        assert_eq!(
            code(&reply),
            "badRequest",
            "{}",
            String::from_utf8_lossy(bytes)
        );
    }
}

/// Sends one request and reads its reply over a blocking stream, as the
/// `switchify` tool does over the pipe or the socket.
#[cfg_attr(
    not(any(windows, target_os = "macos")),
    allow(dead_code, reason = "used by the pipe and socket tests")
)]
fn ask_over(stream: &mut (impl std::io::Read + std::io::Write), request: &Value) -> Value {
    stream
        .write_all(&frame(&serde_json::to_vec(request).unwrap()).unwrap())
        .unwrap();
    let mut size = [0u8; 4];
    stream.read_exact(&mut size).unwrap();
    let mut reply = vec![0u8; frame_length(size)];
    stream.read_exact(&mut reply).unwrap();
    serde_json::from_slice(&reply).unwrap()
}

async fn exchange<S: AsyncRead + AsyncWrite + Unpin>(stream: &mut S, request: &[u8]) -> Value {
    stream.write_all(request).await.unwrap();
    stream.flush().await.unwrap();
    let mut size = [0u8; 4];
    stream.read_exact(&mut size).await.unwrap();
    let mut reply = vec![0u8; frame_length(size)];
    stream.read_exact(&mut reply).await.unwrap();
    serde_json::from_slice(&reply).unwrap()
}

fn create_request() -> Vec<u8> {
    frame(
        &serde_json::to_vec(&json!({ "op": "createPanel", "panel": simple_panel("Mine") }))
            .unwrap(),
    )
    .unwrap()
}

#[tokio::test]
async fn a_buffered_change_from_a_disconnected_client_is_discarded() {
    let store = Arc::new(Fake::allowed());
    let (mut client, server) = tokio::io::duplex(4096);
    client.write_all(&create_request()).await.unwrap();
    drop(client);
    let error = serve_connection(server, store.clone(), REQUEST_TIMEOUT)
        .await
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
    assert!(store.saved().is_empty());
}

#[tokio::test]
async fn a_queued_change_cannot_run_after_timeout() {
    let (queue, mut jobs) = tokio::sync::mpsc::unbounded_channel();
    let store = Arc::new(Fake {
        deferred: Some(queue),
        ..Fake::allowed()
    });
    let (mut client, server) = tokio::io::duplex(4096);
    let served = tokio::spawn(serve_connection(
        server,
        store.clone(),
        Duration::from_millis(50),
    ));
    let request = create_request();
    assert_eq!(code(&exchange(&mut client, &request).await), "failed");
    served.await.unwrap().unwrap();
    jobs.try_recv().unwrap()();
    assert!(store.saved().is_empty());
}

#[tokio::test]
async fn a_connection_carries_one_request_and_one_reply() {
    let store: Arc<dyn Store> = Arc::new(Fake::allowed());
    let (mut client, server) = tokio::io::duplex(64 * 1024);
    let served = tokio::spawn(serve_connection(
        server,
        store.clone(),
        Duration::from_secs(5),
    ));
    let request = create_request();
    let reply = exchange(&mut client, &request).await;
    assert_eq!(reply["result"]["name"], "Mine");
    served.await.unwrap().unwrap();
    assert_eq!(store.panels().len(), 1);
}

#[tokio::test]
async fn empty_or_oversized_requests_are_refused_unread() {
    for size in [0u32, (MAX_REQUEST + 1) as u32] {
        let store: Arc<dyn Store> = Arc::new(Fake::allowed());
        let (mut client, server) = tokio::io::duplex(1024);
        let served = tokio::spawn(serve_connection(server, store, Duration::from_secs(5)));
        let reply = exchange(&mut client, &size.to_be_bytes()).await;
        assert_eq!(reply["error"]["code"], "badRequest");
        served.await.unwrap().unwrap();
    }
}

#[tokio::test]
async fn a_tool_that_never_sends_is_let_go() {
    let store: Arc<dyn Store> = Arc::new(Fake::allowed());
    let (_client, server) = tokio::io::duplex(1024);
    let served = serve_connection(server, store, Duration::from_millis(50)).await;
    assert_eq!(served.unwrap_err().kind(), io::ErrorKind::TimedOut);
}

#[cfg(windows)]
mod pipe {
    use super::*;

    fn test_pipe() -> String {
        switchify_panel_ipc::windows::pipe_name(&format!("test-{}", uuid::Uuid::new_v4()))
    }

    /// Talks to the pipe as the `switchify` tool does: a plain file handle,
    /// trying again while every instance is busy with another tool.
    fn ask(name: &str, request: &Value) -> Value {
        use windows_sys::Win32::Foundation::ERROR_PIPE_BUSY;
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        let mut file = loop {
            match std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(name)
            {
                Ok(file) => break file,
                Err(error)
                    if error.raw_os_error() == Some(ERROR_PIPE_BUSY as i32)
                        && std::time::Instant::now() < deadline =>
                {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(error) => panic!("{error}"),
            }
        };
        ask_over(&mut file, request)
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn the_pipe_answers_requests_one_after_another_and_at_once() {
        let name = test_pipe();
        let store: Arc<dyn Store> = Arc::new(Fake::allowed());
        let listening = tokio::spawn({
            let (name, store) = (name.clone(), store.clone());
            async move { super::super::pipe::listen(&name, store, Duration::from_secs(5)).await }
        });
        // Wait for the first instance.
        for _ in 0..100 {
            if std::fs::metadata(&name).is_ok() || std::path::Path::new(&name).exists() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let asked = {
            let name = name.clone();
            tokio::task::spawn_blocking(move || {
                let first = ask(&name, &json!({ "op": "createPanel", "panel": simple_panel("One") }));
                let second = ask(&name, &json!({ "op": "createPanel", "panel": simple_panel("Two") }));
                // Several tools at once.
                let together: Vec<_> = (0..4)
                    .map(|n| {
                        let name = name.clone();
                        std::thread::spawn(move || {
                            ask(&name, &json!({ "op": "createPanel", "panel": simple_panel(&format!("At once {n}")) }))
                        })
                    })
                    .collect();
                let together: Vec<Value> = together.into_iter().map(|t| t.join().unwrap()).collect();
                (first, second, together)
            })
            .await
            .unwrap()
        };
        assert_eq!(asked.0["ok"], true, "{}", asked.0);
        assert_eq!(asked.1["ok"], true, "{}", asked.1);
        assert!(asked.2.iter().all(|reply| reply["ok"] == true));
        assert_eq!(store.panels().len(), 6);
        listening.abort();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn tools_that_leave_early_or_send_nothing_never_stop_the_pipe() {
        let name = test_pipe();
        let store: Arc<dyn Store> = Arc::new(Fake::allowed());
        let listening = tokio::spawn({
            let (name, store) = (name.clone(), store.clone());
            async move { super::super::pipe::listen(&name, store, Duration::from_millis(200)).await }
        });
        let name2 = name.clone();
        let reply = tokio::task::spawn_blocking(move || {
            // Gives up after a while, so a listener that stopped fails the
            // test instead of hanging it.
            let deadline = std::time::Instant::now() + Duration::from_secs(10);
            let open = || loop {
                match std::fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open(&name2)
                {
                    Ok(file) => break file,
                    Err(error) => {
                        assert!(
                            std::time::Instant::now() < deadline,
                            "the pipe went away: {error}"
                        );
                        std::thread::sleep(Duration::from_millis(5));
                    }
                }
            };
            // Connect and leave at once, many times, racing the server.
            for _ in 0..50 {
                drop(open());
            }
            // Connect and send half a frame, then leave.
            {
                use std::io::Write;
                let mut half = open();
                half.write_all(&[0, 0, 0, 10, b'{']).unwrap();
            }
            // Connect and send nothing until the server gives up.
            let silent = open();
            std::thread::sleep(Duration::from_millis(400));
            drop(silent);
            ask(&name2, &json!({ "op": "status" }))
        })
        .await
        .unwrap();
        assert_eq!(reply["ok"], true, "{reply}");
        assert!(!listening.is_finished());
        listening.abort();
    }

    /// The case the listener must survive, made certain: a tool opens the
    /// pipe and leaves before the server waits for it. Waiting then ends
    /// at once, either way, and the instance can be dropped.
    #[tokio::test]
    async fn waiting_on_an_instance_a_tool_already_left_ends_at_once() {
        let name = test_pipe();
        let server =
            super::super::pipe::create(&name, super::super::pipe::Instance::First).unwrap();
        drop(
            std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&name)
                .unwrap(),
        );
        let waited = tokio::time::timeout(Duration::from_secs(2), server.connect()).await;
        assert!(waited.is_ok(), "connect waited for a tool that had gone");
        drop(server);
    }

    /// The tool knows the app by the pipe's owner, so the owner must be the
    /// user even when the app runs elevated, as CI runners do.
    #[test]
    fn the_pipe_belongs_to_the_user() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let _guard = runtime.enter();
        let name = test_pipe();
        let server =
            super::super::pipe::create(&name, super::super::pipe::Instance::First).unwrap();
        let client = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&name)
            .unwrap();
        // Read from the client's end, as the tool reads it.
        assert_eq!(
            super::super::pipe::owner_of(&client),
            Some(switchify_panel_ipc::windows::current_user_sid().unwrap())
        );
        drop(client);
        drop(server);
    }

    /// A later instance joins whatever pipe holds the name; one whose owner
    /// is not the user is refused. A pipe made with default security is
    /// owned by the user, or by Administrators when run elevated (as on CI
    /// runners), so both outcomes are checked against the owner it reports.
    #[tokio::test]
    async fn a_later_instance_never_joins_a_pipe_the_user_does_not_own() {
        use windows_sys::Win32::{
            Foundation::INVALID_HANDLE_VALUE,
            Storage::FileSystem::PIPE_ACCESS_DUPLEX,
            System::Pipes::{CreateNamedPipeW, PIPE_TYPE_BYTE},
        };
        let name = test_pipe();
        let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
        // SAFETY: `wide` is a terminated name; null security takes the default.
        let first = unsafe {
            CreateNamedPipeW(
                wide.as_ptr(),
                PIPE_ACCESS_DUPLEX | windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OVERLAPPED,
                PIPE_TYPE_BYTE,
                255,
                4096,
                4096,
                0,
                std::ptr::null(),
            )
        };
        assert_ne!(first, INVALID_HANDLE_VALUE);
        // SAFETY: the handle came from CreateNamedPipeW, is valid, and is
        // owned by nothing else, so OwnedHandle may close it.
        let first = unsafe {
            <std::os::windows::io::OwnedHandle as std::os::windows::io::FromRawHandle>::from_raw_handle(first)
        };
        let owner = super::super::pipe::owner_of(&first).unwrap();
        let user = switchify_panel_ipc::windows::current_user_sid().unwrap();
        let joined = super::super::pipe::create(&name, super::super::pipe::Instance::Next);
        if owner == user {
            assert!(joined.is_ok());
        } else {
            assert_eq!(joined.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        }
        // The app's own pipe is always the user's, elevated or not.
        let name = test_pipe();
        let own = super::super::pipe::create(&name, super::super::pipe::Instance::First).unwrap();
        assert_eq!(
            super::super::pipe::owner_of(&own).as_deref(),
            Some(user.as_str())
        );
        drop(first);
    }

    #[tokio::test]
    async fn the_app_never_answers_on_a_pipe_another_program_made_first() {
        let name = test_pipe();
        let squatter =
            super::super::pipe::create(&name, super::super::pipe::Instance::First).unwrap();
        let store: Arc<dyn Store> = Arc::new(Fake::allowed());
        let listening = super::super::pipe::listen(&name, store, Duration::from_secs(1)).await;
        assert!(listening.is_err());
        drop(squatter);
    }
}

#[cfg(target_os = "macos")]
mod socket {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn ask(path: &std::path::Path, request: &Value) -> Value {
        ask_over(
            &mut std::os::unix::net::UnixStream::connect(path).unwrap(),
            request,
        )
    }

    fn folder() -> std::path::PathBuf {
        // Short, since a socket path is limited to about 100 bytes.
        let folder = std::path::PathBuf::from(format!(
            "/tmp/sw-{}",
            &uuid::Uuid::new_v4().simple().to_string()[..8]
        ));
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn the_socket_is_this_users_alone_and_answers_requests() {
        let folder = folder();
        let path = folder.join(switchify_panel_ipc::macos::SOCKET_NAME);
        // A socket left by a copy that quit is replaced.
        drop(std::os::unix::net::UnixListener::bind(&path).unwrap());
        let store: Arc<dyn Store> = Arc::new(Fake::allowed());
        let listening = tokio::spawn({
            let (path, store) = (path.clone(), store.clone());
            async move { super::super::socket::listen(&path, store, Duration::from_secs(5)).await }
        });
        for _ in 0..100 {
            if std::os::unix::net::UnixStream::connect(&path).is_ok() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let reply = {
            let path = path.clone();
            tokio::task::spawn_blocking(move || {
                ask(
                    &path,
                    &json!({ "op": "createPanel", "panel": simple_panel("One") }),
                )
            })
            .await
            .unwrap()
        };
        assert_eq!(reply["ok"], true, "{reply}");
        // One still answering is left alone.
        let second =
            super::super::socket::listen(&path, store.clone(), Duration::from_secs(1)).await;
        assert_eq!(second.unwrap_err().kind(), io::ErrorKind::AddrInUse);
        assert_eq!(store.panels().len(), 1);
        listening.abort();
        let _ = std::fs::remove_dir_all(folder);
    }
}

#[test]
fn extra_tiles_round_trip_preserve_columns_and_refuse_stale_writes() {
    let fake = Fake::allowed();
    for target in ["keyboard", "mouse"] {
        let get = || ok(call(&fake, json!({ "op": "getExtras", "target": target })));
        let initial = get();
        let extras = json!({ "rows": [[
            {"label":"←","action":{"type":"key","keys":["ArrowLeft"]}},
            {"action":{"type":"key","keys":["ArrowRight"]}}
        ]], "columns": [[{"action":{"type":"command","command":"copy"}}]] });
        let saved = ok(call(
            &fake,
            json!({ "op": "setExtras", "target": target, "ifRevision": initial["revision"], "extras": extras }),
        ));
        assert_eq!(saved, get());
        assert_ne!(saved["revision"], initial["revision"]);
        assert_eq!(saved["extras"]["rows"][0][1]["span"], 1);
        assert!(!saved["extras"]["rows"][0][1]["label"]
            .as_str()
            .unwrap()
            .is_empty());
        assert_eq!(
            saved["extras"]["columns"][0][0]["action"]["command"],
            "copy"
        );
        let stale = call(
            &fake,
            json!({ "op": "setExtras", "target": target, "ifRevision": initial["revision"], "extras": {"rows":[],"columns":[]} }),
        );
        assert_eq!(code(&stale), "conflict");
        assert_eq!(get(), saved);
        // A normal editor/sync save uses the same content check on the next CLI write.
        fake.contents
            .lock()
            .unwrap()
            .clone_from(&Contents::default());
        assert_eq!(
            code(&call(
                &fake,
                json!({ "op": "setExtras", "target": target, "ifRevision": saved["revision"], "extras": saved["extras"] })
            )),
            "conflict"
        );
        let cleared = ok(call(
            &fake,
            json!({ "op": "setExtras", "target": target, "ifRevision": get()["revision"], "extras": {"rows":[],"columns":[]} }),
        ));
        assert_eq!(cleared["extras"], json!({"rows":[],"columns":[]}));
    }
}

#[test]
fn extras_validation_is_private_bounded_and_requires_both_collections() {
    let fake = Fake::default();
    let empty = json!({"rows":[],"columns":[]});
    assert_eq!(
        ok(call(&fake, json!({"op":"validateExtras","extras":empty})))["valid"],
        true
    );
    for invalid in [
        json!({"rows":[]}),
        json!({"columns":[]}),
        json!({"rows":[],"columns":[],"unexpected":"private phrase"}),
        json!({"rows":[[]],"columns":[]}),
        json!({"rows":[],"columns":[[],[],[]]}),
        json!({"rows":[[{"action":{"type":"key","keys":["private phrase"]}}]],"columns":[]}),
        json!({"rows":"private phrase","columns":[]}),
    ] {
        let reply = call(&fake, json!({"op":"validateExtras","extras":invalid}));
        assert_eq!(code(&reply), "invalid");
        assert!(!reply.to_string().contains("private phrase"));
    }
    let fake = Fake::allowed();
    assert_eq!(
        code(&call(&fake, json!({"op":"getExtras","target":"home"}))),
        "notFound"
    );
    assert_eq!(
        code(&call(
            &fake,
            json!({"op":"setExtras","target":"keyboard","extras":empty})
        )),
        "badRequest"
    );
    let reference = reference();
    assert_eq!(reference["extras"]["maxRows"], panel_extras::MAX_ROWS);
    assert_eq!(reference["extras"]["maxColumns"], panel_extras::MAX_COLUMNS);
    // Existing protocol commands and the persisted panel schema remain unchanged.
    assert_eq!(ok(call(&fake, json!({"op":"listPanels"}))), json!([]));
    assert_eq!(
        ok(call(&fake, json!({"op":"listExtras"})))
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn abbreviation_crud_is_private_and_checks_versions() {
    let store = Fake::default();
    let ask = |action: Value| call(&store, json!({"op":"abbreviations","action":action}));
    let list = || ask(json!({"kind":"list"}));
    let create = || ask(json!({"kind":"create","shortcut":"BRB","text":"Be right back"}));
    assert_eq!(code(&list()), "notAllowed");
    assert_eq!(code(&create()), "notAllowed");
    store.allowed.store(true, Ordering::SeqCst);
    assert_eq!(ok(list()), json!([]));
    let first = ok(create());
    assert_eq!(first["shortcut"], "brb");
    assert_eq!(ok(ask(json!({"kind":"get","shortcut":"BrB"}))), first);
    assert_eq!(code(&create()), "conflict");
    let update = |text: &str| {
        ask(json!({"kind":"update","shortcut":"brb","text":text,"ifVersion":first["version"]}))
    };
    for invalid in [
        "",
        "  ",
        "a\nb",
        &"x".repeat(crate::scan_executor::PREDICTION_TEXT),
    ] {
        assert_eq!(code(&update(invalid)), "invalid");
    }
    let second = ok(update("Back soon"));
    assert_eq!(ok(list())[0], second);
    assert_eq!(code(&update("Stale")), "conflict");
    let delete =
        |entry: &Value| ask(json!({"kind":"delete","shortcut":"brb","ifVersion":entry["version"]}));
    assert_eq!(code(&delete(&first)), "conflict");
    ok(delete(&second));
    assert_eq!(ok(list()), json!([]));
    ok(create());
    assert_eq!(code(&delete(&first)), "conflict");
}
