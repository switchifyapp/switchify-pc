//! Typed local scan actions. Input ownership survives failures for cleanup retries.
use crate::{
    input::{DesktopInput, InputInjector},
    point_workflow::Request,
    protocol::MouseButton,
};
use std::time::Duration;
pub fn execute<I: InputInjector>(
    input: &mut DesktopInput<I>,
    request: Request,
    modifiers_released: bool,
) -> Result<(), String> {
    if !modifiers_released || input.has_active_switch_session() {
        return Err(
            "Release modifiers and end switch forwarding before selecting an action.".into(),
        );
    }
    match request {
        Request::Sequence(steps) => {
            for step in steps {
                execute(input, step, modifiers_released)?;
            }
            Ok(())
        }
        Request::Disconnect => Err("Disconnect requires the scan controller.".into()),
        Request::Prediction { .. } | Request::PredictionMore | Request::PredictionRetry => {
            Err("Prediction requires the scan controller.".into())
        }
        Request::OpenKeyboard
        | Request::OpenMouse
        | Request::OpenPoint
        | Request::OpenSwitchify
        | Request::Close => input.release_all(),
        Request::MouseMove { dx, dy } => input.move_pointer_pixels(dx, dy).map(|_| ()),
        Request::MouseMoveAbsolute { x, y } => input.move_pointer_pixels_absolute(x, y).map(|_| ()),
        Request::PointerClick => Err(
            "Use click_pointer_keeping_drag for a switch click so a drag is not dropped.".into(),
        ),
        Request::MouseClick { right, count } => {
            if input.has_active_drag() {
                return Err("End the drag before clicking.".into());
            }
            input.click_pointer(
                if right {
                    MouseButton::Right
                } else {
                    MouseButton::Left
                },
                count,
            )
        }
        Request::MouseScroll { dy } => input.execute_repeat_scroll(0, dy).map(|_| ()),
        Request::MouseDrag => {
            if input.has_active_drag() {
                input.release_all()
            } else {
                Err("Mouse drag requires the scan controller.".into())
            }
        }
        Request::MouseSpeed(_)
        | Request::MouseMovementToggle
        | Request::MouseMonitor(..)
        | Request::MouseCycleDisplay(_) => Err("Mouse action requires the scan controller.".into()),
        Request::Keyboard(stroke) => {
            if input.has_active_drag() {
                return Err("End the active drag before typing.".into());
            }
            input.release_all()?;
            if let Some(character) = stroke.character().filter(|_| !stroke.shortcut()) {
                return input.type_text(&character.to_string());
            }
            let press = stroke
                .key_press()
                .ok_or_else(|| "Invalid keyboard action.".to_string())?;
            press_keys(input, &press)
        }
        Request::KeyboardPunctuation(punctuation) => {
            if input.has_active_drag() {
                return Err("End the active drag before typing.".into());
            }
            input.release_all()?;
            if punctuation.owned_space.is_some() {
                input.scan_chord(&["Backspace"], None)?;
            }
            input.type_text(&format!("{} ", punctuation.mark))
        }
        Request::Press(_) | Request::Hold(_) if input.has_active_drag() => {
            Err("End the active drag before pressing keys.".into())
        }
        Request::Hold(key) => {
            input.release_all()?;
            input.hold_scan_keys(&[&key.name()])
        }
        Request::Press(press) => {
            input.release_all()?;
            press_keys(input, &press)
        }
        Request::Text(text) => {
            if input.has_active_drag() {
                return Err("End the active drag before typing.".into());
            }
            input.release_all()?;
            input.type_text(&text)
        }
        Request::Command { command, point } => execute_command(input, command, point),
        Request::Setting(_) | Request::Display(_) => {
            Err("Scanning action requires the scan controller.".into())
        }
        Request::Click {
            point,
            right,
            count,
        } => {
            if input.has_active_drag() {
                return Err("End the active drag before clicking.".into());
            }
            input.click_pointer_at(
                point,
                if right {
                    MouseButton::Right
                } else {
                    MouseButton::Left
                },
                count,
                &[],
            )
        }
        Request::Scroll { point, dx, dy } => {
            input.move_pointer_absolute(point.0, point.1)?;
            input.execute_repeat_scroll(dx, dy).map(|_| ())
        }
        Request::DragStart(point) => input.start_scan_drag(point),
        Request::DragMove(point) => input.move_scan_drag(point),
        Request::DragEnd(point) => {
            let result = input.move_scan_drag(point);
            let released = input.release_all();
            result.and(released)
        }
    }
}
/// Presses a chord's keys in order and releases them in reverse.
fn press_keys<I: InputInjector>(
    input: &mut DesktopInput<I>,
    press: &crate::key_press::KeyPress,
) -> Result<(), String> {
    let names = press.names();
    let keys: Vec<&str> = names.iter().map(String::as_str).collect();
    input.scan_chord(&keys, None)
}
thread_local! { static INPUT:std::cell::RefCell<Option<DesktopInput<enigo::Enigo>>>=const{std::cell::RefCell::new(None)}; }
/// The key a symbol shares with Shift on both UK and US keyboards. A
/// shortcut presses Shift and this key, since the symbol is not a key of its
/// own. Symbols whose key differs between the two layouts are sent as they are.
/// Windows finds the key on the user's own layout when it presses the symbol.
pub(crate) fn shifted_symbol_key(symbol: char) -> Option<char> {
    if cfg!(target_os = "windows") {
        return None;
    }
    Some(match symbol {
        '!' => '1',
        '$' => '4',
        '%' => '5',
        '^' => '6',
        '&' => '7',
        '*' => '8',
        '(' => '9',
        ')' => '0',
        '_' => '-',
        '+' => '=',
        '{' => '[',
        '}' => ']',
        ':' => ';',
        '<' => ',',
        '>' => '.',
        '?' => '/',
        '|' => '\\',
        _ => return None,
    })
}

pub fn activate(request: Request) -> Result<(), String> {
    INPUT.with(|slot| {
        let mut input = slot.borrow_mut();
        if input.is_none() {
            *input = Some(DesktopInput::new(
                enigo::Enigo::new(&crate::input::injection_settings())
                    .map_err(|_| "Scan input could not be initialized.")?,
            ));
        }
        let input = input.as_mut().unwrap();
        let result = execute(input, request, crate::scan_host::modifiers_released());
        if result.is_err() {
            let _ = input.release_all();
        }
        result
    })
}
/// Left clicks at the pointer. While a drag is held the click is refused and
/// nothing is released, so the drag carries on and the scan still matches it.
pub fn click_pointer_keeping_drag() -> Result<(), String> {
    INPUT.with(|slot| {
        let mut input = slot.borrow_mut();
        if input.is_none() {
            *input = Some(DesktopInput::new(
                enigo::Enigo::new(&crate::input::injection_settings())
                    .map_err(|_| "Scan input could not be initialized.")?,
            ));
        }
        click_keeping_drag(
            input.as_mut().unwrap(),
            crate::scan_host::modifiers_released(),
        )
    })
}
fn click_keeping_drag<I: InputInjector>(
    input: &mut DesktopInput<I>,
    modifiers_released: bool,
) -> Result<(), String> {
    if input.has_active_drag() {
        return Err("End the drag before clicking.".into());
    }
    let result = execute(
        input,
        Request::MouseClick {
            right: false,
            count: 1,
        },
        modifiers_released,
    );
    if result.is_err() {
        let _ = input.release_all();
    }
    result
}
pub fn toggle_mouse_drag(point: (i32, i32)) -> Result<(), String> {
    if !crate::scan_host::modifiers_released() {
        return Err("Release modifiers before dragging.".into());
    }
    INPUT.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.is_none() {
            *slot = Some(DesktopInput::new(
                enigo::Enigo::new(&crate::input::injection_settings())
                    .map_err(|_| "Scan input could not be initialized.")?,
            ));
        }
        let input = slot.as_mut().unwrap();
        if input.has_active_switch_session() {
            return Err("End switch forwarding before dragging.".into());
        }
        let result = if input.has_active_drag() {
            input.release_all()
        } else {
            input.start_scan_drag(point)
        };
        if result.is_err() {
            let _ = input.release_all();
        }
        result
    })
}
/// The most typed characters an accepted suggestion may delete. A prefix is
/// part of one word, so anything longer is refused rather than trusted.
pub const PREDICTION_BACKSPACES: usize = 32;
/// The most characters an accepted suggestion may type.
pub const PREDICTION_TEXT: usize = 64;
/// Wait after the deletions, before typing, so the app has applied them.
const PREDICTION_DELETE_PAUSE: Duration = Duration::from_millis(15);
/// Wait between typed characters. Some apps, such as Windows 11 Notepad,
/// occasionally drop or misplace letters that arrive in one burst. At the
/// 64-character limit a suggestion takes about 200 ms to type.
const PREDICTION_CHARACTER_GAP: Duration = Duration::from_millis(3);

/// An accepted suggestion that was not fully typed.
#[derive(Debug, PartialEq, Eq)]
pub struct ReplaceFailed {
    /// Some of it was deleted or typed before it stopped, so the text near
    /// the caret is no longer what it was.
    pub changed: bool,
}

/// Replace only a prefix Switchify typed itself. Check focus and activity
/// before every Backspace and every character of the accepted suggestion.
pub fn prediction_replace(
    backspaces: usize,
    text: &str,
    mut proceed: impl FnMut() -> bool,
) -> Result<(), ReplaceFailed> {
    let unavailable = ReplaceFailed { changed: false };
    if !crate::scan_host::modifiers_released() {
        return Err(unavailable);
    }
    INPUT.with(|slot| {
        let mut slot = slot.borrow_mut();
        let input = slot.as_mut().ok_or(ReplaceFailed { changed: false })?;
        if input.has_active_switch_session() {
            return Err(unavailable);
        }
        replace_text(input, backspaces, text, std::thread::sleep, || {
            proceed() && crate::scan_host::modifiers_released()
        })
    })
}

/// Deletes, then types the suggestion one character at a time with `pause`
/// between steps, so slower apps keep up. Before each deletion or character `proceed`
/// confirms the same window still has focus and nothing is held.
fn replace_text<T: crate::input::InputInjector>(
    input: &mut DesktopInput<T>,
    backspaces: usize,
    text: &str,
    mut pause: impl FnMut(Duration),
    mut proceed: impl FnMut() -> bool,
) -> Result<(), ReplaceFailed> {
    if text.chars().count() > PREDICTION_TEXT
        || backspaces > PREDICTION_BACKSPACES
        || input.has_active_drag()
        || input.release_all().is_err()
    {
        return Err(ReplaceFailed { changed: false });
    }
    let mut changed = false;
    let mut result = Ok(());
    for _ in 0..backspaces {
        if !proceed() {
            result = Err(String::new());
            break;
        }
        result = input.scan_chord(&["Backspace"], None);
        if result.is_err() {
            break;
        }
        changed = true;
    }
    if result.is_ok() {
        if backspaces > 0 {
            pause(PREDICTION_DELETE_PAUSE);
        }
        let mut buffer = [0; 4];
        for (index, character) in text.chars().enumerate() {
            if index > 0 {
                pause(PREDICTION_CHARACTER_GAP);
            }
            if !proceed() {
                result = Err(String::new());
                break;
            }
            result = input.type_text(character.encode_utf8(&mut buffer));
            if result.is_err() {
                break;
            }
            changed = true;
        }
    }
    if result.is_err() {
        // Nothing stays held after a failure part-way through.
        let _ = input.release_all();
        return Err(ReplaceFailed { changed });
    }
    Ok(())
}
pub(crate) fn release_scan_keys() -> Result<(), String> {
    with_input_cleanup(DesktopInput::release_scan_keys)
}
pub fn cleanup() -> Result<(), String> {
    with_input_cleanup(DesktopInput::release_all)
}
fn with_input_cleanup(
    release: fn(&mut DesktopInput<enigo::Enigo>) -> Result<(), String>,
) -> Result<(), String> {
    INPUT.with(|slot| slot.borrow_mut().as_mut().map_or(Ok(()), release))
}

fn execute_command<I: InputInjector>(
    input: &mut DesktopInput<I>,
    command: crate::scan_menu::Command,
    point: (i32, i32),
) -> Result<(), String> {
    use crate::scan_menu::Command::*;
    use crate::window_placement::Placement;
    if input.has_active_drag() {
        return Err("End the active drag before choosing an action.".into());
    }
    if let Some(keys) = command.shortcut(cfg!(target_os = "macos")) {
        return input.scan_chord(&keys, None);
    }
    let modifier = match command {
        ShiftClick => Some("Shift"),
        CtrlClick => Some("Ctrl"),
        AltClick => Some("Alt"),
        MetaClick => Some("Meta"),
        _ => None,
    };
    if matches!(command, MiddleClick | TripleClick) || modifier.is_some() {
        let keys = modifier.into_iter().collect::<Vec<_>>();
        return input.scan_chord(
            &keys,
            Some((
                point,
                if command == MiddleClick {
                    MouseButton::Middle
                } else {
                    MouseButton::Left
                },
                if command == TripleClick { 3 } else { 1 },
            )),
        );
    }
    match command {
        PlayPause => input.injector.media("playPause"),
        NextTrack => input.injector.media("nextTrack"),
        PreviousTrack => input.injector.media("previousTrack"),
        VolumeUp => input.injector.media("volumeUp"),
        VolumeDown => input.injector.media("volumeDown"),
        Mute => input.injector.media("mute"),
        CloseWindow => input.injector.window("closeFocused"),
        Minimize => input.injector.window("minimizeFocused"),
        Maximize => input.injector.window("maximizeFocused"),
        SnapLeft => input.injector.place_window(Placement::Left),
        SnapRight => input.injector.place_window(Placement::Right),
        SnapTop => input.injector.place_window(Placement::Top),
        SnapBottom => input.injector.place_window(Placement::Bottom),
        SnapTopLeft => input.injector.place_window(Placement::TopLeft),
        SnapTopRight => input.injector.place_window(Placement::TopRight),
        SnapBottomLeft => input.injector.place_window(Placement::BottomLeft),
        SnapBottomRight => input.injector.place_window(Placement::BottomRight),
        CenterWindow => input.injector.place_window(Placement::Center),
        WindowToNextDisplay => input.injector.place_window(Placement::NextDisplay),
        Dictation => input.injector.dictation(),
        // Nothing may stay held while the system closes applications, this one included.
        ShutDown | Restart => {
            input.release_all()?;
            input.injector.power(if command == ShutDown {
                crate::power::Action::ShutDown
            } else {
                crate::power::Action::Restart
            })
        }
        _ => Err("Action is unavailable on this platform.".into()),
    }
}
pub fn move_to(point: (i32, i32)) -> Result<(), String> {
    INPUT.with(|slot| {
        let mut input = slot.borrow_mut();
        if input.is_none() {
            *input = Some(DesktopInput::new(
                enigo::Enigo::new(&crate::input::injection_settings())
                    .map_err(|_| "Scan input could not be initialized.")?,
            ));
        }
        input
            .as_mut()
            .unwrap()
            .move_pointer_absolute(point.0, point.1)
            .map(|_| ())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan_menu::Command;
    type TargetClick = ((i32, i32), MouseButton, u8, Vec<String>);
    #[derive(Default)]
    struct Fake {
        events: Vec<String>,
        fail_release: bool,
        fail_click: bool,
        fail_move: bool,
        fail_text: bool,
        cursor: (i32, i32),
        target_clicks: Vec<TargetClick>,
        legacy_clicks: usize,
    }
    impl InputInjector for Fake {
        fn inject_text(&mut self, text: &str) -> Result<(), String> {
            self.events.push(format!("text {text}"));
            if self.fail_text {
                Err("text failed".into())
            } else {
                Ok(())
            }
        }
        fn move_pointer(&mut self, dx: i32, dy: i32) -> Result<(), String> {
            self.events.push(format!("relative {dx} {dy}"));
            Ok(())
        }
        fn move_pointer_absolute(&mut self, x: i32, y: i32) -> Result<(), String> {
            self.events.push(format!("move {x} {y}"));
            if self.fail_move {
                return Err("move failed".into());
            }
            Ok(())
        }
        fn click_pointer_at(
            &mut self,
            point: (i32, i32),
            button: MouseButton,
            count: u8,
            modifiers: &[&str],
        ) -> Result<(), String> {
            self.move_pointer_absolute(point.0, point.1)?;
            if self.fail_click {
                return Err("click failed".into());
            }
            self.events.push(format!("click {button:?} {count}"));
            self.target_clicks.push((
                point,
                button,
                count,
                modifiers.iter().map(|key| (*key).into()).collect(),
            ));
            Ok(())
        }
        fn click_pointer(&mut self, button: MouseButton, count: u8) -> Result<(), String> {
            self.legacy_clicks += 1;
            self.events.push(format!("click {button:?} {count}"));
            if self.fail_click {
                Err("click failed".into())
            } else {
                Ok(())
            }
        }
        fn set_pointer_button(&mut self, button: MouseButton, down: bool) -> Result<(), String> {
            self.events.push(format!("button {button:?} {down}"));
            if !down && self.fail_release {
                Err("release failed".into())
            } else {
                Ok(())
            }
        }
        fn scroll(&mut self, dx: i32, dy: i32) -> Result<(), String> {
            self.events.push(format!("scroll {dx} {dy}"));
            Ok(())
        }
        fn set_key(&mut self, key: &str, down: bool) -> Result<(), String> {
            self.events.push(format!("key {key} {down}"));
            if !down && self.fail_release {
                Err("release failed".into())
            } else {
                Ok(())
            }
        }
        fn press_shortcut(&mut self, _: &[String], _: bool) -> Result<(), String> {
            panic!("Scan chords must retain failed releases")
        }
        fn media(&mut self, action: &str) -> Result<(), String> {
            self.events.push(format!("media {action}"));
            Ok(())
        }
        fn place_window(
            &mut self,
            placement: crate::window_placement::Placement,
        ) -> Result<(), String> {
            self.events.push(format!("place {placement:?}"));
            Ok(())
        }
        fn window(&mut self, action: &str) -> Result<(), String> {
            self.events.push(format!("window {action}"));
            Ok(())
        }
        fn power(&mut self, action: crate::power::Action) -> Result<(), String> {
            self.events.push(format!("power {}", action.verb()));
            Ok(())
        }
        fn dictation(&mut self) -> Result<(), String> {
            self.events.push("dictation".into());
            Ok(())
        }
    }
    #[test]
    fn accepted_predictions_delete_only_what_they_are_told_then_type() {
        let mut input = DesktopInput::new(Fake::default());
        let mut pauses = Vec::new();
        replace_text(&mut input, 0, "ter ", |d| pauses.push(d), || true).unwrap();
        assert_eq!(
            input.injector.events,
            ["text t", "text e", "text r", "text  "]
        );
        // Nothing was deleted, so typing starts at once.
        assert_eq!(pauses, [PREDICTION_CHARACTER_GAP; 3]);
        input.injector.events.clear();
        pauses.clear();
        replace_text(&mut input, 2, "Wé ", |d| pauses.push(d), || true).unwrap();
        assert_eq!(
            input.injector.events,
            [
                "key Backspace true",
                "key Backspace false",
                "key Backspace true",
                "key Backspace false",
                "text W",
                "text é",
                "text  "
            ]
        );
        assert_eq!(
            pauses,
            [
                PREDICTION_DELETE_PAUSE,
                PREDICTION_CHARACTER_GAP,
                PREDICTION_CHARACTER_GAP
            ]
        );
        input.injector.events.clear();
        pauses.clear();
        assert!(replace_text(
            &mut input,
            PREDICTION_BACKSPACES + 1,
            "x ",
            |d| pauses.push(d),
            || true
        )
        .is_err());
        assert!(replace_text(&mut input, 0, &"x".repeat(65), |d| pauses.push(d), || true).is_err());
        assert!(input.injector.events.is_empty());
        assert!(pauses.is_empty());
        // The longest suggestion stays well under a quarter of a second.
        let mut total = Duration::ZERO;
        replace_text(
            &mut input,
            PREDICTION_BACKSPACES,
            &"x".repeat(64),
            |d| total += d,
            || true,
        )
        .unwrap();
        assert!(total <= Duration::from_millis(250), "{total:?}");
        input.injector.events.clear();
        // Typing fails after the deletion: the error is reported, the rest
        // of the suggestion is not typed, and no key is left down.
        input.injector.fail_text = true;
        assert_eq!(
            replace_text(&mut input, 1, "I'm ", |_| {}, || true),
            Err(ReplaceFailed { changed: true })
        );
        assert_eq!(
            input.injector.events,
            ["key Backspace true", "key Backspace false", "text I"]
        );
        let downs = |events: &[String], down: &str| {
            events
                .iter()
                .filter(|e| e.starts_with("key ") && e.ends_with(down))
                .count()
        };
        assert_eq!(
            downs(&input.injector.events, "true"),
            downs(&input.injector.events, "false")
        );
        assert!(!input.has_active_drag());
        // Failing on the first character with nothing deleted changes nothing.
        input.injector.events.clear();
        assert_eq!(
            replace_text(&mut input, 0, "about ", |_| {}, || true),
            Err(ReplaceFailed { changed: false })
        );
        assert_eq!(input.injector.events, ["text a"]);
    }
    #[test]
    fn prediction_stops_deleting_when_focus_moves() {
        let mut input = DesktopInput::new(Fake::default());
        let mut checks = 0;
        let result = replace_text(
            &mut input,
            3,
            "Be right back ",
            |_| {},
            || {
                checks += 1;
                checks == 1
            },
        );
        assert_eq!(result, Err(ReplaceFailed { changed: true }));
        assert_eq!(
            input.injector.events,
            ["key Backspace true", "key Backspace false"]
        );
    }
    #[test]
    fn accepted_predictions_stop_typing_when_focus_moves() {
        let mut input = DesktopInput::new(Fake::default());
        let mut checks = 0;
        let result = replace_text(
            &mut input,
            0,
            "about ",
            |_| {},
            || {
                checks += 1;
                checks <= 3
            },
        );
        // Focus moved after "abo": the rest goes nowhere.
        assert_eq!(result, Err(ReplaceFailed { changed: true }));
        assert_eq!(input.injector.events, ["text a", "text b", "text o"]);
        // Focus already gone before the first character: nothing is typed.
        input.injector.events.clear();
        assert_eq!(
            replace_text(&mut input, 0, "about ", |_| {}, || false),
            Err(ReplaceFailed { changed: false })
        );
        assert!(input.injector.events.is_empty());
    }
    #[test]
    fn opening_keyboard_releases_a_drag_without_clicking_or_typing() {
        let mut input = DesktopInput::new(Fake::default());
        execute(&mut input, Request::DragStart((10, 20)), true).unwrap();
        assert!(input.has_active_drag());
        input.injector.events.clear();
        execute(&mut input, Request::OpenKeyboard, true).unwrap();
        assert!(!input.has_active_drag());
        assert_eq!(input.injector.events, ["button Left false"]);
        assert!(input.injector.target_clicks.is_empty());
        execute(&mut input, Request::DragStart((10, 20)), true).unwrap();
        input.injector.fail_release = true;
        assert!(execute(&mut input, Request::OpenKeyboard, true).is_err());
        input.injector.fail_release = false;
        input.release_all().unwrap();
        assert!(!input.has_active_drag());
    }
    #[test]
    fn a_switch_click_is_refused_during_a_drag_and_keeps_it() {
        let mut input = DesktopInput::new(Fake::default());
        click_keeping_drag(&mut input, true).unwrap();
        assert_eq!(input.injector.events, ["click Left 1"]);
        execute(&mut input, Request::DragStart((10, 20)), true).unwrap();
        let before = input.injector.events.len();
        assert_eq!(
            click_keeping_drag(&mut input, true),
            Err("End the drag before clicking.".into())
        );
        assert!(input.has_active_drag());
        assert_eq!(input.injector.events.len(), before);
        // Only the switch path may run it.
        assert!(execute(&mut input, Request::PointerClick, true).is_err());
    }
    #[test]
    fn mouse_actions_use_fake_input_and_close_releases_drag() {
        let mut input = DesktopInput::new(Fake::default());
        execute(&mut input, Request::MouseMove { dx: 4, dy: -2 }, true).unwrap();
        execute(
            &mut input,
            Request::MouseMoveAbsolute { x: 40, y: 50 },
            true,
        )
        .unwrap();
        execute(
            &mut input,
            Request::MouseClick {
                right: false,
                count: 2,
            },
            true,
        )
        .unwrap();
        execute(&mut input, Request::MouseScroll { dy: 5 }, true).unwrap();
        execute(&mut input, Request::DragStart((10, 20)), true).unwrap();
        execute(&mut input, Request::OpenPoint, true).unwrap();
        assert!(!input.has_active_drag());
        execute(&mut input, Request::DragStart((10, 20)), true).unwrap();
        execute(&mut input, Request::Close, true).unwrap();
        assert!(!input.has_active_drag());
        assert!(input.injector.events.contains(&"relative 4 -2".into()));
        assert!(input.injector.events.contains(&"move 40 50".into()));
        assert!(input.injector.events.contains(&"scroll 0 5".into()));
        assert!(input.injector.events.contains(&"button Left false".into()));
    }
    #[test]
    fn radar_takes_the_fake_pointer_along_and_never_snaps_it_back() {
        use crate::point_workflow::Workflow;
        use crate::scanning::{Action, Rect, Session, Technique};
        let screen = Rect {
            x: -1280.0,
            y: 0.0,
            width: 1280.0,
            height: 720.0,
        };
        let config = crate::point_scan::Config {
            start_with: crate::point_scan::StartWith::LastMode,
            ..Default::default()
        };
        let radar = || {
            let mut s = Session::new(Workflow::new(config.point(), screen, 1.0).unwrap(), false);
            s.action(Action::Select);
            s.technique.handle(Action::OpenMouse);
            s.technique.set_pointer(Some((-1000.0, 100.0)));
            s.technique.choose_mouse_key(crate::scan_mouse::Key::Radar);
            s
        };
        fn run(input: &mut DesktopInput<Fake>, request: Option<Request>) {
            if let Some(request) = request {
                execute(input, request, true).unwrap();
            }
        }
        fn tick(input: &mut DesktopInput<Fake>, s: &mut Session<Workflow>, ticks: usize) {
            for _ in 0..ticks {
                s.tick(100, false);
                run(input, s.take_selection());
            }
        }
        let mut input = DesktopInput::new(Fake::default());
        let mut s = radar();

        // Nothing moves while an area is highlighted.
        tick(&mut input, &mut s, 5);
        run(&mut input, s.action(Action::Select));
        run(&mut input, s.action(Action::Next));
        assert!(input.injector.events.is_empty());
        // Choosing the top right quarter in the top row takes the pointer to
        // its centre, where it stays while the beam turns.
        run(&mut input, s.action(Action::Select));
        assert_eq!(input.injector.events, ["move -320 180"]);
        tick(&mut input, &mut s, 5);
        run(&mut input, s.action(Action::Next));
        assert_eq!(input.injector.events, ["move -320 180"]);
        // Open Mouse steps back to choosing an area and leaves the pointer.
        run(&mut input, s.action(Action::OpenMouse));
        tick(&mut input, &mut s, 5);
        assert_eq!(input.injector.events, ["move -320 180"]);

        // The bottom row's left quarter, around (-960, 540), then due right.
        run(&mut input, s.action(Action::Next));
        run(&mut input, s.action(Action::Select));
        run(&mut input, s.action(Action::Select));
        for _ in 0..18 {
            run(&mut input, s.action(Action::Next));
        }
        // The marker starts at the centre, where the pointer already is.
        run(&mut input, s.action(Action::Select));
        assert_eq!(input.injector.events, ["move -320 180", "move -960 540"]);
        input.injector.events.clear();
        // At speed 2 the pointer follows 12 pixels a tick, and a step is 20.
        tick(&mut input, &mut s, 3);
        run(&mut input, s.action(Action::Next));
        // Paused, nothing moves.
        s.action(Action::Pause);
        tick(&mut input, &mut s, 5);
        s.action(Action::Pause);
        run(&mut input, s.action(Action::Select));
        assert_eq!(
            input.injector.events,
            [
                "move -948 540",
                "move -936 540",
                "move -924 540",
                "move -904 540",
                "move -904 540",
            ]
        );
        assert!(s.technique.mouse_open());
        tick(&mut input, &mut s, 5);
        assert_eq!(input.injector.events.len(), 5, "the panel moves nothing");

        // A held drag drags along, and cancelling leaves the pointer where it is.
        let mut s = radar();
        execute(&mut input, Request::DragStart((-1000, 100)), true).unwrap();
        input.injector.events.clear();
        // The top row, its left quarter, then straight up.
        run(&mut input, s.action(Action::Select));
        run(&mut input, s.action(Action::Select));
        run(&mut input, s.action(Action::Select));
        tick(&mut input, &mut s, 2);
        assert!(input.has_active_drag());
        s.action(Action::Cancel);
        tick(&mut input, &mut s, 5);
        assert_eq!(
            input.injector.events,
            ["move -960 180", "move -960 168", "move -960 156"]
        );
        // The existing cleanup still releases the drag.
        execute(&mut input, Request::OpenPoint, true).unwrap();
        assert!(!input.has_active_drag());
    }
    #[test]
    fn the_keyboard_presses_a_key_with_every_modifier_latched() {
        use crate::scan_keyboard::{Key, Stroke};
        let mut input = DesktopInput::new(Fake::default());
        execute(
            &mut input,
            Request::Keyboard(Stroke {
                key: Key::Named("F5"),
                modifiers: [true; 4],
                caps: false,
            }),
            true,
        )
        .unwrap();
        assert_eq!(
            input.injector.events,
            [
                "key Shift true",
                "key Ctrl true",
                "key Alt true",
                "key Meta true",
                "key F5 true",
                "key F5 false",
                "key Meta false",
                "key Alt false",
                "key Ctrl false",
                "key Shift false"
            ]
        );
    }
    #[test]
    fn keyboard_text_chords_and_current_focus_use_fake_input() {
        use crate::scan_keyboard::{Key, Stroke};
        let mut input = DesktopInput::new(Fake::default());
        execute(&mut input, Request::OpenKeyboard, true).unwrap();
        assert!(input.injector.events.is_empty());
        execute(
            &mut input,
            Request::Keyboard(Stroke {
                key: Key::Character('3', '£'),
                modifiers: [true, false, false, false],
                caps: false,
            }),
            true,
        )
        .unwrap();
        assert_eq!(input.injector.events, ["text £"]);
        input.injector.events.clear();
        execute(
            &mut input,
            Request::Keyboard(Stroke {
                key: Key::Character('a', 'A'),
                modifiers: [false, true, false, false],
                caps: false,
            }),
            true,
        )
        .unwrap();
        assert_eq!(
            input.injector.events,
            [
                "key Ctrl true",
                "key A true",
                "key A false",
                "key Ctrl false"
            ]
        );
        input.injector.events.clear();
        execute(
            &mut input,
            Request::Keyboard(Stroke {
                key: Key::Named("Escape"),
                modifiers: [false; 4],
                caps: false,
            }),
            true,
        )
        .unwrap();
        assert_eq!(
            input.injector.events,
            ["key Escape true", "key Escape false"]
        );
    }
    #[test]
    fn smart_punctuation_edits_only_an_owned_space_and_cleans_up_failures() {
        use crate::scan_keyboard::{Punctuation, TypingContext};
        let owned = Some(TypingContext {
            foreground: 1,
            activity: 2,
        });
        let mut input = DesktopInput::new(Fake::default());
        execute(
            &mut input,
            Request::KeyboardPunctuation(Punctuation {
                mark: '.',
                owned_space: owned,
            }),
            true,
        )
        .unwrap();
        assert_eq!(
            input.injector.events,
            ["key Backspace true", "key Backspace false", "text . "]
        );
        input.injector.events.clear();
        execute(
            &mut input,
            Request::KeyboardPunctuation(Punctuation {
                mark: ',',
                owned_space: None,
            }),
            true,
        )
        .unwrap();
        assert_eq!(input.injector.events, ["text , "]);
        input.injector.events.clear();
        input.injector.fail_text = true;
        assert!(execute(
            &mut input,
            Request::KeyboardPunctuation(Punctuation {
                mark: '?',
                owned_space: owned
            }),
            true
        )
        .is_err());
        assert_eq!(
            input.injector.events,
            ["key Backspace true", "key Backspace false", "text ? "]
        );
        input.injector.fail_text = false;
        input.release_all().unwrap();
    }
    #[test]
    #[cfg(target_os = "windows")]
    fn symbol_shortcuts_send_the_symbol_for_the_layout_to_resolve() {
        use crate::scan_keyboard::{Key, Stroke};
        for symbol in ['+', '{', '?', '@'] {
            let mut input = DesktopInput::new(Fake::default());
            execute(
                &mut input,
                Request::Keyboard(Stroke {
                    key: Key::Character(symbol, symbol),
                    modifiers: [false, true, false, false],
                    caps: false,
                }),
                true,
            )
            .unwrap();
            assert_eq!(
                input.injector.events,
                [
                    "key Ctrl true".to_string(),
                    format!("key {symbol} true"),
                    format!("key {symbol} false"),
                    "key Ctrl false".to_string(),
                ]
            );
        }
    }
    #[test]
    #[cfg(not(target_os = "windows"))]
    fn numeric_operator_shortcuts_include_required_shift_and_release_every_key() {
        use crate::scan_keyboard::{Key, Stroke};
        for (operator, native_key) in [('+', "="), ('*', "8"), ('{', "["), ('?', "/"), ('_', "-")] {
            let mut input = DesktopInput::new(Fake::default());
            execute(
                &mut input,
                Request::Keyboard(Stroke {
                    key: Key::Character(operator, operator),
                    modifiers: [false, true, false, false],
                    caps: false,
                }),
                true,
            )
            .unwrap();
            assert_eq!(
                input.injector.events,
                [
                    "key Shift true".to_string(),
                    "key Ctrl true".to_string(),
                    format!("key {native_key} true"),
                    format!("key {native_key} false"),
                    "key Ctrl false".to_string(),
                    "key Shift false".to_string(),
                ]
            );
        }
    }
    #[test]
    fn start_presses_the_windows_key_alone_or_opens_spotlight_on_a_mac() {
        let command = Command::Start;
        assert_eq!(command.shortcut(false), Some(vec!["Meta"]));
        assert_eq!(command.shortcut(true), Some(vec!["Meta", "Space"]));
        assert!(command.stays_open() && !command.at_point());
        let mut input = DesktopInput::new(Fake::default());
        execute(
            &mut input,
            Request::Command {
                command,
                point: (0, 0),
            },
            true,
        )
        .unwrap();
        let expected: &[&str] = if cfg!(target_os = "macos") {
            &[
                "key Meta true",
                "key Space true",
                "key Space false",
                "key Meta false",
            ]
        } else {
            &["key Meta true", "key Meta false"]
        };
        assert_eq!(input.injector.events, expected);
    }
    #[test]
    fn dictation_presses_windows_h_or_the_dictation_menu_item_on_a_mac() {
        let command = Command::Dictation;
        assert_eq!(command.shortcut(false), Some(vec!["Meta", "H"]));
        assert_eq!(command.shortcut(true), None);
        assert!(command.stays_open() && !command.at_point() && !command.repeats());
        let mut input = DesktopInput::new(Fake::default());
        execute(
            &mut input,
            Request::Command {
                command,
                point: (0, 0),
            },
            true,
        )
        .unwrap();
        let expected: &[&str] = if cfg!(target_os = "macos") {
            &["dictation"]
        } else {
            &[
                "key Meta true",
                "key H true",
                "key H false",
                "key Meta false",
            ]
        };
        assert_eq!(input.injector.events, expected);
    }
    #[test]
    fn a_sequence_stops_at_the_first_failed_input() {
        let mut input = DesktopInput::new(Fake::default());
        let sequence = || {
            Request::Sequence(vec![
                Request::Press(crate::key_press::KeyPress::parse(&["A"]).unwrap()),
                Request::Text("one".into()),
                Request::Text("two".into()),
            ])
        };
        execute(&mut input, sequence(), true).unwrap();
        assert_eq!(
            input.injector.events,
            ["key A true", "key A false", "text one", "text two"]
        );
        input.injector.events.clear();
        input.injector.fail_text = true;
        assert!(execute(&mut input, sequence(), true).is_err());
        assert_eq!(
            input.injector.events,
            ["key A true", "key A false", "text one"]
        );
    }

    #[test]
    fn holding_sends_one_down_and_retries_a_failed_release() {
        let mut input = DesktopInput::new(Fake::default());
        let hold = Request::Hold(crate::key_press::Key::Character('W'));
        execute(&mut input, hold, true).unwrap();
        assert_eq!(input.injector.events, ["key W true"]);
        input.injector.fail_release = true;
        assert!(input.release_scan_keys().is_err());
        input.injector.fail_release = false;
        input.release_all().unwrap();
        let released = input.injector.events.clone();
        assert_eq!(released.last().unwrap(), "key W false");
        input.release_scan_keys().unwrap();
        assert_eq!(input.injector.events, released);
    }

    #[test]
    fn panel_chords_and_text_use_fake_input_and_wait_for_a_drag_to_end() {
        let mut input = DesktopInput::new(Fake::default());
        execute(
            &mut input,
            Request::Press(crate::key_press::KeyPress::parse(&["Ctrl", "S"]).unwrap()),
            true,
        )
        .unwrap();
        assert_eq!(
            input.injector.events,
            [
                "key Ctrl true",
                "key S true",
                "key S false",
                "key Ctrl false"
            ]
        );
        input.injector.events.clear();
        execute(&mut input, Request::Text("Hello there".into()), true).unwrap();
        assert_eq!(input.injector.events, ["text Hello there"]);
        input.injector.events.clear();
        execute(&mut input, Request::DragStart((10, 20)), true).unwrap();
        assert!(execute(&mut input, Request::Text("x".into()), true).is_err());
        assert!(execute(
            &mut input,
            Request::Press(crate::key_press::KeyPress::parse(&["A"]).unwrap()),
            true
        )
        .is_err());
        assert!(!input
            .injector
            .events
            .iter()
            .any(|e| e.starts_with("text") || e.starts_with("key")));
    }

    #[test]
    fn keyboard_releases_failed_keys_and_rejects_external_modifiers() {
        use crate::scan_keyboard::{Key, Stroke};
        let request = Request::Keyboard(Stroke {
            key: Key::Named("Tab"),
            modifiers: [true, false, false, false],
            caps: false,
        });
        let mut input = DesktopInput::new(Fake {
            fail_release: true,
            ..Default::default()
        });
        assert!(execute(&mut input, request.clone(), true).is_err());
        input.injector.fail_release = false;
        input.release_all().unwrap();
        assert!(input
            .injector
            .events
            .ends_with(&["key Tab false".into(), "key Shift false".into()]));
        input.injector.events.clear();
        assert!(execute(&mut input, request, false).is_err());
        assert!(input.injector.events.is_empty());
    }
    #[test]
    fn every_scan_click_uses_target_even_while_cursor_readback_is_stale() {
        for point in [(-1600, -200), (3600, 1200)] {
            let mut cases = vec![
                (
                    crate::point_workflow::default_click(point),
                    MouseButton::Left,
                    1,
                    vec![],
                ),
                (
                    Request::Click {
                        point,
                        right: true,
                        count: 1,
                    },
                    MouseButton::Right,
                    1,
                    vec![],
                ),
                (
                    Request::Click {
                        point,
                        right: false,
                        count: 2,
                    },
                    MouseButton::Left,
                    2,
                    vec![],
                ),
            ];
            for (command, button, count, keys) in [
                (Command::MiddleClick, MouseButton::Middle, 1, vec![]),
                (Command::TripleClick, MouseButton::Left, 3, vec![]),
                (
                    Command::ShiftClick,
                    MouseButton::Left,
                    1,
                    vec!["Shift".into()],
                ),
                (
                    Command::CtrlClick,
                    MouseButton::Left,
                    1,
                    vec!["Ctrl".into()],
                ),
                (Command::AltClick, MouseButton::Left, 1, vec!["Alt".into()]),
                (
                    Command::MetaClick,
                    MouseButton::Left,
                    1,
                    vec!["Meta".into()],
                ),
            ] {
                cases.push((Request::Command { command, point }, button, count, keys));
            }
            for (request, button, count, keys) in cases {
                let mut input = DesktopInput::new(Fake {
                    cursor: (15, 20),
                    ..Default::default()
                });
                execute(&mut input, request, true).unwrap();
                assert_eq!(input.injector.cursor, (15, 20));
                assert_eq!(input.injector.legacy_clicks, 0);
                assert_eq!(input.injector.target_clicks, [(point, button, count, keys)]);
                assert!(!input.has_active_drag());
            }
        }
    }

    #[test]
    fn failed_point_move_never_clicks_and_cleanup_releases_owned_input() {
        for command in [None, Some(Command::ShiftClick)] {
            let mut input = DesktopInput::new(Fake {
                fail_move: true,
                ..Default::default()
            });
            let point = (-900, 400);
            let request = command.map_or(crate::point_workflow::default_click(point), |command| {
                Request::Command { command, point }
            });
            assert!(execute(&mut input, request, true).is_err());
            assert!(input.injector.target_clicks.is_empty());
            assert_eq!(input.injector.legacy_clicks, 0);
            input.release_all().unwrap();
            assert!(!input.has_active_drag());
        }
    }

    #[test]
    fn scanning_menu_scrolls_all_four_directions_and_repeats_without_leaving_menu() {
        use crate::point_scan::Config;
        use crate::point_workflow::{Phase, Workflow, WorkflowPhase};
        use crate::scanning::{Action, Rect, Session, Technique};

        for automatic in [false, true] {
            for (row, column, dx, dy) in [(0, 0, 0, 3), (0, 1, 0, -3), (1, 0, -3, 0), (1, 1, 3, 0)]
            {
                let workflow = Workflow::new(
                    Config {
                        block_interval_ms: 250,
                        start_with: crate::point_scan::StartWith::LastMode,
                        ..Config::default()
                    }
                    .point(),
                    Rect {
                        x: -500.0,
                        y: 50.0,
                        width: 1000.0,
                        height: 800.0,
                    },
                    1.0,
                )
                .unwrap();
                let mut session = Session::new(workflow, automatic);
                for action in [
                    Action::Select,
                    Action::Select,
                    Action::Select,
                    Action::Next,
                    Action::Select,
                    Action::Select,
                ] {
                    assert_eq!(session.action(action), None);
                }
                for _ in 0..row {
                    assert_eq!(session.action(Action::Next), None);
                }
                assert_eq!(session.action(Action::Select), None);
                for _ in 0..column {
                    assert_eq!(session.action(Action::Next), None);
                }
                let mut input = DesktopInput::new(Fake::default());
                for _ in 0..2 {
                    let before = session.frame().tiles;
                    session.tick(100, false);
                    let request = session.action(Action::Select).unwrap();
                    assert_eq!(
                        request,
                        Request::Scroll {
                            point: (-500, 50),
                            dx,
                            dy
                        }
                    );
                    execute(&mut input, request, true).unwrap();
                    assert_eq!(
                        session.technique.phase(),
                        Phase::Workflow(WorkflowPhase::Menu)
                    );
                    session.tick(100, false);
                    assert_eq!(session.frame().tiles, before);
                    assert_eq!(session.take_selection(), None);
                }
                assert_eq!(
                    input.injector.events,
                    vec![
                        "move -500 50".to_string(),
                        format!("scroll {dx} {dy}"),
                        "move -500 50".to_string(),
                        format!("scroll {dx} {dy}"),
                    ]
                );
            }
        }
    }
    #[test]
    fn resetting_an_executing_drag_releases_input_and_retains_failed_cleanup_for_retry() {
        let mut input = DesktopInput::new(Fake::default());
        execute(&mut input, Request::DragStart((100, 200)), true).unwrap();
        execute(&mut input, Request::DragMove((150, 250)), true).unwrap();
        input.injector.fail_release = true;
        assert!(input.release_all().is_err());
        assert!(input.has_active_drag());
        input.injector.fail_release = false;
        input.release_all().unwrap();
        assert!(!input.has_active_drag());
        assert!(input
            .injector
            .events
            .ends_with(&["button Left false".into()]));
    }
    #[test]
    fn editing_shortcuts_preserve_focus_and_release_keys_in_reverse_order() {
        let mut input = DesktopInput::new(Fake::default());
        execute(
            &mut input,
            Request::Command {
                command: Command::Copy,
                point: (100, 200),
            },
            true,
        )
        .unwrap();
        let primary = if cfg!(target_os = "macos") {
            "Meta"
        } else {
            "Ctrl"
        };
        assert_eq!(
            input.injector.events,
            vec![
                format!("key {primary} true"),
                "key C true".into(),
                "key C false".into(),
                format!("key {primary} false")
            ]
        );
    }
    #[test]
    fn modified_click_and_failures_release_every_owned_key_and_button() {
        let mut input = DesktopInput::new(Fake {
            fail_click: true,
            fail_release: true,
            ..Default::default()
        });
        assert!(execute(
            &mut input,
            Request::Command {
                command: Command::ShiftClick,
                point: (100, 200)
            },
            true
        )
        .is_err());
        assert!(input.has_active_drag());
        input.injector.fail_release = false;
        input.release_all().unwrap();
        assert!(!input.has_active_drag());
        assert!(input
            .injector
            .events
            .ends_with(&["key Shift false".into(), "button Left false".into()]));
    }
    #[test]
    fn platform_mappings_and_input_marker_are_explicit() {
        assert_eq!(
            Command::Redo.shortcut(true).unwrap(),
            ["Meta", "Shift", "Z"]
        );
        assert_eq!(Command::Redo.shortcut(false).unwrap(), ["Ctrl", "Y"]);
        assert_eq!(Command::CloseWindow.shortcut(false).unwrap(), ["Alt", "F4"]);
        assert_eq!(Command::CloseWindow.shortcut(true), None);
        assert!(crate::input::own_input(crate::input::SCAN_EVENT_MARKER));
        assert!(!crate::input::own_input(0));
        assert!(!crate::input::own_input(1234));
    }
    #[cfg(target_os = "macos")]
    #[test]
    fn close_window_uses_native_window_action_without_typing_or_clicking() {
        let mut input = DesktopInput::new(Fake::default());
        execute(
            &mut input,
            Request::Command {
                command: Command::CloseWindow,
                point: (100, 200),
            },
            true,
        )
        .unwrap();
        assert_eq!(input.injector.events, ["window closeFocused"]);
    }
    #[test]
    fn move_window_commands_place_the_window_without_typing_or_clicking() {
        use crate::window_placement::Placement;
        for (command, placement) in [
            (Command::SnapLeft, Placement::Left),
            (Command::SnapRight, Placement::Right),
            (Command::SnapTop, Placement::Top),
            (Command::SnapBottom, Placement::Bottom),
            (Command::SnapTopLeft, Placement::TopLeft),
            (Command::SnapTopRight, Placement::TopRight),
            (Command::SnapBottomLeft, Placement::BottomLeft),
            (Command::SnapBottomRight, Placement::BottomRight),
            (Command::CenterWindow, Placement::Center),
            (Command::WindowToNextDisplay, Placement::NextDisplay),
        ] {
            assert!(command.shortcut(false).is_none() && command.shortcut(true).is_none());
            assert!(command.stays_open() && !command.at_point());
            let mut input = DesktopInput::new(Fake::default());
            execute(
                &mut input,
                Request::Command {
                    command,
                    point: (100, 200),
                },
                true,
            )
            .unwrap();
            assert_eq!(input.injector.events, [format!("place {placement:?}")]);
        }
    }
    #[test]
    fn power_commands_release_owned_input_then_ask_the_system_once() {
        for (command, name) in [
            (Command::ShutDown, "power shut down"),
            (Command::Restart, "power restart"),
        ] {
            // A drag in progress blocks the request, like every other command.
            let mut input = DesktopInput::new(Fake::default());
            execute(&mut input, Request::DragStart((10, 20)), true).unwrap();
            let request = Request::Command {
                command,
                point: (10, 20),
            };
            assert!(execute(&mut input, request.clone(), true).is_err());
            assert!(!input.injector.events.iter().any(|e| e.starts_with("power")));
            execute(&mut input, Request::OpenPoint, true).unwrap();

            // A key left down by a failed release is let go before the system
            // starts closing applications.
            let mut input = DesktopInput::new(Fake {
                fail_release: true,
                ..Default::default()
            });
            assert!(input.scan_chord(&["Shift"], None).is_err());
            input.injector.fail_release = false;
            input.injector.events.clear();
            execute(&mut input, request, true).unwrap();
            assert_eq!(input.injector.events, ["key Shift false", name]);
            assert_eq!(command.shortcut(true), None);
            assert_eq!(command.shortcut(false), None);
        }
    }
    #[test]
    fn media_commands_execute_once() {
        let mut input = DesktopInput::new(Fake::default());
        execute(
            &mut input,
            Request::Command {
                command: Command::VolumeUp,
                point: (0, 0),
            },
            true,
        )
        .unwrap();
        assert_eq!(input.injector.events, ["media volumeUp"]);
    }
}
