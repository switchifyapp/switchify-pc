//! Everything a tile on a user-built panel can do, and the searchable
//! catalogue the editor picks from. Serialisable and persisted, so every
//! variant name and field is part of the saved panel format. No OS input.
use crate::{
    point_scan::KeyboardLayout,
    scan_menu::{Command, Kind, Setting},
};
use serde::{Deserialize, Serialize};

pub(crate) const MAX_STEPS: usize = 8;
/// Longest text a single action may type.
pub const MAX_TEXT_CHARS: usize = 200;
/// Most keys in one chord, matching switch shortcut bindings.
pub const MAX_CHORD_KEYS: usize = crate::key_press::MAX_KEYS;
/// Why a key tile cannot repeat. The editor offers repeating only for these.
pub const REPEAT_PROBLEM: &str = "Only an arrow, Tab, Backspace, Delete, Page Up or Page Down can repeat, and not with Alt or the Windows or Command key.";
/// Longest id of a custom panel a tile may link to.
pub const MAX_PANEL_ID_LEN: usize = 64;

/// A built-in panel a tile can open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BuiltInPanel {
    Keyboard,
    Mouse,
    Point,
    /// Shows the Switchify window and ends scanning.
    Switchify,
    Menu(Kind),
}

/// Mouse button a tile clicks at the chosen point.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

/// Direction a tile scrolls at the chosen point.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ScrollDirection {
    Up,
    Down,
    Left,
    Right,
}

impl ScrollDirection {
    /// How far one scroll goes, as wheel steps across and up: every tile
    /// and the Scroll page's own arrows scroll this far.
    pub fn delta(self) -> (i32, i32) {
        match self {
            Self::Up => (0, 3),
            Self::Down => (0, -3),
            Self::Left => (-3, 0),
            Self::Right => (3, 0),
        }
    }
}

/// What selecting a tile does. The `type` tag and field names are persisted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
pub enum PanelAction {
    Sequence {
        #[serde(deserialize_with = "read_steps")]
        steps: Vec<PanelAction>,
    },
    /// Hold keeps one key down. Repeat sends separate presses. Omitting both
    /// keeps existing single presses and shortcuts unchanged.
    Key {
        keys: Vec<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        repeat: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        hold: bool,
    },
    /// Type text. Never logged.
    Text { text: String },
    /// A command from the built-in menus (editing, windows, browser, media, power).
    Command { command: Command },
    /// Change a scanning setting.
    Setting { setting: Setting },
    /// Click at the chosen point.
    Click { button: MouseButton, count: u8 },
    /// Scroll at the chosen point.
    Scroll { direction: ScrollDirection },
    /// Open a built-in panel or menu.
    OpenPanel { panel: BuiltInPanel },
    /// Open another custom panel by its id.
    OpenCustomPanel { id: String },
    /// Open the list of the user's panels.
    MyPanels,
    /// Show one suggestion in reading order.
    Prediction,
    /// Open suggested words from a tile added to the keyboard.
    Predictions,
    /// Pause or resume scanning.
    Pause,
    /// Hide this panel until Select restores it.
    HidePanel,
    /// Reverse the scan direction.
    Reverse,
    /// Move scanning to the next or previous display.
    Display { next: bool },
    /// Return to the panel this one was opened from.
    Back,
    /// Close the panel and stop scanning.
    Close,
}

// Reject nesting before recursively decoding tagged actions from imported files.
fn read_steps<'de, D: serde::Deserializer<'de>>(decoder: D) -> Result<Vec<PanelAction>, D::Error> {
    use serde::de::Error;
    let steps = Vec::<serde_json::Value>::deserialize(decoder)?;
    steps
        .into_iter()
        .map(|value| {
            if value["type"] == "sequence" {
                return Err(D::Error::custom("Action sequences cannot be nested."));
            }
            serde_json::from_value(value).map_err(D::Error::custom)
        })
        .collect()
}

pub(crate) const PREDICTIONS_LABEL: &str = "Predictions";

impl PanelAction {
    /// Short default label for a tile, which the editor lets people change.
    pub fn label(&self) -> String {
        match self {
            Self::Sequence { steps } => format!("{} actions", steps.len()),
            Self::Key { keys, .. } => keys.join("+"),
            Self::Text { text } => text
                .chars()
                .map(|c| if c.is_whitespace() { ' ' } else { c })
                .take(12)
                .collect(),
            Self::Command { command } => command.label().into(),
            Self::Setting {
                setting: Setting::KeyboardLayout(layout),
            } => match layout {
                KeyboardLayout::Qwerty => "QWERTY",
                KeyboardLayout::SimpleQwerty => "Simple QWERTY",
                KeyboardLayout::CommonLetters => "Common letters",
            }
            .into(),
            Self::Setting { setting } => setting.label().into(),
            Self::Click { button, count } => match (button, count) {
                (MouseButton::Left, 1) => "Left click",
                (MouseButton::Left, 2) => "Double click",
                (MouseButton::Left, _) => "Triple click",
                (MouseButton::Right, _) => "Right click",
                (MouseButton::Middle, _) => "Middle click",
            }
            .into(),
            Self::Scroll { direction } => match direction {
                ScrollDirection::Up => "Scroll up",
                ScrollDirection::Down => "Scroll down",
                ScrollDirection::Left => "Scroll left",
                ScrollDirection::Right => "Scroll right",
            }
            .into(),
            Self::OpenPanel { panel } => match panel {
                BuiltInPanel::Keyboard => "Keyboard".into(),
                BuiltInPanel::Mouse => "Mouse".into(),
                BuiltInPanel::Point => "Point".into(),
                BuiltInPanel::Switchify => "Switchify".into(),
                BuiltInPanel::Menu(kind) => kind.label().into(),
            },
            Self::OpenCustomPanel { .. } => "Panel".into(),
            Self::Prediction => "Prediction".into(),
            Self::Predictions => PREDICTIONS_LABEL.into(),
            Self::MyPanels => "My panels".into(),
            Self::Pause => "Pause scanning".into(),
            Self::HidePanel => "Hide panel".into(),
            Self::Reverse => "Reverse direction".into(),
            Self::Display { next: true } => "Next display".into(),
            Self::Display { next: false } => "Previous display".into(),
            Self::Back => "Back".into(),
            Self::Close => "Close".into(),
        }
    }

    pub(crate) fn validate_outside_keyboard(&self) -> Result<(), String> {
        if self == &Self::Predictions {
            return Err("Predictions is only available on the keyboard.".into());
        }
        Ok(())
    }

    pub(crate) fn validate_static_tile(&self) -> Result<(), String> {
        self.validate_outside_keyboard()?;
        if self == &Self::Prediction {
            return Err("Prediction is only available on custom panels and the keyboard.".into());
        }
        Ok(())
    }

    /// Checks the action can be stored and run. Text content is never quoted
    /// in the error.
    pub fn validate(&self) -> Result<(), String> {
        match self {
            Self::Sequence { steps } => {
                if !(2..=MAX_STEPS).contains(&steps.len()) {
                    return Err(format!("Choose between 2 and {MAX_STEPS} actions."));
                }
                for step in steps {
                    match step {
                        Self::Key {
                            repeat: false,
                            hold: false,
                            ..
                        }
                        | Self::Text { .. }
                        | Self::Click {
                            button: MouseButton::Left | MouseButton::Right,
                            ..
                        }
                        | Self::Click {
                            button: MouseButton::Middle,
                            count: 1,
                        }
                        | Self::Scroll { .. } => step.validate()?,
                        Self::Command { command }
                            if !command.repeats()
                                && !matches!(
                                    command,
                                    Command::Dictation | Command::ShutDown | Command::Restart
                                ) =>
                        {
                            step.validate()?
                        }
                        _ => return Err("This action must run on its own.".into()),
                    }
                }
                Ok(())
            }
            Self::Key { keys, repeat, hold } => {
                let press = crate::key_press::KeyPress::parse(keys)?;
                if *hold && (*repeat || keys.len() != 1) {
                    return Err("Hold one key on its own with Repeat turned off.".into());
                }
                if *repeat && press.repeat_key().is_none() {
                    return Err(REPEAT_PROBLEM.into());
                }
                Ok(())
            }
            Self::Text { text } => {
                if text.is_empty() {
                    return Err("Type some text for the tile to type.".into());
                }
                if text.chars().count() > MAX_TEXT_CHARS {
                    return Err(format!(
                        "Text must use {MAX_TEXT_CHARS} characters or fewer."
                    ));
                }
                if text
                    .chars()
                    .any(|c| c.is_control() && c != '\n' && c != '\t')
                {
                    return Err("Text may not contain control characters.".into());
                }
                Ok(())
            }
            Self::Click { count, .. } => {
                if !(1..=3).contains(count) {
                    return Err("A click may be single, double or triple.".into());
                }
                Ok(())
            }
            Self::OpenPanel {
                panel: BuiltInPanel::Menu(kind),
            } => {
                // A tile saved when More actions was a page opens Home now.
                if !openable_menus().contains(&kind.resolved()) {
                    return Err("That menu can only be reached from its own panel.".into());
                }
                Ok(())
            }
            Self::OpenCustomPanel { id } => validate_panel_id(id),
            _ => Ok(()),
        }
    }
}

/// Custom panel ids are lower-case slugs or UUIDs: safe in file names and sync.
pub fn validate_panel_id(id: &str) -> Result<(), String> {
    if id.is_empty() || id.len() > MAX_PANEL_ID_LEN {
        return Err(format!(
            "A panel id uses 1 to {MAX_PANEL_ID_LEN} characters."
        ));
    }
    if !id
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    {
        return Err("A panel id uses lower-case letters, digits and hyphens.".into());
    }
    Ok(())
}

/// Menus a custom tile may open. The point-scan action pages (Actions,
/// Scroll, Confirm drag) and the mouse panel's own pages need their context.
pub fn openable_menus() -> &'static [Kind] {
    &[
        Kind::Home,
        Kind::Mouse,
        Kind::Editing,
        Kind::Windows,
        Kind::MoveWindow,
        Kind::Browser,
        Kind::Tabs,
        Kind::Zoom,
        Kind::Media,
        Kind::Displays,
        Kind::Scanning,
        Kind::Navigation,
        Kind::ShutDown,
        Kind::Restart,
        Kind::Power,
    ]
}

/// Where an entry sits in the picker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Category {
    Typing,
    Editing,
    Windows,
    Browser,
    Media,
    Mouse,
    Panels,
    Scanning,
    Power,
}

impl Category {
    pub fn label(self) -> &'static str {
        match self {
            Self::Typing => "Typing",
            Self::Editing => "Editing",
            Self::Windows => "Apps and windows",
            Self::Browser => "Browser",
            Self::Media => "Media",
            Self::Mouse => "Mouse",
            Self::Panels => "Panels and menus",
            Self::Scanning => "Scanning",
            Self::Power => "Power",
        }
    }
    #[cfg(test)]
    pub const ALL: [Category; 9] = [
        Self::Typing,
        Self::Editing,
        Self::Windows,
        Self::Browser,
        Self::Media,
        Self::Mouse,
        Self::Panels,
        Self::Scanning,
        Self::Power,
    ];
}

/// A value the picker asks for before an entry becomes an action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Parameter {
    /// A key chord of `min` to `max` keys.
    Keys { min: usize, max: usize },
    /// Free text up to `max_chars`.
    Text { max_chars: usize },
    /// A panel to open: one of `choices`, which are the built-in panels and
    /// menus, or one of the user's own panels.
    Panel { choices: Vec<PanelChoice> },
}

/// A built-in panel or menu a tile can open. `name` is also the tile's
/// default label.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PanelChoice {
    pub icon: String,
    pub id: String,
    pub name: String,
    pub action: PanelAction,
    /// Saved actions that open the same panel, such as a tile from when
    /// More actions was a page of its own, which now opens Home.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<PanelAction>,
}

/// Menus a saved tile may still name though they are no longer pages of
/// their own. Each opens the menu it resolves to.
const RETIRED_MENUS: [Kind; 1] = [Kind::More];

/// Every built-in panel and menu a tile can open, in the order the editor
/// lists them. The editor reads them from here and nowhere else.
pub fn openable_panels() -> Vec<PanelChoice> {
    let mut choices: Vec<PanelChoice> = [
        ("panel.keyboard", BuiltInPanel::Keyboard),
        ("panel.mouse", BuiltInPanel::Mouse),
        ("panel.point", BuiltInPanel::Point),
        ("panel.switchify", BuiltInPanel::Switchify),
    ]
    .into_iter()
    .map(|(id, panel)| {
        let action = PanelAction::OpenPanel { panel };
        PanelChoice {
            id: id.into(),
            name: action.label(),
            icon: action.icon().into(),
            action,
            aliases: Vec::new(),
        }
    })
    .collect();
    for kind in openable_menus() {
        let json = serde_json::to_value(kind).expect("kinds serialise");
        let action = PanelAction::OpenPanel {
            panel: BuiltInPanel::Menu(*kind),
        };
        choices.push(PanelChoice {
            id: format!("menu.{}", json.as_str().expect("kind is a string")),
            name: action.label(),
            icon: action.icon().into(),
            action,
            aliases: RETIRED_MENUS
                .iter()
                .filter(|retired| retired.resolved() == *kind)
                .map(|retired| PanelAction::OpenPanel {
                    panel: BuiltInPanel::Menu(*retired),
                })
                .collect(),
        });
    }
    choices
}

/// One row of the picker: a ready-made action, or a template that needs a
/// parameter filled in before use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogueEntry {
    pub icon: String,
    /// Stable across releases, for tests and the editor's recent list.
    pub id: String,
    pub name: String,
    pub category: Category,
    pub category_label: &'static str,
    /// Extra words a search should match besides the name.
    pub keywords: Vec<&'static str>,
    /// The action, complete when `parameter` is `None`.
    pub action: PanelAction,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parameter: Option<Parameter>,
    /// True when the action needs a chosen point (point scanning) to make sense.
    pub needs_point: bool,
}

fn entry(
    id: &str,
    name: impl Into<String>,
    category: Category,
    keywords: &[&'static str],
    action: PanelAction,
) -> CatalogueEntry {
    CatalogueEntry {
        id: id.into(),
        name: name.into(),
        category,
        category_label: category.label(),
        icon: action.icon().into(),
        keywords: keywords.to_vec(),
        action,
        parameter: None,
        needs_point: false,
    }
}

#[cfg(test)]
const ALL_SETTINGS: [Setting; 9] = [
    Setting::FasterScan,
    Setting::SlowerScan,
    Setting::FasterLine,
    Setting::SlowerLine,
    Setting::LineMode,
    Setting::GridMode,
    Setting::KeyboardLayout(KeyboardLayout::Qwerty),
    Setting::KeyboardLayout(KeyboardLayout::SimpleQwerty),
    Setting::KeyboardLayout(KeyboardLayout::CommonLetters),
];

fn command_id(command: Command) -> String {
    let json = serde_json::to_value(command).expect("commands serialise");
    format!("command.{}", json.as_str().expect("command is a string"))
}

fn setting_entry(id: &str, setting: Setting, keywords: &[&'static str]) -> CatalogueEntry {
    entry(
        id,
        setting.label(),
        Category::Scanning,
        keywords,
        PanelAction::Setting { setting },
    )
}

/// Every action a tile can be given, in picker order. Commands, settings and
/// built-in panels appear once each; key presses, typed text and panel links
/// are templates with a parameter.
pub fn catalogue() -> Vec<CatalogueEntry> {
    let mut entries = vec![
        CatalogueEntry {
            parameter: Some(Parameter::Keys {
                min: 1,
                max: MAX_CHORD_KEYS,
            }),
            ..entry(
                "key",
                "Press keys",
                Category::Typing,
                &["shortcut", "chord", "keyboard", "hotkey"],
                PanelAction::Key {
                    keys: vec![],
                    repeat: false,
                    hold: false,
                },
            )
        },
        CatalogueEntry {
            parameter: Some(Parameter::Text {
                max_chars: MAX_TEXT_CHARS,
            }),
            ..entry(
                "text",
                "Type text",
                Category::Typing,
                &["phrase", "message", "say", "sentence"],
                PanelAction::Text {
                    text: String::new(),
                },
            )
        },
        entry(
            "prediction",
            PanelAction::Prediction.label(),
            Category::Typing,
            &["word", "suggestion", "keyboard"],
            PanelAction::Prediction,
        ),
        entry(
            "predictions",
            PanelAction::Predictions.label(),
            Category::Typing,
            &["word prediction", "suggestions", "keyboard"],
            PanelAction::Predictions,
        ),
    ];
    for (name, keys, keywords) in [
        ("Enter", "Enter", &["return", "new line"][..]),
        ("Space", "Space", &["space bar"]),
        ("Backspace", "Backspace", &["delete back", "erase"]),
        ("Delete", "Delete", &["delete forward"]),
        ("Tab", "Tab", &["next field"]),
        ("Escape", "Escape", &["esc", "cancel dialog"]),
        ("Up arrow", "ArrowUp", &["cursor", "navigate"]),
        ("Down arrow", "ArrowDown", &["cursor", "navigate"]),
        ("Left arrow", "ArrowLeft", &["cursor", "navigate"]),
        ("Right arrow", "ArrowRight", &["cursor", "navigate"]),
        ("Home", "Home", &["start of line"]),
        ("End", "End", &["end of line"]),
        ("Page up", "PageUp", &["scroll"]),
        ("Page down", "PageDown", &["scroll"]),
    ] {
        entries.push(entry(
            &format!("key.{keys}"),
            name,
            Category::Typing,
            keywords,
            PanelAction::Key {
                keys: vec![keys.into()],
                repeat: false,
                hold: false,
            },
        ));
    }
    for command in crate::scan_menu::all_commands() {
        let mut row = entry(
            &command_id(command),
            command.label(),
            command.category(),
            command.keywords(),
            PanelAction::Command { command },
        );
        row.needs_point = command.at_point();
        entries.push(row);
    }
    for (id, name, button, count, keywords) in [
        (
            "click.left",
            "Left click",
            MouseButton::Left,
            1,
            &["select", "tap"][..],
        ),
        (
            "click.double",
            "Double click",
            MouseButton::Left,
            2,
            &["open"],
        ),
        (
            "click.right",
            "Right click",
            MouseButton::Right,
            1,
            &["context menu"],
        ),
    ] {
        let mut row = entry(
            id,
            name,
            Category::Mouse,
            keywords,
            PanelAction::Click { button, count },
        );
        row.needs_point = true;
        entries.push(row);
    }
    for (id, name, direction) in [
        ("scroll.up", "Scroll up", ScrollDirection::Up),
        ("scroll.down", "Scroll down", ScrollDirection::Down),
        ("scroll.left", "Scroll left", ScrollDirection::Left),
        ("scroll.right", "Scroll right", ScrollDirection::Right),
    ] {
        let mut row = entry(
            id,
            name,
            Category::Mouse,
            &["wheel", "page"],
            PanelAction::Scroll { direction },
        );
        row.needs_point = true;
        entries.push(row);
    }
    // One entry opens any panel: the editor asks which, from these choices
    // and the user's own panels. Searching for a panel's name finds it.
    let mut keywords = vec![
        "menu",
        "built in",
        "link",
        "go to",
        "jump",
        "my panels",
        "settings",
        "app",
        "window",
        "type",
        "letters",
        "pointer",
        "move",
        "crosshair",
        "click anywhere",
    ];
    keywords.extend(["Keyboard", "Mouse", "Point", "Switchify"]);
    keywords.extend(openable_menus().iter().map(|kind| kind.label()));
    entries.push(CatalogueEntry {
        parameter: Some(Parameter::Panel {
            choices: openable_panels(),
        }),
        ..entry(
            "panel.open",
            "Open a panel",
            Category::Panels,
            &keywords,
            PanelAction::OpenCustomPanel { id: String::new() },
        )
    });
    entries.push(entry(
        "panel.list",
        "Open my panels",
        Category::Panels,
        &["list", "my panels"],
        PanelAction::MyPanels,
    ));
    entries.push(entry(
        "back",
        "Back",
        Category::Panels,
        &["previous panel", "return"],
        PanelAction::Back,
    ));
    entries.push(entry(
        "close",
        "Close panel",
        Category::Panels,
        &["stop scanning", "exit", "cancel"],
        PanelAction::Close,
    ));
    entries.push(entry(
        "hidePanel",
        PanelAction::HidePanel.label(),
        Category::Panels,
        &["resume", "show", "minimise"],
        PanelAction::HidePanel,
    ));
    entries.push(entry(
        "pause",
        "Pause scanning",
        Category::Scanning,
        &["resume", "hold"],
        PanelAction::Pause,
    ));
    entries.push(entry(
        "reverse",
        "Reverse direction",
        Category::Scanning,
        &["backwards"],
        PanelAction::Reverse,
    ));
    entries.push(setting_entry(
        "setting.fasterScan",
        Setting::FasterScan,
        &["speed", "quicker"],
    ));
    entries.push(setting_entry(
        "setting.slowerScan",
        Setting::SlowerScan,
        &["speed"],
    ));
    entries.push(setting_entry(
        "setting.fasterLine",
        Setting::FasterLine,
        &["speed", "point"],
    ));
    entries.push(setting_entry(
        "setting.slowerLine",
        Setting::SlowerLine,
        &["speed", "point"],
    ));
    entries.push(setting_entry(
        "setting.lineMode",
        Setting::LineMode,
        &["point scanning", "mode"],
    ));
    entries.push(setting_entry(
        "setting.gridMode",
        Setting::GridMode,
        &["point scanning", "mode"],
    ));
    for (layout, name) in [
        (KeyboardLayout::Qwerty, "Keyboard layout: QWERTY"),
        (
            KeyboardLayout::SimpleQwerty,
            "Keyboard layout: simple QWERTY",
        ),
        (
            KeyboardLayout::CommonLetters,
            "Keyboard layout: common letters",
        ),
    ] {
        let json = serde_json::to_value(layout).expect("layouts serialise");
        entries.push(entry(
            &format!(
                "setting.keyboardLayout.{}",
                json.as_str().expect("layout is a string")
            ),
            name,
            Category::Scanning,
            &["keyboard", "layout", "letters"],
            PanelAction::Setting {
                setting: Setting::KeyboardLayout(layout),
            },
        ));
    }
    entries.push(entry(
        "display.next",
        "Next display",
        Category::Scanning,
        &["monitor", "screen"],
        PanelAction::Display { next: true },
    ));
    entries.push(entry(
        "display.previous",
        "Previous display",
        Category::Scanning,
        &["monitor", "screen"],
        PanelAction::Display { next: false },
    ));
    entries
}

/// Case-insensitive search over names, categories and keywords. Every word of
/// the query must match somewhere. An empty query returns everything.
pub fn search(query: &str) -> Vec<CatalogueEntry> {
    let words: Vec<String> = query
        .split_whitespace()
        .map(|word| word.to_lowercase())
        .collect();
    catalogue()
        .into_iter()
        .filter(|entry| {
            let haystack = format!(
                "{} {} {} {}",
                entry.name,
                entry.category_label,
                entry.keywords.join(" "),
                entry.id
            )
            .to_lowercase();
            words.iter().all(|word| haystack.contains(word.as_str()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn sequences_keep_single_action_json_and_validate_each_step() {
        let single = serde_json::json!({"type":"text","text":"Hello"});
        let text: PanelAction = serde_json::from_value(single.clone()).unwrap();
        assert_eq!(serde_json::to_value(&text).unwrap(), single);
        let sequence = |steps| PanelAction::Sequence { steps };
        let valid = sequence(vec![
            text.clone(),
            PanelAction::Command {
                command: Command::Copy,
            },
        ]);
        valid.validate().unwrap();
        let json = serde_json::to_value(&valid).unwrap();
        assert_eq!(
            serde_json::from_value::<PanelAction>(json.clone()).unwrap(),
            valid
        );
        assert!(serde_json::from_value::<PanelAction>(
            serde_json::json!({"type":"sequence","steps":[single,json]})
        )
        .is_err());
        assert!(sequence(vec![text.clone()]).validate().is_err());
        assert!(sequence(vec![text.clone(); MAX_STEPS + 1])
            .validate()
            .is_err());
        for invalid in [
            PanelAction::Prediction,
            PanelAction::Predictions,
            PanelAction::Close,
            PanelAction::Text {
                text: String::new(),
            },
            PanelAction::Key {
                keys: vec!["Tab".into()],
                repeat: true,
                hold: false,
            },
            PanelAction::Command {
                command: Command::Restart,
            },
            valid,
        ] {
            assert!(sequence(vec![text.clone(), invalid]).validate().is_err());
        }
    }

    #[test]
    fn imported_sequences_only_accept_single_middle_clicks() {
        for count in 1..=3 {
            let action: PanelAction = serde_json::from_value(serde_json::json!({
                "type": "sequence",
                "steps": [
                    {"type": "click", "button": "middle", "count": count},
                    {"type": "command", "command": "copy"}
                ]
            }))
            .unwrap();
            assert_eq!(action.validate().is_ok(), count == 1);
            let PanelAction::Sequence { steps } = action else {
                unreachable!()
            };
            // Existing standalone tiles still load.
            steps[0].validate().unwrap();
        }
    }

    #[test]
    fn every_entry_has_a_unique_id_and_a_valid_or_templated_action() {
        let entries = catalogue();
        let ids: HashSet<_> = entries.iter().map(|entry| entry.id.as_str()).collect();
        assert_eq!(ids.len(), entries.len(), "catalogue ids clash");
        for entry in &entries {
            assert!(!entry.name.trim().is_empty(), "{} has no name", entry.id);
            if entry.parameter.is_none() {
                assert_eq!(entry.action.validate(), Ok(()), "{} is invalid", entry.id);
            } else {
                assert!(
                    entry.action.validate().is_err(),
                    "{} template is already complete",
                    entry.id
                );
            }
        }
    }

    #[test]
    fn every_command_setting_and_openable_menu_is_listed() {
        let entries = catalogue();
        for command in crate::scan_menu::all_commands() {
            assert!(
                entries
                    .iter()
                    .any(|entry| entry.action == PanelAction::Command { command }),
                "{command:?} missing"
            );
        }
        for setting in ALL_SETTINGS {
            assert!(
                entries
                    .iter()
                    .any(|entry| entry.action == PanelAction::Setting { setting }),
                "{setting:?} missing"
            );
        }
        let open = entries
            .iter()
            .filter(|entry| {
                matches!(
                    entry.action,
                    PanelAction::OpenPanel { .. } | PanelAction::OpenCustomPanel { .. }
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(open.len(), 1, "one entry opens every panel");
        let Some(Parameter::Panel { choices }) = &open[0].parameter else {
            panic!("Open a panel asks which panel");
        };
        assert_eq!(choices, &openable_panels());
        for kind in openable_menus() {
            assert!(choices.iter().any(|choice| choice.action
                == PanelAction::OpenPanel {
                    panel: BuiltInPanel::Menu(*kind)
                }));
        }
        for category in Category::ALL {
            assert!(
                entries.iter().any(|entry| entry.category == category),
                "{category:?} empty"
            );
        }
    }

    #[test]
    fn actions_round_trip_through_json_with_stable_tags() {
        let action = PanelAction::Key {
            keys: vec!["Ctrl".into(), "S".into()],
            repeat: false,
            hold: false,
        };
        let json = serde_json::to_string(&action).unwrap();
        assert_eq!(json, r#"{"type":"key","keys":["Ctrl","S"]}"#);
        assert_eq!(serde_json::from_str::<PanelAction>(&json).unwrap(), action);
        let menu = PanelAction::OpenPanel {
            panel: BuiltInPanel::Menu(Kind::Editing),
        };
        let json = serde_json::to_string(&menu).unwrap();
        assert_eq!(json, r#"{"type":"openPanel","panel":{"menu":"editing"}}"#);
        let setting = PanelAction::Setting {
            setting: Setting::KeyboardLayout(KeyboardLayout::CommonLetters),
        };
        let json = serde_json::to_string(&setting).unwrap();
        assert_eq!(
            json,
            r#"{"type":"setting","setting":{"keyboardLayout":"commonLetters"}}"#
        );
        assert_eq!(serde_json::from_str::<PanelAction>(&json).unwrap(), setting);
        for (action, name) in [
            (PanelAction::Prediction, "prediction"),
            (PanelAction::Predictions, "predictions"),
        ] {
            let value = serde_json::json!({"type": name});
            assert_eq!(serde_json::to_value(&action).unwrap(), value);
            assert_eq!(
                serde_json::from_value::<PanelAction>(value).unwrap(),
                action
            );
        }
        let template = catalogue()
            .into_iter()
            .find(|entry| entry.id == "text")
            .unwrap();
        assert_eq!(
            serde_json::to_value(template.parameter.unwrap()).unwrap(),
            serde_json::json!({"kind": "text", "maxChars": MAX_TEXT_CHARS})
        );
        assert!(
            serde_json::from_str::<PanelAction>(r#"{"type":"key","keys":["A"],"extra":1}"#)
                .is_err()
        );
        assert!(serde_json::from_str::<PanelAction>(r#"{"type":"launch","path":"x"}"#).is_err());
    }

    #[test]
    fn validation_rejects_bad_chords_text_slots_and_ids() {
        let key = |keys: &[&str]| PanelAction::Key {
            keys: keys.iter().map(|k| k.to_string()).collect(),
            repeat: false,
            hold: false,
        };
        assert!(key(&[]).validate().is_err());
        assert!(key(&["Ctrl", "Shift"]).validate().is_err());
        assert!(key(&["Ctrl", "Ctrl", "S"]).validate().is_err());
        assert!(key(&["Hyper"]).validate().is_err());
        assert!(key(&["Ctrl", "Alt", "Shift", "Meta", "S"])
            .validate()
            .is_err());
        assert_eq!(key(&["Ctrl", "S"]).validate(), Ok(()));
        assert!(key(&["é"]).validate().is_err());
        assert!(key(&["="]).validate().is_err());
        assert_eq!(key(&["7"]).validate(), Ok(()));
        let text = |text: &str| PanelAction::Text { text: text.into() };
        assert!(text("").validate().is_err());
        assert!(text(&"a".repeat(MAX_TEXT_CHARS + 1)).validate().is_err());
        assert!(text("a\u{7}b").validate().is_err());
        let error = text("secret\u{7}").validate().unwrap_err();
        assert!(!error.contains("secret"), "errors must not echo typed text");
        assert_eq!(text("Hello there\n").validate(), Ok(()));
        assert!(PanelAction::Click {
            button: MouseButton::Left,
            count: 4
        }
        .validate()
        .is_err());
        assert!(PanelAction::OpenPanel {
            panel: BuiltInPanel::Menu(Kind::ConfirmDrag)
        }
        .validate()
        .is_err());
        let link = |id: &str| PanelAction::OpenCustomPanel { id: id.into() };
        assert!(link("").validate().is_err());
        assert!(link("My Panel").validate().is_err());
        assert!(link(&"a".repeat(MAX_PANEL_ID_LEN + 1)).validate().is_err());
        assert_eq!(link("my-panel-2").validate(), Ok(()));
        assert_eq!(
            link("0f4b9c2e-1a2b-4c3d-8e9f-0a1b2c3d4e5f").validate(),
            Ok(())
        );
    }

    #[test]
    fn search_matches_names_keywords_and_categories_case_insensitively() {
        let ids = |query: &str| {
            search(query)
                .into_iter()
                .map(|entry| entry.id)
                .collect::<Vec<_>>()
        };
        assert!(ids("CLIPBOARD").contains(&"command.copy".to_string()));
        assert!(ids("alt tab").contains(&"command.switchNext".to_string()));
        assert!(ids("media").contains(&"command.mute".to_string()));
        assert!(ids("editing").contains(&"panel.open".to_string()));
        assert!(ids("keyboard").contains(&"panel.open".to_string()));
        assert_eq!(ids("zzzz-nothing"), Vec::<String>::new());
        assert_eq!(search("").len(), catalogue().len());
    }

    #[test]
    fn every_panel_choice_is_valid_unique_and_named_by_its_label() {
        let choices = openable_panels();
        let ids: HashSet<_> = choices.iter().map(|choice| choice.id.as_str()).collect();
        assert_eq!(ids.len(), choices.len(), "choice ids clash");
        for choice in &choices {
            assert_eq!(choice.action.validate(), Ok(()), "{} is invalid", choice.id);
            assert_eq!(choice.name, choice.action.label());
        }
        // A tile saved when More actions was a page opens Home, and says so.
        let home = choices
            .iter()
            .find(|choice| choice.id == "menu.home")
            .unwrap();
        let more = PanelAction::OpenPanel {
            panel: BuiltInPanel::Menu(Kind::More),
        };
        assert_eq!(home.aliases, vec![more.clone()]);
        assert_eq!(more.validate(), Ok(()));
        assert_eq!(
            serde_json::to_value(home).unwrap()["aliases"],
            serde_json::json!([{"type": "openPanel", "panel": {"menu": "more"}}])
        );
        assert_eq!(
            serde_json::to_value(&choices[0]).unwrap(),
            serde_json::json!({"id": "panel.keyboard", "name": "Keyboard", "icon": "Keyboard", "action": {"type": "openPanel", "panel": "keyboard"}})
        );
    }

    #[test]
    fn hold_round_trips_only_for_a_single_key_outside_a_sequence() {
        let saved = serde_json::json!({"type":"key","keys":["W"],"hold":true});
        let action: PanelAction = serde_json::from_value(saved.clone()).unwrap();
        assert_eq!(action.validate(), Ok(()));
        assert_eq!(serde_json::to_value(&action).unwrap(), saved);
        assert!(PanelAction::Sequence {
            steps: vec![action.clone(), action]
        }
        .validate()
        .is_err());
        for (keys, repeat) in [
            (vec!["Shift", "W"], false),
            (vec!["Tab"], true),
            (vec!["Ctrl"], false),
        ] {
            assert!(PanelAction::Key {
                keys: keys.into_iter().map(String::from).collect(),
                repeat,
                hold: true
            }
            .validate()
            .is_err());
        }
    }

    #[test]
    fn a_key_tile_saves_repeat_only_when_it_is_on_and_only_for_keys_that_repeat() {
        let tile = |keys: &[&str], repeat| PanelAction::Key {
            keys: keys.iter().map(|key| (*key).into()).collect(),
            repeat,
            hold: false,
        };
        // A tile that does not repeat saves exactly as before.
        let once = serde_json::json!({ "type": "key", "keys": ["Ctrl", "S"] });
        assert_eq!(
            serde_json::to_value(tile(&["Ctrl", "S"], false)).unwrap(),
            once
        );
        assert_eq!(
            serde_json::from_value::<PanelAction>(once).unwrap(),
            tile(&["Ctrl", "S"], false)
        );
        let repeating =
            serde_json::json!({ "type": "key", "keys": ["Shift", "Tab"], "repeat": true });
        assert_eq!(
            serde_json::to_value(tile(&["Shift", "Tab"], true)).unwrap(),
            repeating
        );
        assert_eq!(
            serde_json::from_value::<PanelAction>(repeating).unwrap(),
            tile(&["Shift", "Tab"], true)
        );
        assert_eq!(tile(&["ArrowDown"], true).validate(), Ok(()));
        for keys in [&["Enter"][..], &["Ctrl", "S"], &["Alt", "Tab"]] {
            assert_eq!(
                tile(keys, true).validate(),
                Err(REPEAT_PROBLEM.into()),
                "{keys:?}"
            );
            assert_eq!(tile(keys, false).validate(), Ok(()));
        }
    }

    #[test]
    fn default_labels_fit_a_tile() {
        assert_eq!(
            PanelAction::Key {
                keys: vec!["Ctrl".into(), "S".into()],
                repeat: false,
                hold: false,
            }
            .label(),
            "Ctrl+S"
        );
        assert_eq!(
            PanelAction::Text {
                text: "Good morning everyone".into()
            }
            .label(),
            "Good morning"
        );
        assert_eq!(
            PanelAction::Text {
                text: "Hi
there"
                    .into()
            }
            .label(),
            "Hi there"
        );
        assert_eq!(
            PanelAction::Setting {
                setting: Setting::KeyboardLayout(KeyboardLayout::SimpleQwerty)
            }
            .label(),
            "Simple QWERTY"
        );
        assert_eq!(
            PanelAction::OpenPanel {
                panel: BuiltInPanel::Menu(Kind::Windows)
            }
            .label(),
            "Apps and windows"
        );
    }
}
