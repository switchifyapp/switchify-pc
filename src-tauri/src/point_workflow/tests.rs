use super::*;
use crate::scan_mouse::MousePage;
use crate::{panel_extras::PanelExtras, point_scan::Config, scanning::Session};

/// The key press a panel tile with these keys makes.
fn press(keys: &[&str]) -> crate::key_press::KeyPress {
    crate::key_press::KeyPress::parse(keys).unwrap()
}

/// The 1280x720 display most of these scans run on.
const SCREEN: Rect = Rect {
    x: 0.0,
    y: 0.0,
    width: 1280.0,
    height: 720.0,
};
/// A display left of the main one, for scans that start from Home.
const LEFT_SCREEN: Rect = Rect {
    x: -1000.0,
    y: 20.0,
    width: 1000.0,
    height: 800.0,
};
/// A frame update with movement on, nothing paused and no switch held.
const MOVING: UpdateContext = UpdateContext {
    movement_enabled: true,
    paused: false,
    switch_held: false,
};

/// A workflow for `config` on `screen` at a scale of 1.
fn workflow_on(config: &Config, screen: Rect) -> Workflow {
    Workflow::new(config.point(), screen, 1.0).unwrap()
}

/// Panel extras that give one panel these tiles.
fn extras_on(
    target: ExtraTarget,
    extras: PanelExtras,
) -> std::collections::BTreeMap<ExtraTarget, PanelExtras> {
    std::collections::BTreeMap::from([(target, extras)])
}

/// Panel extras that add these rows to one panel.
fn extra_rows(
    target: ExtraTarget,
    rows: crate::panel_extras::Rows,
) -> std::collections::BTreeMap<ExtraTarget, PanelExtras> {
    extras_on(target, PanelExtras::rows(rows))
}

/// The area Radar highlights. Its fill sits just inside, under the rounded outline.
fn radar_highlight(frame: &Frame) -> Rect {
    let fill = frame.fills[0];
    let by = frame.sketch.as_ref().unwrap().width * 1.5;
    Rect {
        x: fill.x - by,
        y: fill.y - by,
        width: fill.width + by * 2.0,
        height: fill.height + by * 2.0,
    }
}

/// A session that has just chosen Radar on the mouse panel, with the pointer
/// in the middle of the display.
fn radar_session(config: &Config) -> Session<Workflow> {
    let mut session = Session::new(workflow_on(config, SCREEN), false);
    session.action(Action::Select);
    session.technique.handle(Action::OpenMouse);
    session.technique.set_pointer(Some((640.0, 360.0)));
    session.technique.mouse_key(crate::scan_mouse::Key::Radar);
    session
}

/// Select starts the last mode, as these scans were written for.
fn last_mode() -> Config {
    Config {
        start_with: crate::point_scan::StartWith::LastMode,
        ..Config::default()
    }
}
fn home_session() -> Session<Workflow> {
    Session::new(
        workflow_on(
            &Config {
                block_interval_ms: 250,
                ..Config::default()
            },
            LEFT_SCREEN,
        ),
        false,
    )
}
/// The next scan, made the way the runtime makes it when Select starts one.
fn next_session(previous: &Session<Workflow>) -> Session<Workflow> {
    let mut next = home_session();
    next.technique.resume_from(&previous.technique);
    next
}
fn choose_in(s: &mut Session<Workflow>, row: usize, column: usize) -> Option<Request> {
    for _ in 0..row {
        s.action(Action::Next);
    }
    assert_eq!(s.action(Action::Select), None);
    for _ in 0..column {
        s.action(Action::Next);
    }
    s.action(Action::Select)
}

#[test]
fn grid_progress_is_drawn_on_rows_and_cells_but_not_sweeping_lines() {
    let mut config = Config {
        mode: crate::point_scan::Mode::Grid,
        block_interval_ms: 500,
        ..last_mode()
    };
    config.scan_preferences.scan_progress = true;
    let mut session = Session::new(workflow_on(&config, LEFT_SCREEN), true);
    for vertical in [true, false] {
        session.action(Action::Select);
        session.tick(250, false);
        for forward in [true, false] {
            if !forward {
                session.action(Action::Reverse);
            }
            let frame = session.frame();
            let line = frame.foreground.unwrap();
            let highlight = frame.fills[0];
            let centre = (
                highlight.x + highlight.width / 2.0,
                highlight.y + highlight.height / 2.0,
            );
            let [crate::scan_sketch::Shape::TimeRemaining { from, to }] = line.shapes.as_slice()
            else {
                panic!("expected a countdown line");
            };
            assert_eq!(*from, centre);
            if vertical {
                assert_eq!(to.0, centre.0);
                assert_eq!(to.1 > centre.1, forward);
            } else {
                assert_eq!(to.1, centre.1);
                assert_eq!(to.0 > centre.0, forward);
            }
            let bitmap = line.draw(line.bounds, 1.0).unwrap();
            assert!(bitmap.data().iter().any(|byte| *byte != 0));
        }
    }
    session.action(Action::Select);
    assert!(session.frame().foreground.is_none());
}

#[test]
fn remaining_time_tracks_the_highlight_and_freezes_while_held() {
    fn bar(session: &Session<Workflow>) -> f64 {
        let sketch = session.frame().foreground.unwrap();
        let Some(crate::scan_sketch::Shape::TimeRemaining { from, to }) = sketch.shapes.last()
        else {
            panic!("missing scan bar");
        };
        (to.0 - from.0).hypot(to.1 - from.1)
    }

    for (enabled, automatic) in [(false, true), (true, false), (true, true)] {
        let mut config = Config {
            automatic,
            block_interval_ms: 500,
            ..Config::default()
        };
        config.scan_preferences.scan_progress = enabled;
        let mut session = Session::new(workflow_on(&config, LEFT_SCREEN), automatic);
        session.action(Action::Select);
        if !enabled || !automatic {
            assert!(session.frame().foreground.is_none());
            continue;
        }
        let full = bar(&session);
        assert!(full > 0.0);
        session.tick(250, false);
        assert!((bar(&session) - full / 2.0).abs() < 0.01);
        session.tick(250, true);
        assert!((bar(&session) - full / 2.0).abs() < 0.01);
        session.action(Action::Pause);
        session.tick(250, false);
        assert!(session.frame().foreground.is_none());
        session.action(Action::Pause);
        assert!((bar(&session) - full / 2.0).abs() < 0.01);
        session.tick(250, false);
        assert!((bar(&session) - full).abs() < 0.01);
        session.reset();
        assert!(session.frame().foreground.is_none());
    }
}

#[test]
fn select_opens_home_until_an_action_lets_the_next_select_continue() {
    let mut s = home_session();
    assert_eq!(s.action(Action::Select), None);
    assert!(s.technique.home_open());
    assert_eq!(s.technique.menu.kind, Kind::Home);
    assert!(s.technique.follows_foreground());
    let frame = s.technique.frame();
    // Home is docked like the panels, at the bottom of the screen by default.
    let panel = frame.tiles[0].rect;
    assert!(frame.tiles[0].is_panel_background());
    assert!((panel.x + panel.width / 2.0 + 500.0).abs() < 0.001);
    assert!((panel.y + panel.height - 820.0).abs() < 0.001);
    assert!(frame.label.is_none());
    // No chosen point is marked, because Home has none.
    assert!(frame.strips.is_empty());

    assert_eq!(choose_in(&mut s, 0, 0), Some(Request::OpenPoint));
    assert!(matches!(s.technique.phase(), Phase::Point(_)));
    assert!(s.technique.follows_foreground());
    s.action(Action::Select);
    s.action(Action::Select);
    assert_eq!(s.technique.menu.kind, Kind::Actions);
    assert!(!s.technique.home_open());
    assert!(matches!(
        choose_in(&mut s, 0, 0),
        Some(Request::Click { right: false, .. })
    ));
    assert!(!s.active());

    // After an action, Select carries on with point scanning.
    let mut s = next_session(&s);
    s.action(Action::Select);
    assert!(matches!(s.technique.phase(), Phase::Point(_)));
    // Stopping means starting afresh from Home.
    s.action(Action::Stop);
    let mut s = next_session(&s);
    s.action(Action::Select);
    assert!(s.technique.home_open());
}

#[test]
fn a_point_scan_that_times_out_starts_afresh_from_home() {
    let mut s = home_session();
    s.action(Action::Select);
    choose_in(&mut s, 0, 0);
    s.technique.resume = true;
    for _ in 0..100_000 {
        if !s.active() {
            break;
        }
        s.tick(100, false);
        assert_eq!(s.take_selection(), None);
    }
    assert!(!s.active());
    let mut s = next_session(&s);
    s.action(Action::Select);
    assert!(s.technique.home_open());
}

#[test]
fn home_commands_return_to_home_and_close_or_switchify_end_scanning() {
    use crate::scan_menu::Command;
    let mut s = home_session();
    s.action(Action::Select);
    assert_eq!(choose_in(&mut s, 1, 0), None);
    assert_eq!(s.technique.menu.kind, Kind::Windows);
    assert!(s.technique.home_open());
    assert!(s.technique.follows_foreground());
    assert_eq!(
        choose_in(&mut s, 0, 0),
        Some(Request::Command {
            command: Command::SwitchNext,
            point: (0, 0),
        })
    );
    assert_eq!(s.technique.menu.kind, Kind::Home);
    assert!(s.technique.parent_menu.is_empty());
    assert!(s.active());

    // Close menu shares Home's last row with Scanning.
    crate::prediction::assert_ends_prediction(|| {
        assert_eq!(choose_in(&mut s, 3, 1), None);
    });
    assert!(!s.active());

    // Open Switchify is the first item in Scanning.
    let mut s = next_session(&s);
    s.action(Action::Select);
    assert_eq!(choose_in(&mut s, 3, 0), None);
    assert_eq!(s.technique.menu.kind, Kind::Scanning);
    assert_eq!(choose_in(&mut s, 0, 0), Some(Request::OpenSwitchify));
    assert!(!s.active());

    let mut s = next_session(&s);
    s.action(Action::Select);
    assert!(s.technique.home_open());
    // Back from a Home group returns to Home.
    choose_in(&mut s, 1, 1);
    assert_eq!(s.technique.menu.kind, Kind::Editing);
    assert_eq!(choose_in(&mut s, 3, 0), None);
    assert_eq!(s.technique.menu.kind, Kind::Home);
    assert!(s.technique.home_open());
}

#[test]
fn keyboard_from_home_returns_home_and_failures_stay_in_home() {
    let mut s = home_session();
    s.action(Action::Select);
    assert_eq!(choose_in(&mut s, 0, 2), Some(Request::OpenKeyboard));
    assert!(!s.technique.home_open());
    s.technique.execution_succeeded();
    assert_eq!(
        s.technique.phase(),
        Phase::Workflow(WorkflowPhase::Keyboard)
    );
    s.technique.keyboard_closed();
    assert!(s.technique.home_open());
    assert_eq!(s.technique.returns_to, None);

    assert_eq!(choose_in(&mut s, 0, 2), Some(Request::OpenKeyboard));
    s.execution_failed("Keyboard unavailable.".into());
    assert_eq!(s.technique.menu.kind, Kind::Home);
    assert!(s.technique.error.is_some());
    assert_eq!(s.technique.returns_to, None);

    // A failed Home command is reported in Home too.
    s.action(Action::Select);
    choose_in(&mut s, 1, 0);
    choose_in(&mut s, 0, 0);
    s.execution_failed("Action is unavailable on this platform.".into());
    assert_eq!(s.technique.menu.kind, Kind::Home);
}

fn board(id: &str, name: &str, cells: Vec<Vec<(&str, PanelAction)>>) -> CustomPanel {
    CustomPanel {
        id: id.into(),
        version: 1,
        name: name.into(),
        description: String::new(),
        rows: cells
            .into_iter()
            .map(|row| {
                row.into_iter()
                    .map(|(label, action)| crate::custom_panels::Cell {
                        label: label.into(),
                        action,
                        span: 1,
                        color: None,
                        show_icon: false,
                    })
                    .collect()
            })
            .collect(),
    }
}

/// A scan whose menus start from the top again after each action, so a
/// test can choose by row and column every time.
fn board_session(panels: Vec<CustomPanel>) -> Session<Workflow> {
    let mut config = Config {
        block_interval_ms: 250,
        ..Config::default()
    };
    config.scan_preferences.start_from = crate::scan_preferences::StartFrom::Beginning;
    let mut session = Session::new(workflow_on(&config, LEFT_SCREEN), false);
    session.technique.set_panels(panels);
    session
}

fn paired_phone(id: &str, name: &str) -> crate::state::PairedDeviceView {
    crate::state::PairedDeviceView {
        device_id: id.into(),
        device_name: name.into(),
        paired_at: 1,
        last_seen_at: None,
    }
}

#[test]
fn remote_home_uses_plain_disconnect_without_a_device_name() {
    for name in [
        None,
        Some("  "),
        Some(crate::phone_messages::CONNECTED_DEVICE_PLACEHOLDER),
    ] {
        let mut session = home_session();
        let phone = name.map(|name| paired_phone("remote", name));
        session
            .technique
            .set_remote_scanning("remote", phone.as_slice());
        session.action(Action::Select);
        assert_eq!(
            session.technique.menu.frame_labels().last().unwrap(),
            &["Disconnect"]
        );
    }
}

#[test]
fn remote_home_can_disconnect_even_after_rearranging_it() {
    let mut session = home_session();
    let devices = [
        paired_phone("other", "Other phone"),
        paired_phone("remote", "Pixel 9"),
    ];
    session.technique.set_remote_scanning("remote", &devices);
    let mut home = crate::builtin_panels::default_document(Kind::Home);
    home.rows.swap(0, 1);
    session
        .technique
        .set_menu_overrides([(Kind::Home, home)].into());
    session.action(Action::Select);
    let rows = session.technique.menu.frame_labels();
    assert_eq!(rows.last().unwrap(), &["Disconnect Pixel 9"]);
    for _ in 1..rows.len() {
        session.action(Action::Next);
    }
    assert_eq!(session.action(Action::Select), Some(Request::Disconnect));
    assert!(session.active());
    assert!(session.technique.retain_panel());
    assert!(session.technique.home_open());
    assert!(!session
        .technique
        .menu
        .frame_labels()
        .iter()
        .flatten()
        .any(|label| label.starts_with("Disconnect")));
}

#[test]
fn disconnect_keeps_the_open_panel_but_drops_drag_and_point_scans() {
    let mut session = board_session(vec![crate::custom_panels::sample("greetings", "Greetings")]);
    session.action(Action::OpenCustomPanel("greetings".into()));
    let workflow = &mut session.technique;
    assert!(workflow.retain_panel());
    assert_eq!(workflow.menu.custom_id.as_deref(), Some("greetings"));
    workflow.selected(Item::Keyboard);
    workflow.execution_succeeded();
    use crate::scan_keyboard::{Modifier, Page};
    workflow.keyboard.pages = crate::scan_panel::Pages::Showing(Page::Symbols);
    workflow.keyboard.modifiers[1] = Modifier::Locked;
    assert!(workflow.retain_panel());
    assert!(workflow.keyboard_open());
    assert_eq!(workflow.keyboard.pages.current(), Page::Symbols);
    assert_eq!(workflow.keyboard.modifiers, [Modifier::Off; 4]);
    // A hidden panel is kept as it is: hidden, and in place for Select.
    workflow.handle(Action::HidePanel);
    assert!(workflow.retain_panel());
    assert_eq!(
        workflow.phase(),
        Phase::Workflow(WorkflowPhase::PanelHidden)
    );
    assert_eq!(workflow.handle(Action::Select), None);
    assert!(workflow.keyboard_open());
    assert_eq!(workflow.keyboard.pages.current(), Page::Symbols);
    workflow.open_mouse(true);
    workflow.mouse.dragging = true;
    workflow.pending = Some(Request::MouseDrag);
    assert!(workflow.retain_panel());
    assert!(workflow.mouse_open());
    assert!(!workflow.mouse.dragging);
    assert_eq!(workflow.take_selection(), None);
    workflow.open_point();
    assert!(!workflow.retain_panel());
    // Showing or hidden, a menu for a chosen point closes.
    for hidden in [false, true] {
        workflow.open(Kind::Actions);
        workflow.selected(Item::Group(Kind::Mouse));
        assert!(workflow.chosen_point().is_some());
        if hidden {
            workflow.handle(Action::HidePanel);
        }
        assert_eq!(workflow.panel_hidden(), hidden);
        assert!(!workflow.retain_panel());
        assert!(!workflow.panel_hidden());
    }
}

#[test]
fn home_lists_the_users_panels_only_once_there_are_some() {
    let mut s = home_session();
    s.action(Action::Select);
    let last = s.technique.menu.frame_labels().pop().unwrap();
    assert_eq!(last, ["Scanning", "Close menu"]);
    s.technique
        .set_panels(vec![crate::custom_panels::sample("greetings", "Greetings")]);
    // The open Home gains the item there and then.
    assert_eq!(
        s.technique.menu.frame_labels().pop().unwrap(),
        ["Scanning", "My panels", "Close menu"]
    );
    s.action(Action::Stop);
    let mut s = next_session(&s);
    s.technique
        .set_panels(vec![crate::custom_panels::sample("greetings", "Greetings")]);
    s.action(Action::Select);
    assert_eq!(
        s.technique.menu.frame_labels().pop().unwrap(),
        ["Scanning", "My panels", "Close menu"]
    );
}

/// A panel with one Left click tile and a Back tile.
fn clicking_panel() -> CustomPanel {
    use crate::custom_panels::Cell;
    let cell = |label: &str, action: PanelAction| Cell {
        label: label.into(),
        action,
        span: 1,
        color: None,
        show_icon: false,
    };
    CustomPanel {
        id: "clicker".into(),
        version: 1,
        name: "Clicker".into(),
        description: String::new(),
        rows: vec![
            vec![cell(
                "Click",
                PanelAction::Click {
                    button: MouseButton::Left,
                    count: 1,
                },
            )],
            vec![cell("Back", PanelAction::Back)],
        ],
    }
}

#[test]
fn the_point_and_mouse_action_pages_reach_the_users_panels() {
    let mut s = board_session(vec![clicking_panel()]);
    s.action(Action::Select);
    assert_eq!(choose_in(&mut s, 0, 0), Some(Request::OpenPoint));
    s.action(Action::Select);
    s.action(Action::Select);
    assert_eq!(s.technique.menu.kind, Kind::Actions);
    assert_eq!(
        s.technique.menu.frame_labels().pop().unwrap(),
        ["New point", "My panels", "Close menu"]
    );
    // My panels lists the panels; a panel's clicks land at the chosen point,
    // as the page's own do, and Back returns to the point's page, not Home.
    assert_eq!(choose_in(&mut s, 3, 1), None);
    assert_eq!(s.technique.menu.kind, Kind::Panels);
    // The list's first row holds the one panel, so the row press opens it.
    assert_eq!(s.action(Action::Select), None);
    assert!(s.technique.menu.custom_id.is_some());
    // Rows of one tile select on the row press.
    let point = s.technique.source;
    assert_eq!(s.action(Action::Select), Some(default_click(point)));
    assert!(s.technique.menu.custom_id.is_some(), "the panel stays open");
    s.action(Action::Next);
    assert_eq!(s.action(Action::Select), None);
    assert_eq!(s.technique.menu.kind, Kind::Panels);
    assert_eq!(choose_in(&mut s, 1, 0), None);
    assert_eq!(s.technique.menu.kind, Kind::Actions);
    assert!(!s.technique.home_open());
}

#[test]
fn close_ends_scanning_on_every_mouse_page_and_releases_a_drag() {
    use crate::scan_mouse::Key;
    let screen = SCREEN;
    let mut workflow = workflow_on(&last_mode(), screen);
    workflow.handle(Action::OpenMouse);
    workflow.set_pointer(Some((321.4, 246.6)));
    // Close menu on More clicks ends scanning, as on every menu.
    assert_eq!(workflow.mouse_key(Key::Page(MousePage::Speed)), None);
    assert_eq!(workflow.mouse_key(Key::MoreClicks), None);
    assert_eq!(workflow.menu.kind, Kind::Mouse);
    assert_eq!(workflow.selected(Item::Cancel), None);
    assert!(workflow.stage == Stage::Idle);
    assert!(!workflow.mouse_open());
    // The panel's own Close ends scanning too, asking for held input to be let go.
    workflow.handle(Action::OpenMouse);
    assert_eq!(workflow.mouse_key(Key::Drag), Some(Request::MouseDrag));
    assert_eq!(workflow.mouse_key(Key::Close), Some(Request::Close));
    assert!(workflow.stage == Stage::Idle);
    assert!(!workflow.mouse.dragging);
    assert_eq!(
        workflow.control_mode(),
        crate::point_scan::ControlMode::Mouse
    );
}

#[test]
fn an_open_panel_follows_its_edit_and_leaves_when_deleted() {
    let mut s = board_session(vec![crate::custom_panels::sample("greetings", "Greetings")]);
    s.action(Action::Select);
    assert_eq!(choose_in(&mut s, 3, 1), None);
    assert_eq!(s.technique.menu.kind, Kind::Panels);
    assert_eq!(s.action(Action::Select), None);
    assert_eq!(s.technique.menu.custom_id.as_deref(), Some("greetings"));
    // The edit shows at once, on the same page, scanning from its top.
    let mut edited = crate::custom_panels::sample("greetings", "Greetings");
    edited.rows[0][0].label = "Duplicate".into();
    s.technique.set_panels(vec![edited.clone()]);
    assert_eq!(s.technique.menu.custom_id.as_deref(), Some("greetings"));
    assert_eq!(s.technique.menu.frame_labels()[0][0], "Duplicate");
    assert!(s.technique.menu_open());
    // Saving something unchanged, or another page's tiles, keeps the
    // scan where it is: the page is not rebuilt.
    s.action(Action::Next);
    let highlighted = s
        .technique
        .frame()
        .tiles
        .iter()
        .position(|tile| tile.selected);
    s.technique.set_panels(vec![edited]);
    s.technique.set_panel_extras(extra_rows(
        ExtraTarget::Keyboard,
        vec![vec![extra("Hi", PanelAction::Back, 1)]],
    ));
    assert_eq!(
        s.technique
            .frame()
            .tiles
            .iter()
            .position(|tile| tile.selected),
        highlighted
    );
    // A page waiting for a switch after a selection keeps waiting.
    s.technique.menu.wait();
    let mut again = crate::custom_panels::sample("greetings", "Greetings");
    again.rows[0][0].label = "Twice".into();
    s.technique.set_panels(vec![again]);
    assert!(s.technique.menu.waiting());
    // Deleting it leaves the page for the list, which no longer lists it.
    s.technique.set_panels(vec![]);
    assert_eq!(s.technique.menu.kind, Kind::Panels);
    assert_eq!(
        s.technique.menu.frame_labels(),
        vec![vec!["Back", "Close menu"]]
    );
    assert!(s.technique.error.is_none());
}

#[test]
fn an_open_menu_and_list_follow_their_edits() {
    let mut s = board_session(vec![crate::custom_panels::sample("greetings", "Greetings")]);
    s.action(Action::Select);
    assert_eq!(s.technique.menu.kind, Kind::Home);
    // Rearranging Home while it is open changes it there and then.
    let mut home = crate::builtin_panels::default_document(Kind::Home);
    home.rows.remove(0);
    s.technique
        .set_menu_overrides(std::collections::BTreeMap::from([(Kind::Home, home)]));
    assert_eq!(s.technique.menu.kind, Kind::Home);
    assert_ne!(s.technique.menu.frame_labels()[0][0], "Point");
    assert!(s.technique.home_open());
    // The list of panels follows a rename.
    s.technique.set_menu_overrides(Default::default());
    assert_eq!(choose_in(&mut s, 3, 1), None);
    assert_eq!(s.technique.menu.kind, Kind::Panels);
    s.technique
        .set_panels(vec![crate::custom_panels::sample("greetings", "Hellos")]);
    assert_eq!(s.technique.menu.kind, Kind::Panels);
    assert_eq!(s.technique.menu.frame_labels()[0], vec!["Hellos"]);
}

#[test]
fn an_open_mouse_panel_follows_its_extra_tiles() {
    let screen = SCREEN;
    let mut workflow = workflow_on(&last_mode(), screen);
    workflow.open_mouse(true);
    assert!(workflow.mouse_open());
    workflow.set_panel_extras(extra_rows(
        ExtraTarget::Mouse,
        vec![vec![extra(
            "Hello",
            PanelAction::Text {
                text: "Hello".into(),
            },
            1,
        )]],
    ));
    assert!(workflow.mouse_open());
    let frame = workflow.frame();
    assert!(tile_rect(&frame, "Hello").y < tile_rect(&frame, "Home").y);
    // Removing the tiles takes them off the open panel too.
    workflow.set_panel_extras(Default::default());
    assert!(!workflow
        .frame()
        .tiles
        .iter()
        .any(|tile| tile.text == "Hello"));
}

#[test]
fn the_action_pages_leave_my_panels_out_until_there_is_a_panel() {
    let mut s = board_session(vec![]);
    s.action(Action::Select);
    assert_eq!(choose_in(&mut s, 0, 0), Some(Request::OpenPoint));
    s.action(Action::Select);
    s.action(Action::Select);
    assert_eq!(s.technique.menu.kind, Kind::Actions);
    assert_eq!(
        s.technique.menu.frame_labels().pop().unwrap(),
        ["New point", "Close menu"]
    );
}

#[test]
fn choosing_a_sequence_submits_one_request_and_keeps_the_panel_open() {
    let mut panel = crate::custom_panels::sample("greetings", "Greetings");
    panel.rows[0][0].action = PanelAction::Sequence {
        steps: vec![
            panel.rows[0][1].action.clone(),
            PanelAction::Key {
                keys: vec!["Enter".into()],
                repeat: false,
                hold: false,
            },
        ],
    };
    let mut s = board_session(vec![panel]);
    s.action(Action::Select);
    choose_in(&mut s, 3, 1);
    s.action(Action::Select);
    assert_eq!(
        choose_in(&mut s, 0, 0),
        Some(Request::Sequence(vec![
            Request::Text("Hello there".into()),
            Request::Press(press(&["Enter"]))
        ]))
    );
    s.technique.execution_succeeded();
    assert_eq!(s.technique.menu.kind, Kind::Custom);
}

#[test]
fn a_users_panel_opens_from_home_runs_its_tiles_and_stays_open() {
    use crate::scan_menu::Command;
    let mut s = board_session(vec![crate::custom_panels::sample("greetings", "Greetings")]);
    s.action(Action::Select);
    // Home, last row: Switchify, My panels, Close menu.
    assert_eq!(choose_in(&mut s, 3, 1), None);
    assert_eq!(s.technique.menu.kind, Kind::Panels);
    assert_eq!(
        s.technique.menu.frame_labels(),
        vec![vec!["Greetings"], vec!["Back", "Close menu"]]
    );
    // A row with one tile is chosen with a single Select.
    assert_eq!(s.action(Action::Select), None);
    assert_eq!(s.technique.menu.kind, Kind::Custom);
    assert_eq!(s.technique.menu.custom_id.as_deref(), Some("greetings"));
    assert!(
        s.technique.home_open(),
        "a panel from Home acts on the window in front"
    );
    assert_eq!(
        s.technique.menu.frame_labels(),
        vec![vec!["Copy", "Hello"], vec!["Back"]]
    );
    // The wide tile is drawn twice as wide as its neighbour.
    let frame = s.technique.frame();
    let tiles: Vec<_> = frame
        .tiles
        .iter()
        .filter(|t| t.text == "Copy" || t.text == "Hello")
        .collect();
    assert!((tiles[1].rect.width - 2.0 * tiles[0].rect.width).abs() < 0.01);

    // A command runs with the panel left open for the next choice.
    assert_eq!(
        choose_in(&mut s, 0, 0),
        Some(Request::Command {
            command: Command::Copy,
            point: (0, 0)
        })
    );
    s.technique.execution_succeeded();
    assert_eq!(s.technique.menu.kind, Kind::Custom);
    assert!(s.active());
    // Text is typed as it was written.
    assert_eq!(
        choose_in(&mut s, 0, 1),
        Some(Request::Text("Hello there".into()))
    );
    s.technique.execution_succeeded();
    assert_eq!(s.technique.menu.kind, Kind::Custom);
    // Back goes to the list, and Back again to Home.
    s.action(Action::Next);
    assert_eq!(s.action(Action::Select), None);
    assert_eq!(s.technique.menu.kind, Kind::Panels);
    assert_eq!(choose_in(&mut s, 1, 0), None);
    assert_eq!(s.technique.menu.kind, Kind::Home);
    assert!(s.technique.home_open());
}

#[test]
fn panel_tiles_press_keys_click_scroll_link_and_close() {
    let mut s = board_session(vec![
        board(
            "first",
            "First",
            vec![
                vec![
                    (
                        "Save",
                        PanelAction::Key {
                            keys: vec!["Ctrl".into(), "S".into()],
                            repeat: false,
                            hold: false,
                        },
                    ),
                    (
                        "Click",
                        PanelAction::Click {
                            button: MouseButton::Left,
                            count: 2,
                        },
                    ),
                    (
                        "Up",
                        PanelAction::Scroll {
                            direction: ScrollDirection::Up,
                        },
                    ),
                ],
                vec![
                    (
                        "Second",
                        PanelAction::OpenCustomPanel {
                            id: "second".into(),
                        },
                    ),
                    (
                        "Gone",
                        PanelAction::OpenCustomPanel {
                            id: "missing".into(),
                        },
                    ),
                    (
                        "Editing",
                        PanelAction::OpenPanel {
                            panel: BuiltInPanel::Menu(Kind::Editing),
                        },
                    ),
                ],
                vec![("Close", PanelAction::Close)],
            ],
        ),
        board("second", "Second", vec![vec![("Back", PanelAction::Back)]]),
    ]);
    s.action(Action::Select);
    assert_eq!(choose_in(&mut s, 3, 1), None);
    assert_eq!(choose_in(&mut s, 0, 0), None);
    assert_eq!(s.technique.menu.custom_id.as_deref(), Some("first"));
    assert_eq!(
        choose_in(&mut s, 0, 0),
        Some(Request::Press(press(&["Ctrl", "S"])))
    );
    s.technique.execution_succeeded();
    // Clicks and scrolls land where the pointer is, since no point was chosen.
    s.technique.set_pointer(Some((-300.0, 200.0)));
    assert_eq!(
        choose_in(&mut s, 0, 1),
        Some(Request::MouseClick {
            right: false,
            count: 2
        })
    );
    s.technique.execution_succeeded();
    assert_eq!(
        choose_in(&mut s, 0, 2),
        Some(Request::Scroll {
            point: (-300, 200),
            dx: 0,
            dy: 3
        })
    );
    s.technique.execution_succeeded();
    // Without a known pointer a scroll tile cannot act, and says so. The
    // highlight stays on the tile; Select clears the message.
    s.technique.set_pointer(None);
    assert_eq!(choose_in(&mut s, 0, 2), None);
    assert!(s.technique.frame().label.is_some());
    s.action(Action::Select);
    assert!(s.technique.frame().label.is_none());
    s.action(Action::Next);
    assert_eq!(s.action(Action::Select), None, "leaves the row");
    s.technique.set_pointer(Some((-300.0, 200.0)));
    // A link opens the other panel, and Back on it returns here.
    assert_eq!(choose_in(&mut s, 1, 0), None);
    assert_eq!(s.technique.menu.custom_id.as_deref(), Some("second"));
    assert_eq!(s.action(Action::Select), None);
    assert_eq!(s.technique.menu.custom_id.as_deref(), Some("first"));
    // A link to a deleted panel says so and leaves this panel open.
    assert_eq!(choose_in(&mut s, 1, 1), None);
    assert_eq!(s.technique.menu.custom_id.as_deref(), Some("first"));
    let label = s.technique.frame().label.map(|label| label.text);
    assert!(
        label
            .as_deref()
            .is_some_and(|text| text.starts_with(PANEL_GONE)),
        "{label:?}"
    );
    // Select clears the message and scanning carries on from the same tile.
    s.action(Action::Select);
    // A built-in menu opens from the next tile, and Back returns to the panel.
    s.action(Action::Next);
    assert_eq!(s.action(Action::Select), None);
    assert_eq!(s.technique.menu.kind, Kind::Editing);
    let back = s.technique.menu.frame_labels().len() - 1;
    assert_eq!(choose_in(&mut s, back, 0), None);
    assert_eq!(s.technique.menu.custom_id.as_deref(), Some("first"));
    // Close ends the scan.
    s.action(Action::Next);
    s.action(Action::Next);
    assert_eq!(s.action(Action::Select), None);
    assert!(!s.active());
}

#[test]
fn the_panel_list_relists_when_a_panel_is_deleted() {
    let mut s = board_session(vec![
        crate::custom_panels::sample("a", "First"),
        crate::custom_panels::sample("b", "Second"),
    ]);
    s.action(Action::Select);
    assert_eq!(choose_in(&mut s, 3, 1), None);
    assert_eq!(s.technique.menu.kind, Kind::Panels);
    // The first panel is deleted while the list is showing: the list
    // drops it at once, and the remaining tile opens its own panel.
    s.technique
        .set_panels(vec![crate::custom_panels::sample("b", "Second")]);
    assert_eq!(s.technique.menu.kind, Kind::Panels);
    assert_eq!(s.technique.menu.frame_labels()[0], vec!["Second"]);
    assert_eq!(s.action(Action::Select), None);
    assert_eq!(s.technique.menu.custom_id.as_deref(), Some("b"));
}

#[test]
fn a_my_panels_tile_on_any_menu_lists_the_panels_once_there_are_some() {
    use crate::builtin_panels::{default_document, key};
    let mut editing = default_document(Kind::Editing);
    editing.rows[0][0] = crate::custom_panels::Cell {
        label: "Mine".into(),
        action: PanelAction::MyPanels,
        span: 1,
        color: None,
        show_icon: false,
    };
    let overrides = crate::builtin_panels::by_kind(&std::collections::BTreeMap::from([(
        key(Kind::Editing),
        editing,
    )]));
    // Without panels the tile is left out of Editing too.
    let mut s = board_session(vec![]);
    s.technique.set_menu_overrides(overrides.clone());
    s.action(Action::Select);
    assert_eq!(choose_in(&mut s, 1, 1), None);
    assert_eq!(s.technique.menu.kind, Kind::Editing);
    assert_eq!(s.technique.menu.frame_labels()[0], ["Cut", "Paste"]);
    // With a panel it lists them, and Back returns to Editing.
    let mut s = board_session(vec![crate::custom_panels::sample("greetings", "Greetings")]);
    s.technique.set_menu_overrides(overrides);
    s.action(Action::Select);
    assert_eq!(choose_in(&mut s, 1, 1), None);
    assert_eq!(s.technique.menu.frame_labels()[0], ["Mine", "Cut", "Paste"]);
    assert_eq!(choose_in(&mut s, 0, 0), None);
    assert_eq!(s.technique.menu.kind, Kind::Panels);
    assert_eq!(choose_in(&mut s, 1, 0), None);
    assert_eq!(s.technique.menu.kind, Kind::Editing);
}

#[test]
fn rearranged_menus_scan_as_rearranged_and_keep_their_behaviour() {
    use crate::builtin_panels::{default_document, key};
    use crate::scan_menu::Command;
    let mut s = board_session(vec![]);
    // Home rearranged: Editing first, and its last row reversed.
    let mut home = default_document(Kind::Home);
    home.rows.swap(0, 1);
    home.rows.last_mut().unwrap().reverse();
    let mut editing = default_document(Kind::Editing);
    editing.rows[0].reverse();
    let overrides = crate::builtin_panels::by_kind(&std::collections::BTreeMap::from([
        (key(Kind::Home), home),
        (key(Kind::Editing), editing),
    ]));
    s.technique.set_menu_overrides(overrides);
    s.action(Action::Select);
    assert!(s.technique.home_open());
    let labels = s.technique.menu.frame_labels();
    assert_eq!(labels[0], ["Apps and windows", "Editing", "Browser"]);
    // Without panels, My panels is left out of the rearranged row too.
    assert_eq!(labels.last().unwrap(), &["Close menu", "Scanning"]);
    // A command from a rearranged menu under Home still returns to Home.
    assert_eq!(choose_in(&mut s, 0, 1), None);
    assert_eq!(s.technique.menu.kind, Kind::Editing);
    assert_eq!(s.technique.menu.frame_labels()[0], ["Paste", "Cut", "Copy"]);
    assert_eq!(
        choose_in(&mut s, 0, 2),
        Some(Request::Command {
            command: Command::Copy,
            point: (0, 0)
        })
    );
    s.technique.execution_succeeded();
    assert_eq!(s.technique.menu.kind, Kind::Home);
    assert!(s.technique.home_open());
    // Close menu, now first in its row, ends the scan as before.
    assert_eq!(choose_in(&mut s, 3, 0), None);
    assert!(!s.active());
}

#[test]
fn with_the_usual_start_the_highlight_stays_on_the_chosen_tile() {
    use crate::scan_menu::Command;
    let mut s = home_session();
    s.technique
        .set_panels(vec![crate::custom_panels::sample("greetings", "Greetings")]);
    s.action(Action::Select);
    assert_eq!(choose_in(&mut s, 3, 1), None);
    assert_eq!(s.action(Action::Select), None);
    let copy = Some(Request::Command {
        command: Command::Copy,
        point: (0, 0),
    });
    assert_eq!(choose_in(&mut s, 0, 0), copy);
    s.technique.execution_succeeded();
    // Select again repeats the tile; Next moves along the row.
    assert_eq!(s.action(Action::Select), copy);
    s.technique.execution_succeeded();
    s.action(Action::Next);
    assert_eq!(
        s.action(Action::Select),
        Some(Request::Text("Hello there".into()))
    );
}

#[test]
fn leaving_home_that_fails_returns_to_home_not_to_an_unchosen_point() {
    for (scanning, request) in [(false, Request::OpenPoint), (true, Request::OpenSwitchify)] {
        let mut s = home_session();
        s.action(Action::Select);
        if scanning {
            assert_eq!(choose_in(&mut s, 3, 0), None);
        }
        assert_eq!(choose_in(&mut s, 0, 0), Some(request.clone()));
        s.execution_failed("Input could not be released.".into());
        assert_eq!(s.technique.menu.kind, Kind::Home, "{request:?}");
        assert!(s.technique.home_open());
        assert!(s.active());
    }
    // Once Point has opened, a failed click offers the action menu at its point as before.
    let mut s = home_session();
    s.action(Action::Select);
    choose_in(&mut s, 0, 0);
    s.technique.execution_succeeded();
    s.action(Action::Select);
    s.action(Action::Select);
    choose_in(&mut s, 0, 0);
    s.execution_failed("Click failed.".into());
    assert_eq!(s.technique.menu.kind, Kind::Actions);
    assert!(!s.technique.home_open());
}

#[test]
fn home_opens_from_the_point_action_menu_and_the_mouse_panel() {
    let mut s = home_session();
    s.action(Action::Select);
    choose_in(&mut s, 0, 0);
    s.action(Action::Select);
    s.action(Action::Select);
    assert_eq!(choose_in(&mut s, 2, 2), None);
    assert!(s.technique.home_open());
    assert_eq!(s.technique.source, (0, 0));
    assert!(s.technique.follows_foreground());

    assert_eq!(choose_in(&mut s, 0, 1), Some(Request::OpenMouse));
    s.technique.set_pointer(Some((100.0, 200.0)));
    s.technique.mouse_key(crate::scan_mouse::Key::Home);
    assert!(s.technique.home_open());
    assert!(!s.technique.mouse_page_open());
    assert_eq!(s.technique.mouse_feedback(), None);
    assert_eq!(
        s.technique.control_mode(),
        crate::point_scan::ControlMode::Mouse
    );
}

#[test]
fn radar_from_pointer_skips_areas_and_returns_directly_to_mouse() {
    let mut workflow = workflow_on(
        &Config {
            radar_start: crate::point_scan::RadarStart::Pointer,
            ..last_mode()
        },
        SCREEN,
    );
    workflow.handle(Action::OpenMouse);
    workflow.set_pointer(Some((183.0, 291.0)));
    workflow.mouse.dragging = true;
    assert_eq!(workflow.mouse_key(crate::scan_mouse::Key::Radar), None);
    assert_eq!(workflow.handle(Action::HidePanel), None);
    assert!(workflow.mouse.frame(SCREEN, 1.0, false).label.is_none());
    assert!(workflow.steps_back(Action::OpenMouse));
    assert_eq!(
        workflow.frame().label.unwrap().text,
        "Radar · Select a direction"
    );
    assert_eq!(workflow.handle(Action::Select), None);
    assert_eq!(
        workflow.handle(Action::Next),
        Some(Request::MouseMoveAbsolute { x: 183, y: 271 })
    );
    assert!(workflow.steps_back(Action::OpenMouse));
    assert_eq!(workflow.handle(Action::OpenMouse), None);
    assert!(workflow.mouse.dragging);
    assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Mouse));
    assert!(workflow.radar.is_none());
}

#[test]
fn radar_moves_at_the_radar_speed_or_else_the_line_speed() {
    use crate::scan_mouse::Key;
    let screen = SCREEN;
    // Very slow is 45 logical pixels a second; very fast is 270.
    for (radar_speed, reach) in [(None, 45), (Some(4), 270), (Some(0), 45)] {
        let config = Config {
            speed: 0,
            radar_speed,
            ..last_mode()
        };
        let mut workflow = workflow_on(&config, screen);
        workflow.handle(Action::OpenMouse);
        workflow.set_pointer(Some((640.0, 360.0)));
        workflow.mouse_key(Key::Radar);
        // The whole display's row, then straight up from its centre.
        for _ in 0..2 {
            workflow.handle(Action::Next);
        }
        workflow.handle(Action::Select);
        workflow.handle(Action::Select);
        workflow.advance(1000);
        assert_eq!(
            workflow.radar.as_ref().unwrap().target(),
            (640, 360 - reach),
            "{radar_speed:?}"
        );
    }
}

#[test]
fn radar_sweeps_from_the_chosen_area_and_returns_to_the_mouse_panel() {
    use crate::scan_mouse::Key;
    let screen = SCREEN;
    let mut workflow = workflow_on(&last_mode(), screen);
    workflow.handle(Action::OpenMouse);
    // Without a pointer the display it is on may not be known.
    assert_eq!(workflow.mouse_key(Key::Radar), None);
    assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Mouse));
    assert_eq!(
        workflow
            .mouse
            .frame(screen, 1.0, false)
            .label
            .map(|label| label.text)
            .as_deref(),
        Some(POINTER_UNAVAILABLE_NOTICE)
    );

    workflow.set_pointer(Some((640.0, 360.0)));
    assert_eq!(workflow.mouse_key(Key::Radar), None);
    assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::MouseRadar));
    assert!(workflow.mouse_open());
    // Drawn in the mouse panel's colour until the cursor colour is known.
    assert_eq!(
        workflow.frame().color,
        workflow.point.config.mouse_scan.color
    );
    workflow.set_cursor_color(crate::scanning::ScannerColor::Yellow);
    let frame = workflow.frame();
    assert_eq!(frame.color, crate::scanning::ScannerColor::Yellow);
    assert!(frame.tiles.is_empty(), "the panel is hidden");
    assert_eq!(frame.label.as_ref().unwrap().text, "Radar · Select an area");
    assert_eq!(
        radar_highlight(&frame),
        Rect {
            height: 360.0,
            ..screen
        },
        "the top row is highlighted first"
    );
    // A pointer moving the panel out of its way does not move the radar.
    workflow.set_pointer(Some((10.0, 10.0)));

    // The bottom row, then its right quarter, around (960, 540).
    assert_eq!(workflow.handle(Action::Next), None);
    assert_eq!(workflow.handle(Action::Select), None);
    assert_eq!(
        radar_highlight(&workflow.frame()),
        Rect {
            x: 0.0,
            y: 360.0,
            width: 640.0,
            height: 360.0,
        },
        "the row's left quarter is highlighted first"
    );
    assert_eq!(workflow.handle(Action::Next), None);
    // The pointer goes to its centre and stays there while the beam turns.
    assert_eq!(
        workflow.handle(Action::Select),
        Some(Request::MouseMoveAbsolute { x: 960, y: 540 })
    );
    assert_eq!(
        workflow.frame().label.unwrap().text,
        "Radar · Select a direction"
    );
    // Straight up, then four manual steps out, each taking the pointer along.
    assert_eq!(workflow.handle(Action::Select), None);
    for y in [520, 500, 480, 460] {
        assert_eq!(
            workflow.handle(Action::Next),
            Some(Request::MouseMoveAbsolute { x: 960, y })
        );
    }
    assert_eq!(
        workflow.handle(Action::Select),
        Some(Request::MouseMoveAbsolute { x: 960, y: 460 })
    );
    assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Mouse));
    assert!(workflow.radar.is_none());

    // A change of display ends the radar without moving the pointer.
    workflow.mouse_key(Key::Radar);
    workflow.set_mouse_area(
        screen,
        Rect {
            x: 1280.0,
            ..screen
        },
        1.0,
        2,
    );
    assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Mouse));
    assert!(workflow.radar.is_none());

    // A held drag keeps its cue. Open Mouse goes back to choosing an area,
    // then to the panel, without moving the pointer.
    // (The runtime rebuilds the engine for Open Mouse, which also releases the drag.)
    workflow.mouse.dragging = true;
    workflow.mouse_key(Key::Radar);
    assert_eq!(
        workflow.mouse_feedback(),
        Some(crate::input::PointerFeedback::Drag)
    );
    assert!(!workflow.steps_back(Action::OpenMouse));
    workflow.handle(Action::Next);
    workflow.handle(Action::Select);
    assert!(
        workflow.steps_back(Action::OpenMouse),
        "inside a row, Open Mouse goes back to the rows"
    );
    workflow.handle(Action::Select);
    workflow.handle(Action::Select);
    assert_eq!(
        workflow.frame().label.unwrap().text,
        "Radar · Select a distance"
    );
    // The runtime keeps this scan for Open Mouse instead of starting afresh.
    assert!(workflow.steps_back(Action::OpenMouse));
    assert!(!workflow.steps_back(Action::OpenKeyboard));
    assert!(!workflow.steps_back(Action::OpenPoint));
    assert_eq!(workflow.handle(Action::OpenMouse), None);
    assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::MouseRadar));
    let frame = workflow.frame();
    assert_eq!(frame.label.as_ref().unwrap().text, "Radar · Select an area");
    // On the display the pointer moved to, from the top row again.
    assert_eq!(
        {
            let highlight = radar_highlight(&frame);
            (highlight.x, highlight.width, highlight.height)
        },
        (1280.0, 1280.0, 360.0),
        "areas are highlighted from the start"
    );
    assert_eq!(workflow.handle(Action::OpenMouse), None);
    assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Mouse));
    assert!(workflow.radar.is_none());
}

#[test]
fn radar_divides_a_scaled_display_left_of_the_main_one() {
    use crate::scan_mouse::Key;
    let main = SCREEN;
    let left = Rect {
        x: -2561.0,
        y: -301.0,
        width: 2561.0,
        height: 1441.0,
    };
    let mut workflow = workflow_on(&last_mode(), main);
    workflow.handle(Action::OpenMouse);
    workflow.set_mouse_area(left, left, 1.5, 2);
    workflow.set_pointer(Some((-100.0, 1000.0)));
    workflow.mouse_key(Key::Radar);
    let frame = workflow.frame();
    assert_eq!(
        radar_highlight(&frame),
        Rect {
            height: 720.0,
            ..left
        },
        "the top row"
    );
    let cells = frame.sketch.as_ref().unwrap().cells();
    assert!(!cells.is_empty());
    assert!(cells
        .iter()
        .all(|rect| rect.x >= left.x && rect.x + rect.width <= left.x + left.width));

    // The bottom left quarter is -2561..-1282 by 419..1139, around (-1921, 779.5).
    workflow.handle(Action::Next);
    workflow.handle(Action::Select);
    workflow.handle(Action::Select);
    // Due left, in steps of 20 logical pixels (30 units). The quarter's
    // edge is 640 units away, so the 22nd step stops there.
    for _ in 0..18 {
        workflow.handle(Action::Back);
    }
    workflow.handle(Action::Select);
    for _ in 0..30 {
        workflow.handle(Action::Next);
    }
    let Some(Request::MouseMoveAbsolute { x, y }) = workflow.handle(Action::Select) else {
        panic!("the radar chooses a point");
    };
    assert_eq!(x, -2561, "the left edge of the display");
    assert!((419..=1139).contains(&y));
}

#[test]
fn stepping_back_from_a_paused_direction_resumes_picking_an_area() {
    let mut s = radar_session(&last_mode());
    // The top row, then its left quarter.
    s.action(Action::Select);
    s.action(Action::Select);
    s.action(Action::Pause);
    assert!(s.paused());
    assert_eq!(s.action(Action::OpenMouse), None);
    assert!(!s.paused());
    assert!(s.active());
    let first = radar_highlight(&s.frame());
    assert_eq!(
        (first.y, first.width),
        (0.0, 1280.0),
        "the top row is highlighted"
    );
    for _ in 0..10 {
        s.tick(100, false);
    }
    let next = radar_highlight(&s.frame());
    assert_eq!(
        (next.y, next.width),
        (360.0, 1280.0),
        "the highlight moves on to the bottom row"
    );
}

#[test]
fn radar_returns_to_the_panel_after_unattended_passes() {
    let mut s = radar_session(&last_mode());
    // The top row, then its left quarter.
    s.action(Action::Select);
    s.action(Action::Select);
    // An unattended direction goes back to choosing an area, and that back to the panel.
    let mut phases = vec![];
    for _ in 0..100_000 {
        let Some(radar) = s.technique.radar.as_ref() else {
            break;
        };
        if phases.last() != Some(&radar.phase) {
            phases.push(radar.phase);
        }
        s.tick(100, false);
        assert_eq!(s.take_selection(), None);
    }
    use crate::scan_radar::Phase::{Angle, Area};
    assert_eq!(phases, [Angle, Area]);
    assert_eq!(s.technique.phase(), Phase::Workflow(WorkflowPhase::Mouse));
    assert!(s.active());
}

#[test]
fn radar_takes_the_pointer_to_the_edge_once_and_waits_there() {
    use crate::point_scan::RadarStart;
    for (radar_start, selects, edge) in [
        // Straight up from the pointer, 360 pixels to the top edge.
        (RadarStart::Pointer, 1, (640, 0)),
        // The top row, its left quarter, then straight up from (320, 180).
        (RadarStart::Area, 3, (320, 0)),
    ] {
        let mut s = radar_session(&Config {
            radar_start,
            ..last_mode()
        });
        for _ in 0..selects {
            s.action(Action::Select);
        }
        let travelling = |s: &Session<Workflow>| {
            let radar = s.technique.radar.as_ref();
            radar.is_some_and(|radar| radar.phase == crate::scan_radar::Phase::Distance)
        };
        assert!(travelling(&s), "{radar_start:?}");
        let mut moves = vec![];
        let mut waited = 0;
        while travelling(&s) {
            // 360 pixels at no less than 45 a second, then the wait.
            assert!(moves.len() < 100 && waited < 100_000, "the wait ends");
            s.tick(100, false);
            match s.take_selection() {
                Some(Request::MouseMoveAbsolute { x, y }) => moves.push((x, y)),
                None if moves.last() == Some(&edge) => waited += 100,
                other => panic!("the pointer moves each tick until the edge: {other:?}"),
            }
        }
        assert!(
            moves.is_sorted_by(|from, to| from.0 == edge.0 && to.0 == edge.0 && from.1 > to.1),
            "the pointer only travels outwards: {moves:?}"
        );
        assert_eq!(moves.last(), Some(&edge), "as far as the top edge");
        let interval = s.technique.point.config.mouse_scan.interval_ms;
        assert_eq!(waited, 3 * interval, "{radar_start:?}");

        // Then back a step: to the areas, or straight to the panel. Left
        // alone from there, the pointer is never sent anywhere else.
        assert_eq!(s.technique.radar.is_some(), radar_start == RadarStart::Area);
        let mut ticks = 0;
        while s.technique.radar.is_some() {
            assert!(ticks < 100_000, "the radar ends");
            s.tick(100, false);
            assert_eq!(s.take_selection(), None);
            ticks += 1;
        }
        assert_eq!(s.technique.phase(), Phase::Workflow(WorkflowPhase::Mouse));
        assert!(s.active());
    }
}

#[test]
fn radar_left_alone_inside_a_row_returns_straight_to_the_panel() {
    let mut s = radar_session(&last_mode());
    // Into the top row, then left alone.
    s.action(Action::Select);
    let mut ticks = 0;
    while let Some(radar) = s.technique.radar.as_ref() {
        assert!(radar.can_go_back(), "never back out to the rows");
        assert!(ticks < 100_000, "the radar ends");
        s.tick(100, false);
        assert_eq!(s.take_selection(), None);
        ticks += 1;
    }
    // Three passes over two quarters and the slot leaving the row.
    let interval = s.technique.point.config.mouse_scan.interval_ms;
    assert_eq!(ticks as u64 * 100, 9 * interval);
    assert_eq!(s.technique.phase(), Phase::Workflow(WorkflowPhase::Mouse));
    assert!(s.active());
}

#[test]
fn navigation_presses_its_keys_and_stays_open_for_the_next_one() {
    use crate::scan_menu::Command;
    let mut s = home_session();
    s.action(Action::Select);
    assert_eq!(choose_in(&mut s, 0, 3), None);
    assert_eq!(s.technique.menu.kind, Kind::Navigation);
    let down = Some(Request::Press(press(&["ArrowDown"])));
    assert_eq!(choose_in(&mut s, 2, 1), down);
    // The highlight stays on Down, so each Select moves down once more.
    for _ in 0..3 {
        assert_eq!(s.action(Action::Select), down);
        assert_eq!(s.technique.menu.kind, Kind::Navigation);
        assert!(s.active());
    }
    // Start runs as a command and leaves the menu open too.
    s.action(Action::Next);
    assert_eq!(
        s.action(Action::Select),
        Some(Request::Command {
            command: Command::Start,
            point: (0, 0),
        })
    );
    assert_eq!(s.technique.menu.kind, Kind::Navigation);
    assert!(s.active());
}

/// The tiles drawn as repeating.
fn repeating_tiles(s: &Session<Workflow>) -> Vec<String> {
    s.frame()
        .tiles
        .into_iter()
        .filter(|tile| tile.text.ends_with("\nRepeating"))
        .map(|tile| tile.text)
        .collect()
}

#[test]
fn navigation_arrows_and_tab_repeat_until_a_switch_stops_them_but_enter_does_not() {
    use crate::point_scan::MouseRepeatStopEdge::{Press, Release};
    for edge in [Press, Release] {
        let mut s = home_session();
        s.technique.point.config.mouse_repeat_stop_edge = edge;
        s.action(Action::Select);
        assert_eq!(choose_in(&mut s, 0, 3), None);
        assert_eq!(s.technique.menu.kind, Kind::Navigation);
        let down = Some(Request::Press(press(&["ArrowDown"])));
        assert_eq!(choose_in(&mut s, 2, 1), down);
        // Nothing repeats until the first press has gone through.
        assert!(!s.technique.mouse_repeating());
        s.technique.execution_succeeded();
        assert!(s.technique.mouse_repeating());
        assert_eq!(s.technique.mouse_repeat_stop_edge(), edge);
        assert_eq!(
            s.technique.phase(),
            Phase::Workflow(WorkflowPhase::KeyboardRepeating)
        );
        assert_eq!(repeating_tiles(&s), ["Down\nRepeating"]);
        assert!(s.frame().tiles.iter().all(|tile| !tile.selected));

        s.tick(250, false);
        s.tick(249, false);
        assert_eq!(s.take_selection(), None);
        s.tick(1, false);
        assert_eq!(s.take_selection(), down);
        s.technique.execution_succeeded();
        s.tick(250, false);
        assert_eq!(s.take_selection(), down);
        s.technique.execution_succeeded();

        assert!(s.technique.stop_mouse_repeat());
        assert!(!s.technique.mouse_repeating());
        assert!(repeating_tiles(&s).is_empty());
        assert_eq!(s.technique.phase(), Phase::Workflow(WorkflowPhase::Menu));
        assert_eq!(s.technique.menu.kind, Kind::Navigation);
        for _ in 0..4 {
            s.tick(250, false);
            assert_eq!(s.take_selection(), None);
        }
    }
    // Enter presses once.
    let mut s = home_session();
    s.action(Action::Select);
    assert_eq!(choose_in(&mut s, 0, 3), None);
    assert_eq!(
        choose_in(&mut s, 1, 1),
        Some(Request::Press(press(&["Enter"])))
    );
    s.technique.execution_succeeded();
    assert!(!s.technique.mouse_repeating());
}

#[test]
fn a_repeat_or_hold_ends_when_its_page_is_changed_or_deleted() {
    let panels = |hold: bool| {
        vec![
            board(
                "keys",
                "Keys",
                vec![
                    vec![
                        (
                            "Next",
                            PanelAction::Key {
                                keys: vec!["Tab".into()],
                                repeat: !hold,
                                hold,
                            },
                        ),
                        ("End", PanelAction::Back),
                        ("Close", PanelAction::Close),
                    ],
                    vec![("Back", PanelAction::Back)],
                ],
            ),
            board("other", "Other", vec![vec![("Back", PanelAction::Back)]]),
        ]
    };
    for (hold, request) in [
        (true, Request::Hold(crate::key_press::Key::Named("Tab"))),
        (false, Request::Press(press(&["Tab"]))),
    ] {
        let tab = Some(request);
        for deleted in [false, true] {
            let mut s = board_session(panels(hold));
            s.action(Action::Select);
            assert_eq!(choose_in(&mut s, 3, 1), None);
            assert_eq!(choose_in(&mut s, 0, 0), None);
            assert_eq!(choose_in(&mut s, 0, 0), tab);
            s.technique.execution_succeeded();
            assert!(s.technique.mouse_repeating());
            assert_eq!(s.technique.holding_key(), hold);
            // The panel saved with its tiles moved, or deleted.
            let mut saved = panels(hold);
            if deleted {
                saved.remove(0);
            } else {
                saved[0].rows[0].swap(0, 1);
            }
            s.technique.set_panels(saved);
            assert!(!s.technique.mouse_repeating(), "deleted: {deleted}");
            assert!(repeating_tiles(&s).is_empty(), "deleted: {deleted}");
            for _ in 0..4 {
                s.tick(250, false);
                assert_ne!(s.take_selection(), tab, "deleted: {deleted}");
            }
        }
    }
}

#[test]
fn volume_up_and_down_keep_stepping_until_a_switch_stops_them_but_mute_does_not() {
    use crate::scan_menu::Command;
    let up = Some(Request::Command {
        command: Command::VolumeUp,
        point: (0, 0),
    });
    let mut s = home_session();
    s.action(Action::Select);
    assert_eq!(choose_in(&mut s, 2, 0), None);
    assert_eq!(s.technique.menu.kind, Kind::Media);
    assert_eq!(choose_in(&mut s, 1, 0), up);
    assert!(!s.technique.mouse_repeating());
    s.technique.execution_succeeded();
    assert!(s.technique.mouse_repeating());
    assert_eq!(
        s.technique.phase(),
        Phase::Workflow(WorkflowPhase::KeyboardRepeating)
    );
    assert_eq!(repeating_tiles(&s), ["Volume up\nRepeating"]);
    s.tick(250, false);
    s.tick(250, false);
    assert_eq!(s.take_selection(), up);
    s.technique.execution_succeeded();
    s.tick(250, false);
    assert_eq!(s.take_selection(), up);
    s.technique.execution_succeeded();
    assert!(s.technique.stop_mouse_repeat());
    assert!(repeating_tiles(&s).is_empty());
    assert_eq!(s.technique.menu.kind, Kind::Media);
    for _ in 0..4 {
        s.tick(250, false);
        assert_eq!(s.take_selection(), None);
    }
    assert!(Command::VolumeDown.repeats());
    assert!(!Command::Mute.repeats());
    assert!(!Command::PlayPause.repeats());

    // A Volume down tile on a panel repeats too.
    let mut s = board_session(vec![
        board(
            "sound",
            "Sound",
            vec![
                vec![
                    (
                        "Quieter",
                        PanelAction::Command {
                            command: Command::VolumeDown,
                        },
                    ),
                    (
                        "Mute",
                        PanelAction::Command {
                            command: Command::Mute,
                        },
                    ),
                    ("Close", PanelAction::Close),
                ],
                vec![("Back", PanelAction::Back)],
            ],
        ),
        board("other", "Other", vec![vec![("Back", PanelAction::Back)]]),
    ]);
    s.action(Action::Select);
    assert_eq!(choose_in(&mut s, 3, 1), None);
    assert_eq!(choose_in(&mut s, 0, 0), None);
    assert_eq!(s.technique.menu.custom_id.as_deref(), Some("sound"));
    let down = Some(Request::Command {
        command: Command::VolumeDown,
        point: (0, 0),
    });
    assert_eq!(choose_in(&mut s, 0, 0), down);
    s.technique.execution_succeeded();
    assert!(s.technique.mouse_repeating());
    assert_eq!(repeating_tiles(&s), ["Quieter\nRepeating"]);
    s.tick(250, false);
    s.tick(250, false);
    assert_eq!(s.take_selection(), down);
    s.technique.execution_succeeded();
    assert!(s.technique.stop_mouse_repeat());
    assert!(repeating_tiles(&s).is_empty());
    assert_eq!(s.technique.menu.custom_id.as_deref(), Some("sound"));

    // Mute acts once.
    assert_eq!(
        choose_in(&mut s, 0, 1),
        Some(Request::Command {
            command: Command::Mute,
            point: (0, 0),
        })
    );
    s.technique.execution_succeeded();
    assert!(!s.technique.mouse_repeating());
    for _ in 0..4 {
        s.tick(250, false);
        assert_eq!(s.take_selection(), None);
    }
}

#[test]
fn a_panel_key_tile_repeats_only_when_set_to_and_ends_with_its_page() {
    let tile = |label, keys: &[&str], repeat| {
        (
            label,
            PanelAction::Key {
                keys: keys.iter().map(|key| (*key).into()).collect(),
                repeat,
                hold: false,
            },
        )
    };
    let mut s = board_session(vec![
        board(
            "keys",
            "Keys",
            vec![
                vec![
                    tile("Next", &["Tab"], true),
                    tile("Once", &["Tab"], false),
                    (
                        "Forward",
                        PanelAction::Key {
                            keys: vec!["W".into()],
                            repeat: false,
                            hold: true,
                        },
                    ),
                ],
                vec![
                    tile("Up", &["ArrowUp"], false),
                    tile("Down", &["ArrowDown"], false),
                    tile("Left", &["ArrowLeft"], false),
                ],
                vec![("Close", PanelAction::Close)],
            ],
        ),
        // A second panel, so the list of panels scans by rows as Home does.
        board("other", "Other", vec![vec![("Back", PanelAction::Back)]]),
    ]);
    s.action(Action::Select);
    assert_eq!(choose_in(&mut s, 3, 1), None);
    assert_eq!(choose_in(&mut s, 0, 0), None);
    assert_eq!(s.technique.menu.custom_id.as_deref(), Some("keys"));
    assert_eq!(
        choose_in(&mut s, 0, 2),
        Some(Request::Hold(crate::key_press::Key::Character('W')))
    );
    assert!(!s.technique.holding_key());
    s.technique.execution_succeeded();
    assert!(s.technique.holding_key());
    assert!(s
        .frame()
        .tiles
        .iter()
        .any(|tile| tile.text == "Forward\nHolding"));
    for _ in 0..8 {
        s.tick(250, false);
        assert_eq!(s.take_selection(), None);
    }
    assert!(s.technique.stop_mouse_repeat());
    assert!(!s.technique.holding_key());
    let tab = Some(Request::Press(press(&["Tab"])));
    assert_eq!(choose_in(&mut s, 0, 0), tab);
    s.technique.execution_succeeded();
    assert!(s.technique.mouse_repeating());
    assert_eq!(repeating_tiles(&s), ["Next\nRepeating"]);
    s.tick(250, false);
    s.tick(250, false);
    assert_eq!(s.take_selection(), tab);
    // A failed press ends the repeat.
    s.execution_failed("Input failed.".into());
    assert!(!s.technique.mouse_repeating());
    for _ in 0..4 {
        s.tick(250, false);
        assert_ne!(s.take_selection(), tab);
    }

    let mut s = board_session(vec![
        board(
            "keys",
            "Keys",
            vec![
                vec![
                    tile("Once", &["Tab"], false),
                    tile("Next", &["Tab"], true),
                    tile("End", &["End"], false),
                ],
                vec![
                    tile("Up", &["ArrowUp"], false),
                    tile("Down", &["ArrowDown"], false),
                    tile("Left", &["ArrowLeft"], false),
                ],
                vec![("Close", PanelAction::Close)],
            ],
        ),
        // A second panel, so the list of panels scans by rows as Home does.
        board("other", "Other", vec![vec![("Back", PanelAction::Back)]]),
    ]);
    s.action(Action::Select);
    assert_eq!(choose_in(&mut s, 3, 1), None);
    assert_eq!(choose_in(&mut s, 0, 0), None);
    assert_eq!(choose_in(&mut s, 0, 0), tab);
    s.technique.execution_succeeded();
    assert!(!s.technique.mouse_repeating());
}

#[test]
fn a_window_that_cannot_move_keeps_move_window_open_to_try_again() {
    use crate::scan_menu::Command;
    let mut s = home_session();
    s.action(Action::Select);
    assert_eq!(choose_in(&mut s, 1, 0), None);
    assert_eq!(s.technique.menu.kind, Kind::Windows);
    assert_eq!(choose_in(&mut s, 2, 0), None);
    assert_eq!(s.technique.menu.kind, Kind::MoveWindow);
    assert_eq!(
        choose_in(&mut s, 0, 0),
        Some(Request::Command {
            command: Command::SnapTopLeft,
            point: (0, 0),
        })
    );
    assert_eq!(s.technique.menu.kind, Kind::MoveWindow);
    s.technique
        .execution_failed("There is only one display.".into());
    assert_eq!(s.technique.menu.kind, Kind::MoveWindow);
    let label = s.technique.frame().label.expect("the failure is shown");
    assert!(label.text.starts_with("There is only one display."));
    // Select dismisses the message and the page scans again, with Apps and
    // windows still behind Back.
    assert_eq!(s.action(Action::Select), None);
    assert!(s.technique.frame().label.is_none());
    assert_eq!(s.technique.menu.kind, Kind::MoveWindow);
    assert!(s.active());
    assert!(!s.technique.parent_menu.is_empty());
}
#[test]
fn power_actions_confirm_on_their_own_page_then_return_to_home_or_mouse() {
    use crate::scan_menu::Command;
    // From Home: Apps and windows, then Power, then Shut down opens its
    // page; Back returns to Power.
    let mut s = home_session();
    s.action(Action::Select);
    assert_eq!(choose_in(&mut s, 1, 0), None);
    assert_eq!(s.technique.menu.kind, Kind::Windows);
    assert_eq!(choose_in(&mut s, 2, 2), None);
    assert_eq!(s.technique.menu.kind, Kind::Power);
    assert_eq!(choose_in(&mut s, 0, 0), None);
    assert_eq!(s.technique.menu.kind, Kind::ShutDown);
    assert_eq!(choose_in(&mut s, 0, 0), None);
    assert_eq!(s.technique.menu.kind, Kind::Power);
    // Back scans Power from the top again, like any freshly opened menu.
    assert_eq!(choose_in(&mut s, 0, 1), None);
    assert_eq!(s.technique.menu.kind, Kind::Restart);
    assert_eq!(
        choose_in(&mut s, 0, 1),
        Some(Request::Command {
            command: Command::Restart,
            point: (0, 0),
        })
    );
    assert_eq!(s.technique.menu.kind, Kind::Home);
    assert!(s.technique.parent_menu.is_empty());
    assert!(s.active());
}
#[test]
fn more_clicks_use_the_current_pointer_and_return_to_mouse() {
    use crate::scan_menu::Command;
    let screen = SCREEN;
    let mut workflow = workflow_on(&last_mode(), screen);
    workflow.handle(Action::OpenMouse);
    workflow.set_pointer(Some((321.4, 246.6)));
    open_more_clicks(&mut workflow);
    assert_eq!(workflow.menu.kind, Kind::Mouse);
    assert!(workflow.frame().strips.is_empty());
    assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Menu));
    assert_eq!(
        workflow.mouse_feedback(),
        Some(crate::input::PointerFeedback::Move)
    );
    workflow.set_pointer(Some((400.0, 500.0)));
    assert_eq!(
        workflow.selected(Item::Command(Command::ShiftClick)),
        Some(Request::Command {
            command: Command::ShiftClick,
            point: (400, 500),
        })
    );
    // Back on the Movement page, where the pointer is moved.
    assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Mouse));
    assert_eq!(workflow.mouse.pages.current(), MousePage::Movement);
    assert_eq!(
        workflow.control_mode(),
        crate::point_scan::ControlMode::Mouse
    );
    assert!(workflow.parent_menu.is_empty());
    open_more_clicks(&mut workflow);
    workflow.selected(Item::Back);
    assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Mouse));
}

/// Opens More clicks from the mouse panel's Speed and more page.
fn open_more_clicks(workflow: &mut Workflow) {
    use crate::scan_mouse::Key;
    assert_eq!(workflow.mouse_key(Key::Page(MousePage::Speed)), None);
    assert_eq!(workflow.mouse_key(Key::MoreClicks), None);
}

#[test]
fn more_clicks_block_active_drag_and_return_from_keyboard_or_failure() {
    use crate::scan_mouse::Key;
    let screen = SCREEN;
    let mut workflow = workflow_on(&last_mode(), screen);
    workflow.handle(Action::OpenMouse);
    workflow.set_pointer(Some((100.0, 200.0)));
    assert_eq!(workflow.mouse_key(Key::Drag), Some(Request::MouseDrag));
    assert_eq!(workflow.mouse_key(Key::Page(MousePage::Speed)), None);
    assert_eq!(workflow.mouse_key(Key::MoreClicks), None);
    assert!(workflow.mouse.dragging);
    assert!(!workflow.mouse_page_open());
    assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Mouse));
    assert_eq!(workflow.mouse_key(Key::Drag), Some(Request::MouseDrag));
    open_more_clicks(&mut workflow);
    assert_eq!(
        workflow.selected(Item::Keyboard),
        Some(Request::OpenKeyboard)
    );
    workflow.execution_succeeded();
    workflow.keyboard_closed();
    assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Mouse));
    assert_eq!(
        workflow.mouse_feedback(),
        Some(crate::input::PointerFeedback::Move)
    );
    open_more_clicks(&mut workflow);
    workflow.execution_failed("failed".into());
    assert_eq!(
        workflow.phase(),
        Phase::Workflow(WorkflowPhase::MouseSuspended)
    );
    // The panel comes back on its Movement page, not on Speed and more.
    assert_eq!(workflow.mouse.pages.current(), MousePage::Movement);
    // A failure on Speed and more itself, such as no display to the left,
    // keeps that page.
    workflow.handle(Action::OpenMouse);
    assert_eq!(workflow.mouse_key(Key::Page(MousePage::Speed)), None);
    assert_eq!(
        workflow.mouse_key(Key::Monitor(-1, 0)),
        Some(Request::MouseMonitor(-1, 0))
    );
    workflow.execution_failed("No display there.".into());
    assert_eq!(workflow.mouse.pages.current(), MousePage::Speed);
    assert!(!workflow.mouse_page_open());
    assert_eq!(workflow.mouse_feedback(), None);
}

/// Every command that acts at a point: the clicks on More clicks.
fn modifier_clicks() -> Vec<crate::scan_menu::Command> {
    let clicks: Vec<_> = crate::scan_menu::all_commands()
        .filter(|command| command.at_point())
        .collect();
    assert!(!clicks.is_empty());
    clicks
}

/// One of the user's panels whose first tile opens More clicks.
fn more_clicks_panel() -> CustomPanel {
    let mut panel = crate::custom_panels::sample("clicks", "Clicks");
    panel.rows[0][0].action = PanelAction::OpenPanel {
        panel: BuiltInPanel::Menu(Kind::Mouse),
    };
    assert_eq!(panel.validate(), Ok(()));
    panel
}

#[test]
fn more_clicks_opened_from_a_custom_panel_click_at_the_pointer() {
    use crate::scan_menu::Command;
    let mut session = Session::new(workflow_on(&last_mode(), SCREEN), true);
    session.technique.set_panels(vec![more_clicks_panel()]);
    // Opened by a switch, and from Home, then My panels, as in #1712.
    fn by_switch(s: &mut Session<Workflow>) {
        s.action(Action::OpenCustomPanel("clicks".into()));
        s.technique.selected(Item::Custom(0));
    }
    fn from_home(s: &mut Session<Workflow>) {
        s.technique.selected(Item::Home);
        s.technique.selected(Item::Panels);
        s.technique.selected(Item::OpenCustom(0));
        s.technique.selected(Item::Custom(0));
    }
    type Open = fn(&mut Session<Workflow>);
    let opens: [Open; 2] = [by_switch, from_home];
    session.technique.set_pointer(Some((321.4, 246.6)));
    for open in opens {
        for command in modifier_clicks() {
            open(&mut session);
            assert_eq!(session.technique.menu.kind, Kind::Mouse);
            // The runtime keeps the pointer current on this page.
            assert!(session.technique.wants_pointer());
            assert_eq!(
                session.technique.selected(Item::Command(command)),
                Some(Request::Command {
                    command,
                    point: (321, 247),
                }),
                "{command:?}"
            );
        }
    }
    // With no pointer it says so and clicks nowhere, never at the corner.
    by_switch(&mut session);
    session.technique.set_pointer(None);
    assert_eq!(
        session
            .technique
            .selected(Item::Command(Command::TripleClick)),
        None
    );
    assert_eq!(session.technique.menu.kind, Kind::Mouse);
    // The page says so and waits for Select, and is still there after it.
    assert_menu_waits_with(&mut session, POINTER_UNAVAILABLE);
    assert_eq!(session.technique.menu.kind, Kind::Mouse);
}

#[test]
fn more_clicks_after_a_point_click_at_that_point_not_the_pointer() {
    let pointers = [None, Some((-900.0, 900.0))];
    for (command, pointer) in modifier_clicks()
        .into_iter()
        .flat_map(|command| pointers.map(|pointer| (command, pointer)))
    {
        let mut s = board_session(vec![]);
        s.action(Action::Select);
        assert_eq!(choose_in(&mut s, 0, 0), Some(Request::OpenPoint));
        s.action(Action::Select);
        s.action(Action::Select);
        assert_eq!(s.technique.menu.kind, Kind::Actions);
        let chosen = s.technique.source;
        assert_ne!(chosen, (0, 0));
        s.technique.selected(Item::Group(Kind::Mouse));
        assert_eq!(s.technique.menu.kind, Kind::Mouse);
        assert!(!s.technique.frame().strips.is_empty());
        // Neither a missing pointer nor one elsewhere moves the click.
        s.technique.set_pointer(pointer);
        assert_eq!(
            s.technique.selected(Item::Command(command)),
            Some(Request::Command {
                command,
                point: chosen,
            }),
            "{command:?} with pointer {pointer:?}"
        );
        assert_eq!(s.technique.error, None);
    }
}

#[test]
fn more_clicks_stop_and_unavailable_pointer_never_reuse_an_old_target() {
    use crate::scan_menu::Command;
    let screen = SCREEN;
    let mut session = Session::new(workflow_on(&last_mode(), screen), true);
    session.action(Action::OpenMouse);
    session.technique.set_pointer(Some((40.0, 50.0)));
    open_more_clicks(&mut session.technique);
    session.technique.set_pointer(None);
    assert_eq!(
        session
            .technique
            .selected(Item::Command(Command::MiddleClick)),
        None
    );
    // The page stays, waiting for Select with the reason.
    assert_eq!(session.technique.menu.kind, Kind::Mouse);
    assert_eq!(
        session.technique.phase(),
        Phase::Workflow(WorkflowPhase::MenuSuspended)
    );
    session.action(Action::Stop);
    assert!(!session.active());
    assert_eq!(session.technique.mouse_feedback(), None);
    assert!(!session.technique.mouse_page_open());
    assert_eq!(
        session.technique.control_mode(),
        crate::point_scan::ControlMode::Mouse
    );
}

#[test]
fn select_resumes_saved_mode_and_switching_updates_it() {
    let screen = SCREEN;
    let config = Config {
        control_mode: crate::point_scan::ControlMode::Mouse,
        ..last_mode()
    };
    let mut session = Session::new(workflow_on(&config, screen), true);
    assert_eq!(session.action(Action::Select), None);
    assert_eq!(
        session.technique.phase(),
        Phase::Workflow(WorkflowPhase::Mouse)
    );
    assert_eq!(
        session.technique.control_mode(),
        crate::point_scan::ControlMode::Mouse
    );
    assert_eq!(session.action(Action::OpenPoint), Some(Request::OpenPoint));
    assert_eq!(
        session.technique.control_mode(),
        crate::point_scan::ControlMode::Point
    );
    assert!(matches!(session.technique.phase(), Phase::Point(_)));
    assert_eq!(session.action(Action::OpenMouse), Some(Request::OpenMouse));
    // Close ends scanning and keeps the mode, so Select brings Mouse back.
    assert_eq!(
        session.technique.mouse_key(crate::scan_mouse::Key::Close),
        Some(Request::Close)
    );
    assert_eq!(session.technique.phase(), Phase::default());
    assert_eq!(
        session.technique.control_mode(),
        crate::point_scan::ControlMode::Mouse
    );
    assert_eq!(session.action(Action::Stop), None);
    assert_eq!(session.action(Action::Select), None);
    assert_eq!(
        session.technique.phase(),
        Phase::Workflow(WorkflowPhase::Mouse)
    );
}

#[test]
fn stopped_mouse_motion_waits_at_the_arrow_where_the_user_chose_to() {
    use crate::scan_preferences::{NextScan, StartFrom};
    let mut config = last_mode();
    config.scan_preferences.mouse.next_scan = Some(NextScan::Wait);
    config.scan_preferences.mouse.start_from = Some(StartFrom::Selection);
    let screen = SCREEN;
    let mut session = Session::new(workflow_on(&config, screen), true);
    // The message beside the panel: only a failure, never a wait.
    let message =
        |session: &Session<Workflow>| session.technique.frame().label.map(|label| label.text);
    session.action(Action::OpenMouse);
    assert_eq!(message(&session), None);
    assert!(session.technique.mouse.suspended());
    for action in [
        Action::Select,
        Action::Next,
        Action::Next,
        Action::Select,
        Action::Next,
        Action::Next,
    ] {
        assert_eq!(session.action(action), None);
    }
    assert!(matches!(
        session.action(Action::Select),
        Some(Request::MouseMove { dy: 0, .. })
    ));
    assert!(session.technique.stop_mouse_repeat());
    // The wait is not written out.
    assert_eq!(message(&session), None);
    assert!(session.technique.mouse.suspended());
    session.tick(5000, false);
    assert_eq!(session.action(Action::Select), None);
    assert_eq!(message(&session), None);
    // Scanning resumed at the arrow the user chose.
    let selected: Vec<_> = session
        .technique
        .frame()
        .tiles
        .into_iter()
        .filter(|tile| tile.selected)
        .map(|tile| tile.text)
        .collect();
    assert_eq!(selected, ["→"]);
    // A move that fails starts again from the top.
    assert!(session.action(Action::Select).is_some());
    session.technique.stop_mouse_repeat();
    session.action(Action::Select);
    session.technique.mouse_repeat_enabled = false;
    assert!(session.action(Action::Select).is_some());
    session.technique.execution_failed(String::new());
    assert_eq!(
        message(&session).as_deref(),
        Some("Mouse action failed · Select to resume")
    );
    session.action(Action::Select);
    assert_eq!(message(&session), None);
    // Back to scanning rows from the top.
    let frame = session.technique.frame();
    let selected: Vec<_> = frame.tiles.iter().filter(|tile| tile.selected).collect();
    assert!(selected.len() > 1);
    assert!(selected
        .iter()
        .all(|tile| tile.style.unwrap().row_scan.is_some()));
}
#[test]
fn panels_wait_on_opening_where_the_user_chose_to() {
    use crate::scan_preferences::NextScan;
    let screen = SCREEN;
    for next_scan in [NextScan::Standard, NextScan::Automatic, NextScan::Wait] {
        for automatic in [false, true] {
            let waits = automatic && next_scan == NextScan::Wait;
            let mut config = Config {
                automatic,
                control_mode: crate::point_scan::ControlMode::Mouse,
                ..last_mode()
            };
            config.scan_preferences.mouse.next_scan = Some(next_scan);
            config.scan_preferences.keyboard.next_scan = Some(next_scan);
            let mut s = Session::new(workflow_on(&config, screen), true);
            // The Select that starts scanning is not waited after.
            s.action(Action::Select);
            assert_eq!(s.technique.phase(), Phase::Workflow(WorkflowPhase::Mouse));
            let mouse = Phase::Workflow(if waits {
                WorkflowPhase::MouseSuspended
            } else {
                WorkflowPhase::Mouse
            });
            let keyboard = Phase::Workflow(if waits {
                WorkflowPhase::KeyboardSuspended
            } else {
                WorkflowPhase::Keyboard
            });
            assert_eq!(
                s.technique
                    .choose_mouse_key(crate::scan_mouse::Key::Keyboard),
                Some(Request::OpenKeyboard)
            );
            s.technique.execution_succeeded();
            assert_eq!(s.technique.phase(), keyboard, "{next_scan:?} {automatic}");
            // Suggestions turning on, then failing, do not end the wait.
            let prediction = s.technique.prediction_keyboard().unwrap();
            prediction.predictions(None, true);
            // Nor does a layout changed elsewhere.
            s.technique
                .keyboard
                .set_layout(crate::point_scan::KeyboardLayout::SimpleQwerty);
            s.tick(5000, false);
            assert_eq!(s.technique.phase(), keyboard);
            if waits {
                let frame = s.technique.frame();
                assert!(frame.label.is_none(), "the wait is not written out");
                assert!(frame.tiles.iter().all(|tile| !tile.selected));
                // Select starts the scan without typing.
                assert_eq!(s.action(Action::Select), None);
                assert_eq!(
                    s.technique.phase(),
                    Phase::Workflow(WorkflowPhase::Keyboard)
                );
            }
            // Closing the keyboard returns to the mouse panel.
            assert_eq!(
                s.technique.choose_key(crate::scan_keyboard::Key::Close),
                None
            );
            assert_eq!(s.technique.phase(), mouse);
            if waits {
                assert_eq!(s.action(Action::Next), None);
                assert_eq!(s.technique.phase(), mouse);
                assert_eq!(s.action(Action::Select), None);
                assert_eq!(s.technique.phase(), Phase::Workflow(WorkflowPhase::Mouse));
            }
            // So does leaving More clicks.
            s.technique.pointer = Some((10.0, 10.0));
            s.technique
                .choose_mouse_key(crate::scan_mouse::Key::Page(MousePage::Speed));
            assert_eq!(
                s.technique
                    .choose_mouse_key(crate::scan_mouse::Key::MoreClicks),
                None
            );
            s.technique.selected(Item::Back);
            assert_eq!(s.technique.phase(), mouse);
            // And leaving the radar without choosing a target.
            s.technique.mouse.opened();
            s.technique.choose_mouse_key(crate::scan_mouse::Key::Radar);
            assert_eq!(
                s.technique.phase(),
                Phase::Workflow(WorkflowPhase::MouseRadar)
            );
            s.action(Action::OpenMouse);
            assert_eq!(s.technique.phase(), mouse);
            // Or when the screen changes under the radar.
            s.technique.mouse.opened();
            s.technique.choose_mouse_key(crate::scan_mouse::Key::Radar);
            let left = Rect {
                x: -1280.0,
                ..screen
            };
            s.technique.set_mouse_area(left, left, 1.0, 2);
            assert_eq!(s.technique.phase(), mouse);
            // And a switch that opens the mouse panel from point scanning.
            s.action(Action::OpenPoint);
            s.action(Action::OpenMouse);
            assert_eq!(s.technique.phase(), mouse);
        }
    }
}
#[test]
fn a_refused_switch_click_shows_on_the_mouse_panel_and_keeps_the_drag_and_its_cue() {
    let screen = Rect {
        x: 0.0,
        y: 0.0,
        width: 1000.0,
        height: 800.0,
    };
    let mut workflow = workflow_on(&last_mode(), screen);
    workflow.handle(Action::OpenMouse);
    workflow.mouse.dragging = true;
    workflow.switch_click_refused();
    assert!(workflow.mouse.error);
    assert!(workflow.mouse.dragging);
    assert_eq!(
        workflow.mouse_feedback(),
        Some(crate::input::PointerFeedback::Drag)
    );
    assert!(workflow.mouse_open());
}
#[test]
fn turning_auto_select_off_mid_countdown_opens_the_action_menu() {
    let config = Config {
        auto_select_enabled: true,
        auto_select_delay_ms: 500,
        ..last_mode()
    };
    let screen = Rect {
        x: 0.0,
        y: 0.0,
        width: 1000.0,
        height: 800.0,
    };
    let mut s = Session::new(workflow_on(&config, screen), true);
    for _ in 0..3 {
        s.action(Action::Select);
    }
    assert_eq!(
        s.technique.phase(),
        Phase::Workflow(WorkflowPhase::AutoSelecting)
    );
    s.technique.set_auto_select(false);
    assert_eq!(s.technique.phase(), Phase::Workflow(WorkflowPhase::Menu));
    // No click follows once the countdown would have ended.
    for _ in 0..30 {
        s.tick(33, false);
        assert!(!matches!(s.take_selection(), Some(Request::Click { .. })));
    }
    // Turned back on, the next chosen point counts down again.
    s.technique.set_auto_select(true);
    s.action(Action::Cancel);
    for _ in 0..3 {
        s.action(Action::Select);
    }
    assert_eq!(
        s.technique.phase(),
        Phase::Workflow(WorkflowPhase::AutoSelecting)
    );
}
#[test]
fn the_next_point_scan_starts_by_itself_where_the_user_chose_to() {
    use crate::scan_preferences::NextScan;
    for next_scan in [NextScan::Standard, NextScan::Wait, NextScan::Automatic] {
        for auto_select in [false, true] {
            let mut config = Config {
                block_interval_ms: 250,
                auto_select_enabled: auto_select,
                auto_select_delay_ms: 500,
                ..last_mode()
            };
            config.scan_preferences.point.next_scan = Some(next_scan);
            // The menu's own choice does not decide this.
            config.scan_preferences.menu.next_scan = Some(NextScan::Automatic);
            let screen = LEFT_SCREEN;
            let mut s = Session::new(workflow_on(&config, screen), true);
            for _ in 0..3 {
                assert_eq!(s.action(Action::Select), None);
            }
            let click = if auto_select {
                (0..50).find_map(|_| {
                    s.tick(33, false);
                    s.take_selection()
                })
            } else {
                choose(&mut s, 0, 0)
            };
            assert!(
                matches!(click, Some(Request::Click { .. })),
                "{next_scan:?} {click:?}"
            );
            let again = next_scan == NextScan::Automatic;
            assert_eq!(s.active(), again, "{next_scan:?}");
            assert_eq!(s.frame() != Frame::default(), again, "{next_scan:?}");
            assert_eq!(s.technique.follows_foreground(), again);
            if again {
                // Once something is chosen, the window is held to.
                s.tick(33, false);
                assert!(s.technique.follows_foreground());
                s.action(Action::Select);
                assert!(!s.technique.follows_foreground());
                s.action(Action::Cancel);
                // A scan begun with Select follows until a switch is used in it.
                s.action(Action::Select);
                assert!(s.technique.follows_foreground());
                s.action(Action::Next);
                assert!(!s.technique.follows_foreground());
                s.action(Action::Cancel);
                s.action(Action::Select);
                assert_eq!(
                    s.technique.phase(),
                    Phase::Point(crate::point_scan::Phase::X)
                );
                // A click that failed is still reported.
                s.technique.execution_failed("failed".into());
                assert_eq!(
                    s.technique.phase(),
                    Phase::Workflow(WorkflowPhase::MenuSuspended)
                );
                s.action(Action::Select);
                s.technique.selected(Item::NewPoint);
                // And the pass limit still stops it.
                for _ in 0..400 {
                    s.tick(250, false);
                }
                assert_eq!(s.frame(), Frame::default());
            }
        }
    }
}
#[test]
fn a_drag_or_a_closing_command_is_followed_by_the_next_point_scan() {
    use crate::scan_preferences::NextScan;
    for next_scan in [NextScan::Standard, NextScan::Automatic] {
        let again = next_scan == NextScan::Automatic;
        let mut config = Config {
            automatic: false,
            block_interval_ms: 250,
            ..last_mode()
        };
        config.scan_preferences.point.next_scan = Some(next_scan);
        let screen = LEFT_SCREEN;
        let new = || Session::new(workflow_on(&config, screen), false);
        let mut s = new();
        open(&mut s);
        choose(&mut s, 1, 1);
        for action in [Action::Next, Action::Select, Action::Next, Action::Select] {
            s.action(action);
        }
        assert!(matches!(choose(&mut s, 0, 0), Some(Request::DragStart(_))));
        s.tick(150, false);
        assert!(matches!(s.take_selection(), Some(Request::DragMove(_))));
        s.tick(150, false);
        assert!(matches!(s.take_selection(), Some(Request::DragEnd(_))));
        assert_eq!(s.active(), again);
        assert_eq!(s.technique.follows_foreground(), again);
        if again {
            assert_eq!(
                s.technique.phase(),
                Phase::Point(crate::point_scan::Phase::X)
            );
            // The menus of the drag are not returned to.
            assert!(s.technique.parent_menu.is_empty());
        }
        let mut s = new();
        open(&mut s);
        let copy = Item::Command(crate::scan_menu::Command::Copy);
        assert!(matches!(
            s.technique.selected(copy),
            Some(Request::Command { .. })
        ));
        s.take_selection();
        assert_eq!(s.active(), again);
        // A command that leaves the menu open starts nothing.
        let mut s = new();
        open(&mut s);
        let mute = Item::Command(crate::scan_menu::Command::Mute);
        let before = s.frame();
        assert!(s.technique.selected(mute).is_some());
        assert_eq!(s.technique.phase(), Phase::Workflow(WorkflowPhase::Menu));
        assert_eq!(s.frame(), before);
    }
}
#[test]
fn scrolling_continues_in_the_menu_as_the_user_chose() {
    use crate::scan_preferences::{NextScan, StartFrom};
    for (next_scan, start_from) in [
        (NextScan::Standard, StartFrom::Standard),
        (NextScan::Wait, StartFrom::Selection),
        (NextScan::Wait, StartFrom::Beginning),
        (NextScan::Automatic, StartFrom::Beginning),
    ] {
        let mut config = Config {
            automatic: true,
            block_interval_ms: 250,
            ..last_mode()
        };
        config.scan_preferences.menu.next_scan = Some(next_scan);
        config.scan_preferences.menu.start_from = Some(start_from);
        let screen = LEFT_SCREEN;
        let mut s = Session::new(workflow_on(&config, screen), true);
        for _ in 0..3 {
            assert_eq!(s.action(Action::Select), None);
        }
        // The menu that opens over the point waits, and so does the next one.
        let resume = |s: &mut Session<Workflow>| {
            assert_eq!(s.technique.menu.suspended(), next_scan == NextScan::Wait);
            if s.technique.menu.suspended() {
                assert_eq!(s.action(Action::Select), None);
            }
        };
        resume(&mut s);
        choose(&mut s, 1, 0);
        resume(&mut s);
        assert!(matches!(choose(&mut s, 0, 1), Some(Request::Scroll { .. })));
        let waits = next_scan == NextScan::Wait;
        assert_eq!(
            s.technique.phase(),
            Phase::Workflow(if waits {
                WorkflowPhase::MenuSuspended
            } else {
                WorkflowPhase::Menu
            })
        );
        if waits {
            s.tick(5000, false);
            assert_eq!(s.action(Action::Select), None);
        }
        assert_eq!(
            matches!(s.action(Action::Select), Some(Request::Scroll { .. })),
            start_from != StartFrom::Beginning,
            "{start_from:?}"
        );
    }
}
#[test]
fn mouse_motion_repeats_while_stop_switch_is_held_and_returns_to_first_row_on_release() {
    let screen = SCREEN;
    let mut session = Session::new(workflow_on(&last_mode(), screen), true);
    assert_eq!(session.action(Action::OpenMouse), Some(Request::OpenMouse));
    assert_eq!(
        session.technique.phase(),
        Phase::Workflow(WorkflowPhase::Mouse)
    );
    assert_eq!(
        session
            .technique
            .mouse_key(crate::scan_mouse::Key::Move(1, 0)),
        Some(Request::MouseMove { dx: 1, dy: 0 })
    );
    let mut moved = false;
    for _ in 0..20 {
        session.tick(33, false);
        if matches!(session.take_selection(), Some(Request::MouseMove { dx, dy: 0 }) if dx > 0) {
            moved = true;
            break;
        }
    }
    assert!(moved);
    let frame = session.technique.frame();
    assert!(frame.tiles.iter().all(|tile| !tile.selected));
    assert!(frame.label.is_none(), "the move is not written out");
    session.tick(1000, true);
    assert!(matches!(session.take_selection(), Some(Request::MouseMove { dx, dy: 0 }) if dx > 0));
    assert!(session.technique.mouse_repeating());
    assert!(session.technique.stop_mouse_repeat());
    assert!(!session.technique.stop_mouse_repeat());
    assert_eq!(
        session.technique.phase(),
        Phase::Workflow(WorkflowPhase::Mouse)
    );
    let selected: Vec<_> = session
        .technique
        .mouse
        .frame(screen, 1.0, false)
        .tiles
        .into_iter()
        .filter(|tile| tile.selected)
        .map(|tile| tile.text)
        .collect();
    assert_eq!(
        selected,
        ["Left click", "Right click", "Double click", "Start drag"]
    );
}

#[test]
fn mouse_without_repeat_moves_once_and_keeps_scanning() {
    let screen = SCREEN;
    let mut workflow = workflow_on(&last_mode(), screen);
    workflow.open_mouse(true);
    workflow.set_mouse_settings(50, 1000, 250, 250, false);
    assert_eq!(
        workflow.mouse_key(crate::scan_mouse::Key::Move(-1, 1)),
        Some(Request::MouseMove { dx: -6, dy: 6 })
    );
    assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Mouse));
    assert_eq!(
        workflow.mouse_feedback(),
        Some(crate::input::PointerFeedback::Move)
    );
    workflow.update(1000, MOVING);
    assert!(workflow.take_selection().is_none());
    assert!(!workflow.stop_mouse_repeat());
}

#[test]
fn blocks_without_repeat_jump_one_block_per_press_at_each_size() {
    use crate::mouse_repeat::{BlockSize, MouseMovement};
    use crate::scan_mouse::Key;
    let screen = SCREEN;
    let mut workflow = workflow_on(&last_mode(), screen);
    workflow.open_mouse(true);
    // Speed has no say in a block.
    workflow.set_mouse_settings(50, 1000, 250, 250, false);
    for (size, block) in [
        (BlockSize::Small, 36),
        (BlockSize::Medium, 72),
        (BlockSize::Large, 144),
    ] {
        workflow.set_mouse_movement(MouseMovement::Blocks, size, 0);
        assert_eq!(
            workflow.mouse_key(Key::Move(-1, 1)),
            Some(Request::MouseMove {
                dx: -block,
                dy: block
            })
        );
        assert_eq!(
            workflow.mouse_key(Key::Move(1, 0)),
            Some(Request::MouseMove { dx: block, dy: 0 })
        );
        assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Mouse));
        assert!(!workflow.mouse_repeating());
    }
    workflow.update(5000, MOVING);
    assert!(workflow.take_selection().is_none());

    // A tall display measures a block on its width, and smooth is as before.
    let tall = Rect {
        x: 0.0,
        y: 0.0,
        width: 800.0,
        height: 1280.0,
    };
    workflow.set_mouse_area(tall, tall, 1.0, 1);
    workflow.set_mouse_movement(MouseMovement::Blocks, BlockSize::Medium, 0);
    assert_eq!(
        workflow.mouse_key(Key::Move(0, -1)),
        Some(Request::MouseMove { dx: 0, dy: -80 })
    );
    workflow.set_mouse_movement(MouseMovement::Smooth, BlockSize::Medium, 0);
    assert_eq!(
        workflow.mouse_key(Key::Move(0, -1)),
        Some(Request::MouseMove { dx: 0, dy: -6 })
    );
}

#[test]
fn blocks_with_repeat_hop_at_the_scan_rate_until_a_switch_stops_them() {
    use crate::mouse_repeat::{BlockSize, MouseMovement};
    use crate::scan_mouse::Key;
    let mut workflow = session(false).technique;
    workflow.open_mouse(true);
    workflow.set_mouse_settings(100, 1000, 250, 250, true);
    workflow.set_mouse_movement(MouseMovement::Blocks, BlockSize::Large, 0);
    let block = crate::mouse_repeat::block_distance(
        workflow.point.screen.width,
        workflow.point.screen.height,
        BlockSize::Large,
    );
    let interval = workflow.point.config.mouse_scan.interval_ms;
    let context = MOVING;
    // The first block moves at once.
    assert_eq!(
        workflow.mouse_key(Key::Move(0, 1)),
        Some(Request::MouseMove { dx: 0, dy: block })
    );
    assert!(workflow.mouse_repeating());
    assert!(workflow.move_repeat.is_none());
    workflow.update(interval - 1, context);
    assert!(workflow.take_selection().is_none());
    workflow.update(1, context);
    assert_eq!(
        workflow.take_selection(),
        Some(Request::MouseMove { dx: 0, dy: block })
    );
    // A stalled tick hops once.
    workflow.update(interval * 4, context);
    assert_eq!(
        workflow.take_selection(),
        Some(Request::MouseMove { dx: 0, dy: block })
    );
    workflow.update(0, context);
    assert!(workflow.take_selection().is_none());

    assert!(workflow.stop_mouse_repeat());
    assert!(workflow.block_hop.is_none());
    assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Mouse));
    workflow.update(interval * 2, context);
    assert!(!matches!(
        workflow.take_selection(),
        Some(Request::MouseMove { .. })
    ));
}

#[test]
fn blocks_with_a_chosen_speed_hop_at_that_interval() {
    use crate::mouse_repeat::{BlockSize, MouseMovement};
    use crate::scan_mouse::Key;
    let mut workflow = session(false).technique;
    workflow.open_mouse(true);
    workflow.set_mouse_settings(100, 1000, 250, 250, true);
    let block_ms = 1500;
    assert_ne!(
        u64::from(block_ms),
        workflow.point.config.mouse_scan.interval_ms
    );
    workflow.set_mouse_movement(MouseMovement::Blocks, BlockSize::Medium, block_ms);
    let block = crate::mouse_repeat::block_distance(
        workflow.point.screen.width,
        workflow.point.screen.height,
        BlockSize::Medium,
    );
    let context = MOVING;
    assert_eq!(
        workflow.mouse_key(Key::Move(-1, 0)),
        Some(Request::MouseMove { dx: -block, dy: 0 })
    );
    workflow.update(u64::from(block_ms) - 1, context);
    assert!(workflow.take_selection().is_none());
    workflow.update(1, context);
    assert_eq!(
        workflow.take_selection(),
        Some(Request::MouseMove { dx: -block, dy: 0 })
    );
}

#[test]
fn changing_movement_or_display_ends_a_block_hop() {
    use crate::mouse_repeat::{BlockSize, MouseMovement};
    use crate::scan_mouse::Key;
    let mut workflow = session(false).technique;
    workflow.open_mouse(true);
    workflow.set_mouse_settings(100, 1000, 250, 250, true);
    workflow.set_mouse_movement(MouseMovement::Blocks, BlockSize::Medium, 0);
    workflow.mouse_key(Key::Move(1, 0));
    assert!(workflow.mouse_repeating());
    // Saving the same choice again leaves the hop alone.
    workflow.set_mouse_movement(MouseMovement::Blocks, BlockSize::Medium, 0);
    assert!(workflow.mouse_repeating());
    workflow.set_mouse_movement(MouseMovement::Blocks, BlockSize::Small, 0);
    assert!(!workflow.mouse_repeating());
    assert!(workflow.block_hop.is_none());

    workflow.mouse_key(Key::Move(1, 0));
    workflow.set_mouse_movement(MouseMovement::Blocks, BlockSize::Small, 1000);
    assert!(!workflow.mouse_repeating());
    assert!(workflow.block_hop.is_none());

    workflow.mouse_key(Key::Move(1, 0));
    workflow.set_mouse_movement(MouseMovement::Smooth, BlockSize::Small, 0);
    assert!(!workflow.mouse_repeating());

    workflow.set_mouse_movement(MouseMovement::Blocks, BlockSize::Small, 0);
    workflow.mouse_key(Key::Move(1, 0));
    let next_screen = Rect {
        x: 1000.0,
        y: 20.0,
        width: 1000.0,
        height: 800.0,
    };
    workflow.set_mouse_area(next_screen, next_screen, 1.0, 2);
    assert!(!workflow.mouse_repeating());
    assert!(workflow.block_hop.is_none());

    // A scroll carries on through a movement change.
    workflow.mouse_key(Key::Scroll(1));
    workflow.set_mouse_movement(MouseMovement::Smooth, BlockSize::Small, 0);
    assert!(workflow.mouse_repeating());
}

#[test]
fn a_hop_left_by_another_page_never_resumes_and_draws_no_acceleration() {
    use crate::input::PointerFeedback;
    use crate::mouse_repeat::{BlockSize, MouseMovement};
    use crate::scan_mouse::Key;
    let context = MOVING;
    let mut workflow = session(false).technique;
    workflow.open_mouse(true);
    workflow.set_mouse_settings(100, 1000, 250, 250, true);
    workflow.set_mouse_movement(MouseMovement::Blocks, BlockSize::Medium, 0);
    workflow.mouse_key(Key::Drag);
    workflow.mouse_key(Key::Move(1, 0));
    // A hop keeps one size and pace, and carries a held drag.
    assert_eq!(
        workflow.mouse_feedback(),
        Some(PointerFeedback::RepeatMove {
            accelerated: false,
            dragging: true
        })
    );
    // A page such as the keyboard took over mid-hop and came back to
    // the panel without ending it. Turning blocks off drops the hop.
    workflow.stage = Stage::Mouse;
    workflow.set_mouse_movement(MouseMovement::Smooth, BlockSize::Medium, 0);
    assert!(workflow.block_hop.is_none());

    // So does the next smooth move, however blocks came to be off.
    workflow.set_mouse_movement(MouseMovement::Blocks, BlockSize::Medium, 0);
    workflow.mouse_key(Key::Move(1, 0));
    workflow.stage = Stage::Mouse;
    workflow.mouse.blocks = false;
    assert_eq!(
        workflow.mouse_key(Key::Move(0, 1)),
        Some(Request::MouseMove { dx: 0, dy: 1 })
    );
    assert!(workflow.block_hop.is_none());
    assert_eq!(
        workflow.mouse_feedback(),
        Some(PointerFeedback::RepeatMove {
            accelerated: true,
            dragging: true
        })
    );
    for _ in 0..40 {
        workflow.update(33, context);
        if let Some(Request::MouseMove { dx, dy }) = workflow.take_selection() {
            assert_eq!(dx, 0, "the old hop came back");
            assert!(dy > 0);
        }
    }
}

#[test]
fn the_blocks_tile_label_follows_the_setting() {
    use crate::mouse_repeat::{BlockSize, MouseMovement};
    use crate::scan_mouse::Key;
    let mut workflow = session(false).technique;
    workflow.open_mouse(true);
    workflow.mouse_key(Key::Page(MousePage::Speed));
    assert_eq!(
        workflow.mouse.rows_for_test()[0],
        [Key::Speed(-1), Key::Speed(1), Key::Blocks, Key::MoreClicks]
    );
    assert_eq!(workflow.mouse.label_for_test(Key::Blocks), "Blocks\nOff");
    assert_eq!(
        workflow.mouse_key(Key::Blocks),
        Some(Request::MouseMovementToggle)
    );
    assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Mouse));
    workflow.set_mouse_movement(MouseMovement::Blocks, BlockSize::Medium, 0);
    assert_eq!(workflow.mouse.label_for_test(Key::Blocks), "Blocks\nOn");
    // The choice outlives the panel being rebuilt.
    workflow.open_mouse(true);
    assert!(workflow.mouse.blocks);
}

#[test]
fn mouse_one_step_uses_the_shared_direction_distance_at_saved_speeds() {
    let screen = SCREEN;
    for (speed, distance) in [(5, 1), (100, 12), (225, 27), (1350, 162)] {
        for (x, y) in [
            (-1, -1),
            (0, -1),
            (1, -1),
            (-1, 0),
            (1, 0),
            (-1, 1),
            (0, 1),
            (1, 1),
        ] {
            let mut workflow = workflow_on(&last_mode(), screen);
            workflow.open_mouse(true);
            workflow.set_mouse_settings(speed, 1000, 250, 250, false);
            assert_eq!(
                workflow.mouse_key(crate::scan_mouse::Key::Move(x, y)),
                Some(Request::MouseMove {
                    dx: i32::from(x) * distance,
                    dy: i32::from(y) * distance,
                })
            );
            assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Mouse));
        }
    }
}

#[test]
fn scanned_scroll_repeats_while_held_and_stops_on_release() {
    let mut workflow = session(false).technique;
    workflow.open_mouse(true);
    workflow.set_mouse_settings(100, 1000, 250, 120, true);
    for (direction, dy) in [(1, 5), (-1, -5)] {
        assert_eq!(
            workflow.mouse_key(crate::scan_mouse::Key::Scroll(direction)),
            Some(Request::MouseScroll { dy })
        );
        assert_eq!(
            workflow.phase(),
            Phase::Workflow(WorkflowPhase::MouseScrolling)
        );
        assert_eq!(
            workflow.mouse_feedback(),
            Some(crate::input::PointerFeedback::RepeatScroll { dx: 0, dy })
        );
        workflow.update(119, MOVING);
        assert_eq!(workflow.take_selection(), None);
        workflow.update(1, MOVING);
        assert_eq!(workflow.take_selection(), Some(Request::MouseScroll { dy }));
        workflow.update(
            370,
            UpdateContext {
                switch_held: true,
                ..MOVING
            },
        );
        assert_eq!(workflow.take_selection(), Some(Request::MouseScroll { dy }));
        assert!(workflow.mouse_repeating());
        assert!(workflow.stop_mouse_repeat());
        assert!(!workflow.stop_mouse_repeat());
        assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Mouse));
        workflow.update(120, MOVING);
        assert_eq!(workflow.take_selection(), None);
    }
}

#[test]
fn scanned_scroll_single_step_and_cleanup_paths() {
    let mut workflow = session(false).technique;
    workflow.open_mouse(true);
    workflow.set_mouse_settings(100, 1000, 250, 80, false);
    assert_eq!(
        workflow.mouse_key(crate::scan_mouse::Key::Scroll(1)),
        Some(Request::MouseScroll { dy: 5 })
    );
    assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Mouse));
    assert!(!workflow.stop_mouse_repeat());
    workflow.set_mouse_settings(100, 1000, 250, 80, true);
    workflow.mouse_key(crate::scan_mouse::Key::Scroll(-1));
    workflow.execution_failed("input failed".into());
    assert_eq!(workflow.mouse_feedback(), None);
    assert_eq!(
        workflow.scroll_repeat.as_ref().map(|repeat| repeat.dy()),
        None
    );
    workflow.handle(Action::Select);
    workflow.mouse_key(crate::scan_mouse::Key::Scroll(1));
    workflow.set_mouse_settings(100, 1000, 250, 80, false);
    assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Mouse));
    assert!(!workflow.stop_mouse_repeat());
    workflow.set_mouse_settings(100, 1000, 250, 80, true);
    workflow.mouse_key(crate::scan_mouse::Key::Scroll(1));
    let next_screen = Rect {
        x: 1000.0,
        y: 20.0,
        width: 1000.0,
        height: 800.0,
    };
    workflow.set_mouse_area(next_screen, next_screen, 1.0, 2);
    assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Mouse));
    assert_eq!(
        workflow.scroll_repeat.as_ref().map(|repeat| repeat.dy()),
        None
    );
    workflow.mouse_key(crate::scan_mouse::Key::Scroll(1));
    workflow.reset();
    assert_eq!(
        workflow.scroll_repeat.as_ref().map(|repeat| repeat.dy()),
        None
    );
    assert_eq!(workflow.mouse_feedback(), None);
}

#[test]
fn changing_mouse_settings_or_display_ends_a_held_move_repeat() {
    use crate::scan_mouse::Key;
    let mut workflow = session(false).technique;
    workflow.open_mouse(true);
    workflow.set_mouse_settings(100, 1000, 250, 80, true);
    assert!(matches!(
        workflow.mouse_key(Key::Move(1, 0)),
        Some(Request::MouseMove { .. })
    ));
    assert!(workflow.mouse_repeating());
    workflow.set_mouse_settings(105, 1000, 250, 80, true);
    assert!(!workflow.mouse_repeating());
    assert!(!workflow.stop_mouse_repeat());

    workflow.mouse_key(Key::Move(1, 0));
    let next_screen = Rect {
        x: 1000.0,
        y: 20.0,
        width: 1000.0,
        height: 800.0,
    };
    workflow.set_mouse_area(next_screen, next_screen, 1.0, 2);
    assert!(!workflow.mouse_repeating());
    assert!(workflow.move_repeat.is_none());
    assert!(!workflow.stop_mouse_repeat());
}

#[test]
fn panel_position_is_shared_and_survives_rebuilding_panels() {
    use crate::{scan_mouse::Key, scan_panel::Dock};
    let screen = SCREEN;
    let mut workflow = workflow_on(&last_mode(), screen);
    workflow.open_mouse(true);
    let dock = Dock { column: 2, row: 1 };
    assert_eq!(workflow.mouse_key(Key::Dock), None);
    assert_eq!(workflow.mouse_key(Key::Position(dock)), None);
    assert_eq!(workflow.mouse.dock, dock);
    assert_eq!(
        workflow.mouse_key(Key::Keyboard),
        Some(Request::OpenKeyboard)
    );
    assert_eq!(workflow.keyboard.dock, dock);
    workflow.execution_succeeded();
    assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Keyboard));
    let dock = Dock { column: 0, row: 0 };
    workflow.keyboard.dock = dock;
    workflow.handle(Action::Next);
    workflow.keyboard_closed();
    assert_eq!(workflow.mouse.dock, dock, "keyboard choices move the mouse");
    workflow.reset();
    workflow.open_mouse(true);
    assert_eq!((workflow.keyboard.dock, workflow.mouse.dock), (dock, dock));
}

#[test]
fn a_saved_panel_position_is_restored_and_only_chosen_positions_are_saved() {
    use crate::{scan_mouse::Key, scan_panel::Dock};
    let screen = SCREEN;
    let config = Config {
        panel_avoids_pointer: true,
        ..last_mode()
    };
    let saved = Dock { column: 1, row: 0 };
    let mut workflow = workflow_on(&config, screen).with_dock(saved);
    assert_eq!(workflow.unsaved_dock(), None, "a loaded dock is saved");
    workflow.open_mouse(true);
    assert_eq!(
        (workflow.keyboard.dock, workflow.mouse.dock),
        (saved, saved)
    );
    let panel = workflow.frame().tiles[0].rect;
    assert_eq!(panel, saved.rect(screen, (panel.width, panel.height)));

    // Moving out of the pointer's way is not a choice.
    workflow.set_pointer(Some((640.0, 60.0)));
    assert!(workflow.moved.is_some());
    assert_eq!(workflow.unsaved_dock(), None);

    let chosen = Dock { column: 2, row: 2 };
    assert_eq!(workflow.mouse_key(Key::Dock), None);
    assert_eq!(workflow.mouse_key(Key::Position(chosen)), None);
    assert_eq!(workflow.unsaved_dock(), Some(chosen));
    // A failed save leaves it to retry after the next action.
    assert_eq!(workflow.unsaved_dock(), Some(chosen));
    workflow.dock_saved(chosen);
    assert_eq!(workflow.unsaved_dock(), None, "saved once");

    // The next scan keeps the chosen dock.
    let mut next = workflow_on(&config, screen).with_dock(Dock::default());
    next.resume_from(&workflow);
    next.open_mouse(true);
    assert_eq!(next.mouse.dock, chosen);
    assert_eq!(next.unsaved_dock(), None);
    // Home and the action menus open at the same dock, which they never change.
    next.open_home();
    let menu = next.frame().tiles[0].rect;
    assert_eq!(menu, chosen.rect(screen, (menu.width, menu.height)));
    let bar = crate::scan_panel::menu_bar(&next.frame()).unwrap();
    assert!(next.takes_clicks_at((bar.x + 1.0, bar.y + 1.0)));
    // The bar's window can reach a pixel past the bar, and no further.
    assert!(next.takes_clicks_at((bar.x - 1.0, bar.y + 1.0)));
    assert!(!next.takes_clicks_at((bar.x + 1.0, bar.y + bar.height + 2.0)));
    assert!(!next.takes_clicks_at((bar.x - 2.0, bar.y + 1.0)));
    next.set_pointer(Some((bar.x + 1.0, bar.y + 1.0)));
    assert_eq!(
        next.frame().tiles[0].rect,
        menu,
        "the pointer over the menu bar leaves Home where it is"
    );
    next.set_pointer(Some((menu.x + 1.0, menu.y + menu.height - 1.0)));
    assert_ne!(next.frame().tiles[0].rect, menu, "Home avoids the pointer");
    assert_eq!(next.unsaved_dock(), None);
}

#[test]
fn back_scans_the_parent_from_the_top_with_the_current_preferences() {
    use crate::scan_preferences::PanelSize;
    let screen = Rect {
        x: 0.0,
        y: 0.0,
        width: 1920.0,
        height: 1080.0,
    };
    let selected_texts = |frame: &Frame| {
        frame
            .tiles
            .iter()
            .filter(|tile| tile.selected)
            .map(|tile| tile.text.clone())
            .collect::<Vec<_>>()
    };
    let mut config = last_mode();
    let mut w = workflow_on(&config, screen);
    w.source = (120, 80);
    w.stage = Stage::Menu;
    w.selected(Item::Group(Kind::Mouse));
    // Move well past the top before going down a level.
    w.handle(Action::Next);
    w.handle(Action::Next);
    w.selected(Item::Group(Kind::Browser));
    assert_eq!(w.menu.kind, Kind::Browser);
    // Preferences change while the submenu is open.
    config.scan_preferences.panel_size = PanelSize::Large;
    w.apply_config(config.point(), false);
    w.selected(Item::Back);
    assert_eq!(w.menu.kind, Kind::Mouse);

    // The same menu opened afresh with the same preferences looks identical.
    let mut fresh = workflow_on(&config, screen);
    fresh.source = (120, 80);
    fresh.stage = Stage::Menu;
    fresh.selected(Item::Group(Kind::Mouse));
    let (back, opened) = (w.frame(), fresh.frame());
    assert_eq!(selected_texts(&back), selected_texts(&opened));
    assert_eq!(back.tiles[0].rect, opened.tiles[0].rect);
    // The larger size took effect: the menu grew past its default width.
    let mut standard = workflow_on(&last_mode(), screen);
    standard.stage = Stage::Menu;
    standard.selected(Item::Group(Kind::Mouse));
    assert!(back.tiles[0].rect.width > standard.frame().tiles[0].rect.width);
}
#[test]
fn size_changes_update_open_panels_without_resetting_the_scan() {
    use crate::scan_preferences::PanelSize;
    let screen = Rect {
        x: 0.0,
        y: 0.0,
        width: 1920.0,
        height: 1080.0,
    };
    let mut config = last_mode();
    let mut workflow = workflow_on(&config, screen);
    workflow.open_mouse(true);
    workflow.handle(Action::Next);
    let selected = workflow
        .frame()
        .tiles
        .iter()
        .filter(|tile| tile.selected)
        .map(|tile| tile.text.clone())
        .collect::<Vec<_>>();
    config.scan_preferences.panel_size = PanelSize::Large;
    workflow.apply_config(config.point(), false);
    let frame = workflow.frame();
    assert!((frame.tiles[0].rect.width - 568.0 * 1.2).abs() < 1e-8);
    assert_eq!(
        selected,
        frame
            .tiles
            .iter()
            .filter(|tile| tile.selected)
            .map(|tile| tile.text.clone())
            .collect::<Vec<_>>()
    );
    assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Mouse));
}

#[test]
fn open_panels_move_out_of_the_pointers_way_only_when_enabled() {
    use crate::scan_panel::Dock;
    let screen = SCREEN;
    let background = |workflow: &Workflow| workflow.frame().tiles[0].rect;
    let bottom = Dock::default().rect(screen, (568.0, 372.0));
    let top = Dock { column: 1, row: 0 }.rect(screen, (568.0, 372.0));
    let over_bottom = Some((640.0, 700.0));
    let mut workflow = workflow_on(&last_mode(), screen);
    workflow.open_mouse(true);
    workflow.set_pointer(over_bottom);
    assert_eq!(background(&workflow), bottom, "off by default");

    let config = Config {
        panel_avoids_pointer: true,
        ..last_mode()
    };
    workflow.apply_config(config.point(), false);
    assert!(workflow.panel_avoids_pointer());
    workflow.set_pointer(over_bottom);
    let frame = workflow.frame();
    assert_eq!(frame.tiles[0].rect, top);
    assert!(frame
        .tiles
        .iter()
        .all(|tile| tile.rect.y < top.y + top.height));
    assert_eq!(
        workflow.mouse.dock,
        Dock::default(),
        "the chosen dock is kept"
    );
    workflow.set_pointer(Some((640.0, 100.0)));
    assert_eq!(
        background(&workflow),
        bottom,
        "returns once the pointer leaves"
    );

    workflow.mouse_key(crate::scan_mouse::Key::Keyboard);
    workflow.execution_succeeded();
    assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Keyboard));
    let keyboard_bounds = background(&workflow);
    let size = (keyboard_bounds.width, keyboard_bounds.height);
    let top = Dock { column: 1, row: 0 }.rect(screen, size);
    let bottom = Dock::default().rect(screen, size);
    workflow.set_pointer(over_bottom);
    assert_eq!(background(&workflow), top, "the keyboard also moves");
    workflow.set_pointer(None);
    assert_eq!(background(&workflow), bottom);

    // A closed panel forgets where it moved, so a middle dock chooses afresh when reopened.
    let middle = Dock { column: 1, row: 1 };
    workflow.set_dock(middle);
    let area = middle.rect(screen, size);
    workflow.set_pointer(Some((640.0, area.y + 50.0)));
    assert_eq!(workflow.moved, Some(Dock::default()));
    workflow.keyboard_closed();
    workflow.open_point();
    workflow.set_pointer(Some((640.0, area.y + 50.0)));
    assert_eq!(workflow.moved, None);
}
#[test]
fn menus_share_the_panel_dock_avoid_the_pointer_and_mark_their_points() {
    use crate::scan_panel::Dock;
    let screen = Rect {
        x: -1280.0,
        y: 0.0,
        width: 1280.0,
        height: 720.0,
    };
    let work = Rect {
        height: 680.0,
        ..screen
    };
    let config = Config {
        panel_avoids_pointer: true,
        ..last_mode()
    };
    let mut workflow = workflow_on(&config, screen);
    workflow.set_keyboard_area(work);
    let top = Dock { column: 1, row: 0 };
    workflow.set_dock(top);
    workflow.source = (-640, 100);
    workflow.open(Kind::Actions);
    let frame = workflow.frame();
    let panel = frame.tiles[0].rect;
    let size = (panel.width, panel.height);
    assert_eq!(panel, top.rect(work, size), "docked in the work area");
    assert_eq!(
        frame.strips,
        crosshair((-640, 100), screen, 1.0),
        "the chosen point stays marked"
    );
    let bar = crate::scan_panel::menu_bar(&frame).expect("every panel has a menu bar");
    workflow.set_pointer(Some((bar.x + 1.0, bar.y + 1.0)));
    assert_eq!(
        workflow.frame().tiles[0].rect,
        panel,
        "the pointer over the menu bar leaves the menu where it is"
    );
    workflow.set_pointer(Some((bar.x + 1.0, bar.y + bar.height + 1.0)));
    let away = Dock { column: 1, row: 2 }.rect(work, size);
    assert_eq!(
        workflow.frame().tiles[0].rect,
        away,
        "the menu moves out of the pointer's way"
    );
    assert_eq!(workflow.dock, top, "the chosen dock is kept");
    // The moved menu's bar is where its home bar is, shifted with the panel.
    workflow.set_pointer(Some((bar.x + 1.0, bar.y - panel.y + away.y + 1.0)));
    assert_eq!(
        workflow.frame().tiles[0].rect,
        away,
        "the pointer over the moved menu's bar keeps it there"
    );
    workflow.set_pointer(None);
    assert_eq!(workflow.frame().tiles[0].rect, panel);

    // A docked menu is not beside the destination, so both ends of a drag are marked.
    workflow.destination = (-200, 600);
    workflow.open(Kind::ConfirmDrag);
    let mut ends = crosshair((-640, 100), screen, 1.0);
    ends.extend(crosshair((-200, 600), screen, 1.0));
    assert_eq!(workflow.frame().strips, ends);

    // A work area left on another display is passed over for this display.
    workflow.set_keyboard_area(Rect { x: 0.0, ..work });
    workflow.open(Kind::Home);
    let frame = workflow.frame();
    let panel = frame.tiles[0].rect;
    assert_eq!(panel, top.rect(screen, (panel.width, panel.height)));
    assert!(frame.strips.is_empty(), "Home acts at no point");
}
fn extra(label: &str, action: PanelAction, span: u8) -> crate::custom_panels::Cell {
    crate::custom_panels::Cell {
        label: label.into(),
        action,
        span,
        color: None,
        show_icon: false,
    }
}
#[test]
fn the_keyboard_dictation_key_runs_dictation_and_keeps_the_keyboard() {
    let mut workflow = session(false).technique;
    workflow.open_home();
    assert_eq!(
        workflow.selected(Item::Keyboard),
        Some(Request::OpenKeyboard)
    );
    workflow.execution_succeeded();
    assert!(matches!(
        workflow.choose_key(crate::scan_keyboard::Key::Dictation),
        Some(Request::Command {
            command: crate::scan_menu::Command::Dictation,
            ..
        })
    ));
    workflow.execution_succeeded();
    assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Keyboard));
    // A failure keeps the keyboard, says why, and Select carries on.
    let message = |workflow: &Workflow| workflow.frame().label.map(|label| label.text);
    assert!(workflow
        .choose_key(crate::scan_keyboard::Key::Dictation)
        .is_some());
    workflow.execution_failed("This app has no Start Dictation menu item.".into());
    assert_eq!(
        workflow.phase(),
        Phase::Workflow(WorkflowPhase::KeyboardSuspended)
    );
    assert_eq!(
        message(&workflow).as_deref(),
        Some("This app has no Start Dictation menu item. · Select to carry on")
    );
    workflow.handle(Action::Select);
    assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Keyboard));
    assert_eq!(message(&workflow), None);
    // Another key that fails keeps the general message.
    assert!(workflow
        .choose_key(crate::scan_keyboard::Key::Character('a', 'A'))
        .is_some());
    workflow.execution_failed("Unsupported key.".into());
    assert_eq!(
        message(&workflow).as_deref(),
        Some("Input failed · Select to try again")
    );
}
#[test]
fn close_keyboard_shows_where_it_goes_and_goes_there() {
    use crate::point_scan::ControlMode;
    use crate::scan_keyboard::Key;
    let close_label = |workflow: &Workflow| {
        workflow
            .frame()
            .tiles
            .iter()
            .find(|tile| tile.text.starts_with("Close to"))
            .expect("a Close key")
            .text
            .clone()
    };
    let open = |workflow: &mut Workflow| {
        assert_eq!(
            workflow.selected(Item::Keyboard),
            Some(Request::OpenKeyboard)
        );
        workflow.execution_succeeded();
        assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Keyboard));
    };

    // From Home, back to Home.
    let mut workflow = session(false).technique;
    workflow.open_home();
    open(&mut workflow);
    assert_eq!(close_label(&workflow), "Close to\nHome");
    assert_eq!(workflow.choose_key(Key::Close), None);
    assert!(workflow.home_open());

    // From the mouse panel, back to it.
    let mut workflow = session(false).technique;
    workflow.open_mouse(true);
    assert_eq!(
        workflow.choose_mouse_key(crate::scan_mouse::Key::Keyboard),
        Some(Request::OpenKeyboard)
    );
    workflow.execution_succeeded();
    assert_eq!(close_label(&workflow), "Close to\nMouse");
    assert_eq!(workflow.choose_key(Key::Close), None);
    assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Mouse));

    // From neither, to the mode used last.
    let mut workflow = session(false).technique;
    workflow.point.config.control_mode = ControlMode::Point;
    workflow.reset();
    open(&mut workflow);
    assert_eq!(close_label(&workflow), "Close to\nPoint");
    assert_eq!(workflow.choose_key(Key::Close), None);
    assert!(matches!(workflow.phase(), Phase::Point(_)));

    let mut workflow = session(false).technique;
    workflow.point.config.control_mode = ControlMode::Mouse;
    workflow.reset();
    open(&mut workflow);
    assert_eq!(close_label(&workflow), "Close to\nMouse");
    assert_eq!(workflow.choose_key(Key::Close), None);
    assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Mouse));
}

fn tile_rect(frame: &Frame, text: &str) -> Rect {
    frame
        .tiles
        .iter()
        .find(|tile| tile.text.starts_with(text))
        .unwrap_or_else(|| panic!("no tile {text}"))
        .rect
}

#[test]
fn extra_tiles_on_the_mouse_panel_act_and_leave_as_their_action_says() {
    use crate::scan_mouse::Key;
    let screen = SCREEN;
    let mut workflow = workflow_on(&last_mode(), screen);
    workflow.set_panels(vec![crate::custom_panels::sample("greetings", "Greetings")]);
    let hello = extra(
        "Hello",
        PanelAction::Text {
            text: "Hello".into(),
        },
        1,
    );
    let mine = extra("Mine", PanelAction::MyPanels, 2);
    workflow.set_panel_extras(extra_rows(ExtraTarget::Mouse, vec![vec![hello, mine]]));
    workflow.open_mouse(true);
    // The row sits above the panel's bottom row; a span of two is twice as wide.
    let frame = workflow.frame();
    let (hello, mine, actions) = (
        tile_rect(&frame, "Hello"),
        tile_rect(&frame, "Mine"),
        tile_rect(&frame, "Home"),
    );
    assert!(tile_rect(&frame, "Left click").y < hello.y && hello.y < actions.y);
    assert_eq!(hello.y, mine.y);
    assert!(mine.width > hello.width * 1.9);
    // Typing leaves the panel open and scanning.
    assert_eq!(
        workflow.choose_mouse_key(Key::Extra(0, 0)),
        Some(Request::Text("Hello".into()))
    );
    workflow.execution_succeeded();
    assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Mouse));
    assert!(!workflow.mouse.suspended());
    // My panels lists the panels, and Back returns to the mouse panel.
    assert_eq!(workflow.choose_mouse_key(Key::Extra(0, 1)), None);
    assert_eq!(workflow.menu.kind, Kind::Panels);
    assert!(workflow.mouse_open());
    assert_eq!(workflow.selected(Item::Back), None);
    assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Mouse));
    // A tile that is gone from the row does nothing.
    assert_eq!(workflow.choose_mouse_key(Key::Extra(3, 0)), None);
    // A held drag is ended before a page can open over it.
    assert_eq!(
        workflow.choose_mouse_key(Key::Drag),
        Some(Request::MouseDrag)
    );
    assert_eq!(workflow.choose_mouse_key(Key::Extra(0, 1)), None);
    assert!(workflow.mouse.dragging && workflow.mouse_open());
    assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Mouse));
    assert_eq!(
        workflow.choose_mouse_key(Key::Drag),
        Some(Request::MouseDrag)
    );
    assert!(!workflow.mouse.dragging);
    // So is one held when a tile would start a point scan, which takes the
    // panel away without letting go of the button: a scanning method, or
    // another display.
    use crate::scan_menu::Setting;
    let leaving = [
        (
            PanelAction::Setting {
                setting: Setting::LineMode,
            },
            Request::Setting(Setting::LineMode),
        ),
        (
            PanelAction::Setting {
                setting: Setting::GridMode,
            },
            Request::Setting(Setting::GridMode),
        ),
        (PanelAction::Display { next: true }, Request::Display(true)),
        (
            PanelAction::Display { next: false },
            Request::Display(false),
        ),
    ];
    for (action, request) in leaving {
        workflow.set_panel_extras(extra_rows(
            ExtraTarget::Mouse,
            vec![vec![extra("Leave", action.clone(), 1)]],
        ));
        workflow.open_mouse(true);
        assert_eq!(workflow.mouse_key(Key::Drag), Some(Request::MouseDrag));
        assert_eq!(
            workflow.choose_mouse_key(Key::Extra(0, 0)),
            None,
            "{action:?}"
        );
        assert!(workflow.mouse.dragging && workflow.mouse_open());
        assert_eq!(
            workflow.frame().label.unwrap().text,
            "End drag before leaving the panel"
        );
        // With the drag ended the tile does what it says.
        assert_eq!(workflow.mouse_key(Key::Drag), Some(Request::MouseDrag));
        assert_eq!(
            workflow.choose_mouse_key(Key::Extra(0, 0)),
            Some(request),
            "{action:?}"
        );
    }
    // A setting that keeps the panel is no reason to end a drag.
    workflow.set_panel_extras(extra_rows(
        ExtraTarget::Mouse,
        vec![vec![extra(
            "Faster",
            PanelAction::Setting {
                setting: Setting::FasterLine,
            },
            1,
        )]],
    ));
    workflow.open_mouse(true);
    assert_eq!(workflow.mouse_key(Key::Drag), Some(Request::MouseDrag));
    assert_eq!(
        workflow.choose_mouse_key(Key::Extra(0, 0)),
        Some(Request::Setting(Setting::FasterLine))
    );
    assert!(workflow.mouse.dragging && workflow.mouse_open());
    // Close stops scanning and keeps Panel scanning, as the panel's own key does,
    // letting go of a held drag.
    workflow.set_panel_extras(extra_rows(
        ExtraTarget::Mouse,
        vec![vec![extra("Done", PanelAction::Close, 1)]],
    ));
    workflow.open_mouse(true);
    assert_eq!(workflow.mouse_key(Key::Drag), Some(Request::MouseDrag));
    assert_eq!(
        workflow.choose_mouse_key(Key::Extra(0, 0)),
        Some(Request::Close)
    );
    assert!(workflow.stage == Stage::Idle);
    assert!(!workflow.mouse.dragging);
    assert_eq!(
        workflow.control_mode(),
        crate::point_scan::ControlMode::Mouse
    );
    // An added Back tile leaves the same way.
    workflow.set_panel_extras(extra_rows(
        ExtraTarget::Mouse,
        vec![vec![extra("Done", PanelAction::Back, 1)]],
    ));
    workflow.open_mouse(true);
    assert_eq!(
        workflow.choose_mouse_key(Key::Extra(0, 0)),
        Some(Request::Close)
    );
    assert!(workflow.stage == Stage::Idle);
    // The Speed and more page and the Position page keep their rows.
    workflow.open_mouse(true);
    workflow.choose_mouse_key(Key::Page(MousePage::Speed));
    assert!(workflow
        .frame()
        .tiles
        .iter()
        .all(|tile| tile.text != "Done"));
    // A row of wide tiles shares the panel's width; the keys decide it.
    let plain = workflow_on(&last_mode(), screen);
    let mut wide = workflow_on(&last_mode(), screen);
    wide.set_panel_extras(extra_rows(
        ExtraTarget::Mouse,
        vec![(0..8)
            .map(|n| extra(&format!("Tile {n}"), PanelAction::Close, 4))
            .collect()],
    ));
    let (mut plain, mut wide) = (plain, wide);
    plain.open_mouse(true);
    wide.open_mouse(true);
    let (before, after) = (plain.frame(), wide.frame());
    assert_eq!(before.tiles[0].rect.width, after.tiles[0].rect.width);
    assert_eq!(
        tile_rect(&after, "Tile 0").width,
        tile_rect(&after, "Tile 7").width
    );
    assert!(tile_rect(&after, "Tile 0").width < tile_rect(&after, "Left click").width);
}

#[test]
fn switch_panel_actions_start_resume_and_handle_deleted_panels() {
    let screen = SCREEN;
    let mut workflow = workflow_on(&last_mode(), screen);
    workflow.set_panels(vec![crate::custom_panels::sample("greetings", "Greetings")]);
    let mut session = Session::new(workflow, true);
    assert_eq!(
        session.action(Action::OpenCustomPanel("greetings".into())),
        None
    );
    assert!(session.active());
    assert_eq!(
        session.technique.menu.custom_id.as_deref(),
        Some("greetings")
    );
    assert!(session.technique.frame().strips.is_empty());
    session.action(Action::Pause);
    assert!(session.paused());
    session.action(Action::OpenMenu(Kind::Editing));
    assert!(session.active());
    assert!(!session.paused());
    assert_eq!(session.technique.menu.kind, Kind::Editing);
    session.technique.selected(Item::Back);
    assert!(session.technique.home_open());
    // A panel that is gone, or a menu no switch can open, leaves Home open
    // with the reason, waiting for Select.
    for (action, reason) in [
        (Action::OpenCustomPanel("gone".into()), PANEL_GONE),
        (Action::OpenMenu(Kind::Actions), MENU_NOT_OPENED_ALONE),
    ] {
        assert_eq!(session.action(action), None, "{reason}");
        assert!(session.technique.home_open(), "{reason}");
        assert_menu_waits_with(&mut session, reason);
        assert!(session.technique.home_open(), "{reason}");
    }
}

#[test]
fn line_or_grid_chosen_from_home_keeps_home_open() {
    let mut s = home_session();
    s.action(Action::Select);
    assert!(s.technique.home_open());
    let config = s.technique.point.config.clone();
    s.technique.apply_config(config.clone(), true);
    assert!(s.technique.home_open());
    assert_eq!(s.technique.menu.kind, Kind::Home);
    // After a point, the same change restarts the point scan as before.
    choose_in(&mut s, 0, 0);
    s.technique.execution_succeeded();
    s.technique.apply_config(config, true);
    assert!(matches!(s.technique.phase(), Phase::Point(_)));
}

#[test]
fn switches_and_tiles_saved_for_more_actions_open_home() {
    let screen = SCREEN;
    // A switch assigned to More actions before it was retired.
    let action: Action = serde_json::from_str(r#"{"openMenu":"more"}"#).unwrap();
    assert_eq!(action, Action::OpenMenu(Kind::More));
    assert!(action.valid_assignment());
    let mut session = Session::new(workflow_on(&last_mode(), screen), true);
    assert_eq!(session.action(action), None);
    assert!(session.active());
    assert_eq!(session.technique.menu.kind, Kind::Home);
    assert!(session.technique.home_open());
    assert_eq!(session.technique.error, None);
    // A tile on one of the user's panels that opened More actions.
    let mut panel = crate::custom_panels::sample("old", "Old");
    panel.rows[0][0].action = PanelAction::OpenPanel {
        panel: BuiltInPanel::Menu(Kind::More),
    };
    assert_eq!(panel.validate(), Ok(()));
    session.technique.set_panels(vec![panel]);
    session.action(Action::OpenCustomPanel("old".into()));
    assert_eq!(session.technique.menu.custom_id.as_deref(), Some("old"));
    session.technique.selected(Item::Custom(0));
    assert_eq!(session.technique.menu.kind, Kind::Home);
    assert!(session.technique.home_open());
    // A saved rearrangement of More actions stays on disk and is not used.
    let overrides = crate::builtin_panels::by_kind(&std::collections::BTreeMap::from([(
        "more".to_string(),
        crate::builtin_panels::default_document(Kind::Home),
    )]));
    assert!(overrides.is_empty());
}

#[test]
fn a_trial_opens_the_page_over_home_so_back_returns_there() {
    let screen = SCREEN;
    let mut workflow = workflow_on(&last_mode(), screen);
    workflow.set_panels(vec![crate::custom_panels::sample("greetings", "Greetings")]);
    // One of the user's panels, with Back leading Home.
    assert_eq!(
        workflow.open_for_trial(&TrialTarget::Panel {
            id: "greetings".into()
        }),
        Ok(None)
    );
    assert_eq!(workflow.menu.custom_id.as_deref(), Some("greetings"));
    assert_eq!(workflow.selected(Item::Back), None);
    assert!(workflow.home_open());
    // A panel that is gone, and a menu that needs a point, are refused.
    assert!(workflow
        .open_for_trial(&TrialTarget::Panel { id: "gone".into() })
        .is_err());
    assert!(workflow
        .open_for_trial(&TrialTarget::Menu {
            menu: Kind::Actions
        })
        .is_err());
    // A built-in menu, Home itself, and the native panels.
    assert_eq!(
        workflow.open_for_trial(&TrialTarget::Menu {
            menu: Kind::Editing
        }),
        Ok(None)
    );
    assert_eq!(workflow.menu.kind, Kind::Editing);
    assert_eq!(
        workflow.open_for_trial(&TrialTarget::Menu { menu: Kind::Home }),
        Ok(None)
    );
    assert!(workflow.home_open());
    assert_eq!(
        workflow.open_for_trial(&TrialTarget::Native {
            panel: ExtraTarget::Mouse
        }),
        Ok(Some(Request::OpenMouse))
    );
    assert!(workflow.mouse_open());
    assert_eq!(
        workflow.open_for_trial(&TrialTarget::Native {
            panel: ExtraTarget::Keyboard
        }),
        Ok(Some(Request::OpenKeyboard))
    );
    workflow.execution_succeeded();
    assert!(workflow.keyboard_open());
    workflow.keyboard_closed();
    assert!(workflow.home_open(), "the keyboard closes back to Home");
}

#[test]
fn extra_columns_run_down_the_right_of_both_panels() {
    let screen = SCREEN;
    let hello = extra(
        "Hello",
        PanelAction::Text {
            text: "Hello".into(),
        },
        1,
    );
    let column: Vec<_> = (0..6)
        .map(|n| extra(&format!("C{n}"), PanelAction::Close, 1))
        .collect();
    // Mouse: a column of six beside five rows adds a sixth row below.
    let mut workflow = workflow_on(&last_mode(), screen);
    workflow.set_panel_extras(extras_on(
        ExtraTarget::Mouse,
        PanelExtras {
            rows: Vec::new(),
            columns: vec![vec![hello.clone()], column.clone()],
        },
    ));
    workflow.open_mouse(true);
    let frame = workflow.frame();
    let (drag, first, c0, c5, actions) = (
        tile_rect(&frame, "Start drag"),
        tile_rect(&frame, "Hello"),
        tile_rect(&frame, "C0"),
        tile_rect(&frame, "C5"),
        tile_rect(&frame, "Home"),
    );
    assert_eq!(first.y, drag.y, "column 1 starts beside the top row");
    assert!(first.x > drag.x + drag.width, "to the right of the keys");
    assert!(c0.x > first.x + first.width, "column 2 further right");
    assert!((c0.x - c5.x).abs() < 0.01, "a column lines up");
    assert!(
        c5.y > actions.y,
        "the sixth tile makes a row below the panel"
    );
    assert_eq!(
        workflow.choose_mouse_key(crate::scan_mouse::Key::Column(0, 0)),
        Some(Request::Text("Hello".into()))
    );
    assert_eq!(
        workflow.choose_mouse_key(crate::scan_mouse::Key::Column(1, 5)),
        Some(Request::Close)
    );
    // Keyboard: the column lines up down rows of different widths, and
    // a tile beside the suggestions can be chosen.
    let mut workflow = workflow_on(&last_mode(), screen);
    workflow.set_panel_extras(extras_on(
        ExtraTarget::Keyboard,
        PanelExtras {
            rows: Vec::new(),
            columns: vec![column.clone()],
        },
    ));
    workflow.open_home();
    workflow.selected(Item::Keyboard);
    workflow.execution_succeeded();
    let frame = workflow.frame();
    let (c0, c4, space, letters) = (
        tile_rect(&frame, "C0"),
        tile_rect(&frame, "C4"),
        tile_rect(&frame, "Space"),
        tile_rect(&frame, "Letters"),
    );
    // Rows of different widths: within a key gap of each other.
    assert!((c0.x - c4.x).abs() < 9.0, "lines up");
    assert!((c0.width - c4.width).abs() < 9.0);
    assert!(c0.x > space.x + space.width && c0.x > letters.x);
    assert_eq!(
        workflow.choose_key(crate::scan_keyboard::Key::Column(0, 0)),
        None
    );
    assert!(!workflow.keyboard_open(), "Close closed the keyboard");
}

/// A workflow with these tiles added to the mouse panel or the keyboard.
fn with_added_tiles(target: ExtraTarget, tiles: Vec<crate::custom_panels::Cell>) -> Workflow {
    let screen = SCREEN;
    let mut workflow = workflow_on(&last_mode(), screen);
    workflow.set_panels(vec![crate::custom_panels::sample("greetings", "Greetings")]);
    workflow.set_panel_extras(extra_rows(target, vec![tiles]));
    workflow
}
fn open_keyboard_from_home(workflow: &mut Workflow) {
    workflow.open_home();
    assert_eq!(
        workflow.selected(Item::Keyboard),
        Some(Request::OpenKeyboard)
    );
    workflow.execution_succeeded();
    assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Keyboard));
}
/// Opens the only panel of a board session from Home's My panels.
fn open_only_panel(s: &mut Session<Workflow>) {
    s.action(Action::Select);
    assert_eq!(choose_in(s, 3, 1), None);
    assert_eq!(s.action(Action::Select), None);
    assert!(s.technique.menu.custom_id.is_some());
}

#[test]
fn a_tile_added_to_the_mouse_panel_clicks_and_scrolls_at_the_pointer() {
    use crate::scan_mouse::Key;
    let mut workflow = with_added_tiles(
        ExtraTarget::Mouse,
        vec![
            extra(
                "Right",
                PanelAction::Click {
                    button: MouseButton::Right,
                    count: 1,
                },
                1,
            ),
            extra(
                "Left",
                PanelAction::Scroll {
                    direction: ScrollDirection::Left,
                },
                1,
            ),
        ],
    );
    workflow.open_mouse(true);
    workflow.set_pointer(Some((400.0, 300.0)));
    // The mouse panel never has a chosen point, so the click is at the pointer.
    assert_eq!(
        workflow.choose_mouse_key(Key::Extra(0, 0)),
        Some(Request::MouseClick {
            right: true,
            count: 1
        })
    );
    workflow.execution_succeeded();
    assert_eq!(
        workflow.choose_mouse_key(Key::Extra(0, 1)),
        Some(Request::Scroll {
            point: (400, 300),
            dx: -3,
            dy: 0
        })
    );
    assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Mouse));
}

#[test]
fn point_opened_from_any_tile_returns_home_if_it_fails() {
    let point = || {
        extra(
            "Point",
            PanelAction::OpenPanel {
                panel: BuiltInPanel::Point,
            },
            1,
        )
    };
    let fails_to_home = |workflow: &mut Workflow, request: Option<Request>| {
        assert_eq!(request, Some(Request::OpenPoint));
        workflow.execution_failed("Input could not be released.".into());
        assert_eq!(workflow.menu.kind, Kind::Home);
        assert!(workflow.home_open());
    };
    // Added to the mouse panel.
    let mut workflow = with_added_tiles(ExtraTarget::Mouse, vec![point()]);
    workflow.open_mouse(true);
    let request = workflow.choose_mouse_key(crate::scan_mouse::Key::Extra(0, 0));
    fails_to_home(&mut workflow, request);
    // Added to the keyboard.
    let mut workflow = with_added_tiles(ExtraTarget::Keyboard, vec![point()]);
    open_keyboard_from_home(&mut workflow);
    let request = workflow.choose_key(crate::scan_keyboard::Key::Extra(0, 0));
    fails_to_home(&mut workflow, request);
    // On one of the user's panels.
    let mut s = board_session(vec![board(
        "first",
        "First",
        vec![vec![(
            "Point",
            PanelAction::OpenPanel {
                panel: BuiltInPanel::Point,
            },
        )]],
    )]);
    open_only_panel(&mut s);
    let request = s.action(Action::Select);
    fails_to_home(&mut s.technique, request);
}

fn check_hidden_panel(
    s: &mut Session<Workflow>,
    tiles: Vec<crate::scanning::FrameTile>,
    resume: Action,
) {
    assert!(!tiles.is_empty());
    assert!(s.paused());
    assert_eq!(
        s.technique.phase(),
        Phase::Workflow(WorkflowPhase::PanelHidden)
    );
    assert!(s.frame().tiles.is_empty());
    for _ in 0..40 {
        s.tick(250, false);
    }
    assert_eq!(s.action(Action::Next), None);
    assert!(s.frame().tiles.is_empty());
    assert_eq!(s.action(resume), None);
    assert!(!s.paused());
    assert_eq!(s.frame().tiles, tiles);
}

#[test]
fn hiding_home_freezes_the_highlight_until_select_or_the_same_switch() {
    let mut s = board_session(vec![]);
    s.action(Action::Select);
    s.action(Action::Next);
    for resume in [Action::Select, Action::HidePanel] {
        let tiles = s.frame().tiles;
        assert_eq!(s.action(Action::HidePanel), None);
        check_hidden_panel(&mut s, tiles, resume);
    }
    s.action(Action::HidePanel);
    s.action(Action::Stop);
    assert!(!s.active());
    s.action(Action::Select);
    assert!(!s.frame().tiles.is_empty());
}

#[test]
fn showing_a_paused_panel_keeps_the_pause_until_another_switch_opens_a_panel() {
    let mut s = home_session();
    s.action(Action::Select);
    s.action(Action::Pause);
    s.action(Action::HidePanel);
    s.action(Action::Select);
    assert!(s.paused());
    assert!(!s.frame().tiles.is_empty());
    s.action(Action::HidePanel);
    assert_eq!(s.action(Action::OpenMouse), Some(Request::OpenMouse));
    assert!(!s.paused());
    assert!(!s.frame().tiles.is_empty());
}

#[test]
fn restoring_each_panel_gives_the_highlight_a_full_interval() {
    for action in [Action::Select, Action::OpenMouse, Action::OpenKeyboard] {
        let mut s = home_session();
        if s.action(action).is_some() {
            s.technique.execution_succeeded();
        }
        let interval = s.technique.active_preferences().interval_ms;
        let tiles = s.frame().tiles;
        advance_auto(&mut s, interval - 1, false);
        s.action(Action::HidePanel);
        check_hidden_panel(&mut s, tiles.clone(), Action::Select);
        advance_auto(&mut s, interval - 1, false);
        assert_eq!(s.frame().tiles, tiles);
        s.tick(1, false);
        assert_ne!(s.frame().tiles, tiles);
    }
}

#[test]
fn hide_tile_returns_to_the_same_custom_panel_without_selecting_again() {
    let mut s = board_session(vec![board(
        "first",
        "First",
        vec![
            vec![("Hide", PanelAction::HidePanel)],
            vec![("Close", PanelAction::Close)],
        ],
    )]);
    open_only_panel(&mut s);
    let tiles = s.frame().tiles;
    assert_eq!(s.action(Action::Select), None);
    check_hidden_panel(&mut s, tiles, Action::Select);
}

#[test]
fn hiding_during_a_drag_keeps_the_mouse_panel_visible() {
    let mut s = highlight_hide_tile(ExtraTarget::Mouse);
    s.technique.mouse.dragging = true;
    assert_eq!(s.action(Action::Select), None);
    assert!(!s.frame().tiles.is_empty());
    assert_eq!(s.action(Action::HidePanel), None);
    assert!(!s.frame().tiles.is_empty());
    assert!(s.technique.mouse.dragging);
}

fn highlight_hide_tile(target: ExtraTarget) -> Session<Workflow> {
    let mut s = Session::new(
        with_added_tiles(target, vec![extra("Hide", PanelAction::HidePanel, 1)]),
        true,
    );
    s.technique.point.config.keyboard_scan.pattern = crate::scan_preferences::Pattern::Linear;
    s.technique.point.config.mouse_scan.pattern = crate::scan_preferences::Pattern::Linear;
    let action = match target {
        ExtraTarget::Keyboard => Action::OpenKeyboard,
        ExtraTarget::Mouse => Action::OpenMouse,
    };
    s.action(action);
    s.technique.execution_succeeded();
    for _ in 0..s.frame().tiles.len() {
        if s.frame()
            .tiles
            .iter()
            .any(|tile| tile.selected && tile.text == "Hide")
        {
            return s;
        }
        s.action(Action::Next);
    }
    panic!("Hide tile was never highlighted");
}

/// The time the panels in these scans go unused before they shrink.
const HIDE_AFTER_MS: u64 = 5000;

/// `config` with panels that shrink after [`HIDE_AFTER_MS`]. No pass limit, so a
/// scan left alone is still running when its panel shrinks.
fn hiding(mut config: Config) -> Config {
    config.scan_preferences.hide_panels = true;
    config.scan_preferences.hide_panel_after_ms = HIDE_AFTER_MS;
    config.scan_preferences.pass_limit = 0;
    config
}

/// A scan from Home. Scanning automatically, its highlight is due to move on
/// the very tick its panel shrinks.
fn hiding_session(automatic: bool) -> Session<Workflow> {
    let config = hiding(Config {
        automatic,
        block_interval_ms: 250,
        ..Config::default()
    });
    assert_eq!(HIDE_AFTER_MS % config.block_interval_ms, 0);
    Session::new(workflow_on(&config, LEFT_SCREEN), automatic)
}

fn panel_shrunk(s: &Session<Workflow>) -> bool {
    s.technique.phase() == Phase::Workflow(WorkflowPhase::PanelShrunk)
}

/// The one tile left of a shrunk panel, with nothing else on screen.
fn shrunk_tile(s: &Session<Workflow>) -> crate::scanning::FrameTile {
    let mut frame = s.frame();
    let tile = frame.tiles.pop().unwrap();
    assert_eq!(
        tile.style.unwrap().role,
        crate::scanning::TileRole::ShrunkPanel
    );
    assert_eq!(
        frame,
        crate::scanning::Frame {
            color: frame.color,
            clicks: frame.clicks,
            ..Default::default()
        }
    );
    tile
}

/// Lets `ms` pass without a switch, taking each tick's request as the runtime does.
fn unused_for(s: &mut Session<Workflow>, ms: u64) {
    for elapsed in std::iter::repeat_n(100, (ms / 100) as usize).chain([ms % 100]) {
        s.tick(elapsed, false);
        s.take_selection();
    }
}

/// The panel showing now is still there a moment before its time, and shrunk at it.
fn hides_at_its_time(s: &mut Session<Workflow>) {
    unused_for(s, HIDE_AFTER_MS - 1);
    assert!(!panel_shrunk(s));
    assert!(s.frame().tiles.len() > 1);
    s.tick(1, false);
    assert!(panel_shrunk(s));
    shrunk_tile(s);
}

/// The panel that shrank unused stays an icon however long it is left. `switch`
/// then brings it back as it was drawn in `tiles`, and does nothing else.
fn comes_back_on(
    s: &mut Session<Workflow>,
    tiles: Vec<crate::scanning::FrameTile>,
    switch: Action,
) {
    assert!(!tiles.is_empty());
    assert!(panel_shrunk(s));
    let icon = shrunk_tile(s);
    unused_for(s, 10_000);
    assert_eq!(shrunk_tile(s), icon);
    assert_eq!(s.action(switch), None);
    assert!(!s.paused());
    assert_eq!(s.frame().tiles, tiles);
}

#[test]
fn an_unused_panel_hides_at_its_time_and_any_switch_brings_it_back_in_place() {
    for automatic in [false, true] {
        for open in [Action::Select, Action::OpenMouse, Action::OpenKeyboard] {
            for switch in [
                Action::Select,
                Action::HidePanel,
                Action::Next,
                Action::Back,
                Action::Reverse,
                Action::Pause,
                Action::ClickAtPointer,
                Action::ToggleMouseBlocks,
            ] {
                let mut s = hiding_session(automatic);
                if s.action(open.clone()).is_some() {
                    s.technique.execution_succeeded();
                }
                unused_for(&mut s, HIDE_AFTER_MS - 1);
                let tiles = s.frame().tiles;
                assert!(!panel_shrunk(&s));
                s.tick(1, false);
                comes_back_on(&mut s, tiles, switch);
                // Back on screen, it has its whole time again.
                hides_at_its_time(&mut s);
            }
        }
    }
}

#[test]
fn panels_stay_until_they_are_used_unless_a_time_is_chosen() {
    for automatic in [false, true] {
        let config = Config {
            automatic,
            block_interval_ms: 300,
            ..Config::default()
        };
        assert_eq!(config.point().hide_panel_after_ms, None);
        let mut s = Session::new(workflow_on(&config, LEFT_SCREEN), automatic);
        s.action(Action::Select);
        unused_for(&mut s, 10 * 60 * 1000);
        assert!(!panel_shrunk(&s));
        assert!(!s.frame().tiles.is_empty());
    }
}

#[test]
fn a_shrunk_panel_is_its_own_icon_where_the_panel_is_docked() {
    use crate::scan_panel::Dock;
    let greetings = || {
        board(
            "greetings",
            "Greetings",
            vec![vec![("Back", PanelAction::Back)]],
        )
    };
    for (open, icon) in [
        (Action::Select, "House"),
        (Action::OpenMenu(Kind::Media), "Music"),
        (Action::OpenKeyboard, "Keyboard"),
        (Action::OpenMouse, "Mouse"),
        (Action::OpenCustomPanel("greetings".into()), "PanelsTopLeft"),
    ] {
        for row in 0..3 {
            for column in 0..3 {
                let dock = Dock { column, row };
                let mut s = hiding_session(false);
                s.technique.set_panels(vec![greetings()]);
                s.technique.set_dock(dock);
                if s.action(open.clone()).is_some() {
                    s.technique.execution_succeeded();
                }
                let panel = s.frame().tiles[0].clone();
                unused_for(&mut s, HIDE_AFTER_MS);
                let tile = shrunk_tile(&s);
                assert_eq!(tile.style.unwrap().icon, Some(icon));
                assert!(tile.text.is_empty() && !tile.selected);
                assert_eq!(tile.appearance, panel.appearance);
                assert_eq!(tile.band, panel.band);
                assert_eq!(tile.rect.width, 64.0 * panel.scale);
                assert_eq!(tile.rect.height, tile.rect.width);
                let expected = dock.rect(LEFT_SCREEN, (tile.rect.width, tile.rect.height));
                assert_eq!(tile.rect, expected, "{icon} {dock:?}");
                // Not chosen by touch, it passes every click to the window behind.
                let middle = (
                    tile.rect.x + tile.rect.width / 2.0,
                    tile.rect.y + tile.rect.height / 2.0,
                );
                assert!(!s.technique.takes_clicks_at(middle));
                assert_eq!(s.touched(middle), None);
                assert!(panel_shrunk(&s));
            }
        }
    }
}

#[test]
fn a_touch_on_the_icon_only_brings_the_panel_back() {
    for open in [Action::Select, Action::OpenKeyboard, Action::OpenMouse] {
        let mut s = hiding_session(false);
        s.technique.point.config.touch_panels = true;
        if s.action(open.clone()).is_some() {
            s.technique.execution_succeeded();
        }
        s.action(Action::Next);
        let tiles = s.frame().tiles;
        unused_for(&mut s, HIDE_AFTER_MS);
        let rect = shrunk_tile(&s).rect;
        assert_eq!(s.frame().clicks, crate::scanning::ClickArea::Panel);
        let inside = (rect.x + 1.0, rect.y + rect.height - 1.0);
        assert!(s.technique.takes_clicks_at(inside));
        // Beside the icon, even where the open panel was, does nothing.
        let beside = (rect.x - 10.0, inside.1);
        assert!(!s.technique.takes_clicks_at(beside));
        assert_eq!(s.touched(beside), None);
        assert!(panel_shrunk(&s));
        assert_eq!(s.touched(inside), Some(None), "{open:?}");
        assert_eq!(s.frame().tiles, tiles, "{open:?}");
        assert!(!s.paused());
        // Back on screen, it has its whole time again.
        hides_at_its_time(&mut s);
        // A panel the user hides leaves nothing to touch.
        s.action(Action::Next);
        s.action(Action::HidePanel);
        assert!(s.frame().tiles.is_empty());
        assert_eq!(s.touched(inside), None);
    }
}

#[test]
fn a_double_click_on_the_icon_does_not_choose_the_tile_that_appears_under_it() {
    let mut s = hiding_session(false);
    s.technique.point.config.touch_panels = true;
    s.action(Action::OpenMenu(Kind::Media));
    let key = tile_at(&s, "Mute");
    unused_for(&mut s, HIDE_AFTER_MS);
    let icon = shrunk_tile(&s).rect;
    assert_eq!(s.touched((icon.x, icon.y)), Some(None));
    assert_eq!(s.touched(key), None, "at once");
    unused_for(&mut s, 499);
    assert_eq!(s.touched(key), None, "a moment before the wait is over");
    s.tick(1, false);
    assert!(s.touched(key).flatten().is_some());
    // The mouse panel takes the second click too, so it does not reach the
    // window behind, and stays under the pointer to do it.
    let mut mouse = hiding_session(false);
    mouse.technique.point.config.touch_panels = true;
    mouse.technique.point.config.panel_avoids_pointer = true;
    mouse.action(Action::OpenMouse);
    mouse.technique.execution_succeeded();
    let open = mouse.frame().tiles[0].rect;
    unused_for(&mut mouse, HIDE_AFTER_MS);
    let icon = shrunk_tile(&mouse).rect;
    let at = (icon.x + 32.0, icon.y + 32.0);
    mouse.technique.set_pointer(Some(at));
    assert_eq!(mouse.touched(at), Some(None));
    mouse.technique.set_pointer(Some(at));
    assert_eq!(mouse.frame().tiles[0].rect, open);
    assert_eq!(mouse.frame().clicks, crate::scanning::ClickArea::Absorb);
    assert!(mouse.technique.takes_clicks_at(at));
    unused_for(&mut mouse, 500);
    mouse.technique.set_pointer(Some(at));
    assert_eq!(mouse.frame().clicks, crate::scanning::ClickArea::MenuBar);
    assert_ne!(mouse.frame().tiles[0].rect, open);
    // A switch brings it back ready to touch.
    s.technique.execution_succeeded();
    unused_for(&mut s, HIDE_AFTER_MS);
    s.action(Action::Next);
    assert!(s.touched(key).flatten().is_some());
}

#[test]
fn the_icon_moves_away_from_the_pointer_and_only_when_the_pointer_is_on_it() {
    let mut s = hiding_session(false);
    s.technique.point.config.panel_avoids_pointer = true;
    s.action(Action::Select);
    let panel = s.frame().tiles[0].rect;
    unused_for(&mut s, HIDE_AFTER_MS);
    let home = shrunk_tile(&s).rect;
    // Where the open panel was, but not on the icon.
    s.technique
        .set_pointer(Some((panel.x + 1.0, panel.y + panel.height - 1.0)));
    assert_eq!(shrunk_tile(&s).rect, home);
    // Its top edge is no menu bar, so the pointer there moves it too.
    s.technique.set_pointer(Some((home.x + 1.0, home.y + 1.0)));
    let moved = shrunk_tile(&s).rect;
    assert_eq!((moved.x, moved.y), (home.x, LEFT_SCREEN.y));
    // Touched, it has to stay put.
    s.technique.point.config.touch_panels = true;
    s.technique.set_pointer(Some((home.x + 1.0, home.y + 1.0)));
    assert_eq!(shrunk_tile(&s).rect, home);
}

#[test]
fn a_shrunk_panel_stays_an_icon_when_a_phone_joins_or_leaves() {
    let mut s = hiding_session(false);
    s.action(Action::OpenKeyboard);
    s.technique.execution_succeeded();
    unused_for(&mut s, HIDE_AFTER_MS);
    let icon = shrunk_tile(&s);
    assert!(s.technique.retain_panel());
    assert!(panel_shrunk(&s));
    assert_eq!(shrunk_tile(&s), icon);
    // The user hid this one, so it stays off the screen.
    s.action(Action::Next);
    s.action(Action::HidePanel);
    assert!(s.technique.retain_panel());
    assert!(!panel_shrunk(&s));
    assert!(s.frame().tiles.is_empty());
}

#[test]
fn a_switch_or_a_hold_starts_the_time_to_hide_again() {
    let mut s = hiding_session(false);
    s.action(Action::Select);
    for used in [Action::Next, Action::Back, Action::Reverse, Action::Pause] {
        unused_for(&mut s, HIDE_AFTER_MS - 1);
        s.action(used);
    }
    unused_for(&mut s, HIDE_AFTER_MS - 1);
    // A switch held down, as during a hold action.
    s.tick(100, true);
    // A switch whose action runs outside the scan, such as a click at the pointer.
    unused_for(&mut s, HIDE_AFTER_MS - 1);
    s.switch_used();
    hides_at_its_time(&mut s);
}

#[test]
fn a_panel_waiting_at_its_pass_limit_hides_and_select_then_scans_it_again() {
    let mut config = hiding(Config {
        block_interval_ms: 300,
        ..Config::default()
    });
    config.scan_preferences.pass_limit = 1;
    let mut s = Session::new(workflow_on(&config, LEFT_SCREEN), true);
    s.action(Action::Select);
    let waiting = Phase::Workflow(WorkflowPhase::MenuSuspended);
    assert_ne!(s.technique.phase(), waiting);
    unused_for(&mut s, HIDE_AFTER_MS - 1000);
    // The one pass is over, and Home waits for Select without moving.
    assert_eq!(s.technique.phase(), waiting);
    let tiles = s.frame().tiles;
    unused_for(&mut s, 999);
    assert_eq!(s.frame().tiles, tiles);
    s.tick(1, false);
    comes_back_on(&mut s, tiles.clone(), Action::Next);
    assert_eq!(s.technique.phase(), waiting);
    // The next press is the one that scans again.
    assert_eq!(s.action(Action::Select), None);
    assert_ne!(s.technique.phase(), waiting);
    unused_for(&mut s, 300);
    assert_ne!(s.frame().tiles, tiles);
}

#[test]
fn a_failure_message_hides_with_its_panel_and_still_takes_its_own_select() {
    let mut s = hiding_session(false);
    s.action(Action::Select);
    s.execution_failed("Input failed.".into());
    let shown = s.frame();
    assert!(shown.label.is_some());
    unused_for(&mut s, HIDE_AFTER_MS - 1);
    assert_eq!(s.frame(), shown);
    s.tick(1, false);
    assert!(panel_shrunk(&s));
    assert!(s.frame().label.is_none());
    assert_eq!(s.action(Action::Select), None);
    assert_eq!(s.frame(), shown);
    assert_eq!(s.action(Action::Select), None);
    assert!(s.technique.error.is_none());
    assert!(s.frame().label.is_none());
}

#[test]
fn point_scanning_the_countdown_and_radar_never_hide() {
    let manual = || {
        hiding(Config {
            automatic: false,
            ..last_mode()
        })
    };
    // Lines waiting for a switch.
    let mut point = Session::new(workflow_on(&manual(), SCREEN), false);
    point.action(Action::Select);
    assert!(matches!(point.technique.phase(), Phase::Point(_)));
    // A paused Auto select countdown.
    let mut countdown = Session::new(
        workflow_on(
            &Config {
                auto_select_enabled: true,
                ..manual()
            },
            SCREEN,
        ),
        false,
    );
    for _ in 0..3 {
        countdown.action(Action::Select);
    }
    countdown.action(Action::Pause);
    assert!(countdown.technique.auto_selecting());
    // Radar waiting for a switch.
    let mut radar = Session::new(workflow_on(&manual(), SCREEN), false);
    radar.action(Action::OpenMouse);
    radar.technique.execution_succeeded();
    radar.technique.set_pointer(Some((640.0, 360.0)));
    radar.technique.mouse_key(crate::scan_mouse::Key::Radar);
    assert_eq!(
        radar.technique.phase(),
        Phase::Workflow(WorkflowPhase::MouseRadar)
    );
    for mut s in [point, countdown, radar] {
        let phase = s.technique.phase();
        let frame = s.frame();
        unused_for(&mut s, 60_000);
        assert_eq!(s.technique.phase(), phase);
        assert_eq!(s.frame(), frame);
    }
}

#[test]
fn a_panel_holding_a_drag_or_repeating_stays_then_gets_its_whole_time() {
    use crate::point_scan::MouseRepeatStopEdge::Release;
    type Busy = (fn() -> Session<Workflow>, fn(&mut Session<Workflow>));
    fn mouse_panel() -> Session<Workflow> {
        let mut s = hiding_session(false);
        s.action(Action::OpenMouse);
        s.technique.execution_succeeded();
        s
    }
    fn stop_repeat(s: &mut Session<Workflow>) {
        assert!(s.technique.stop_mouse_repeat());
    }
    /// One of the user's panels with its key tile chosen: held down, or repeating.
    fn key_tile(hold: bool) -> Session<Workflow> {
        let key = PanelAction::Key {
            keys: vec![if hold { "W" } else { "Tab" }.into()],
            repeat: !hold,
            hold,
        };
        let rows = vec![
            vec![("Forward", key), ("Back", PanelAction::Back)],
            vec![("Close", PanelAction::Close)],
        ];
        let mut s = board_session(vec![board("keys", "Keys", rows)]);
        s.technique.point.config.hide_panel_after_ms = Some(HIDE_AFTER_MS);
        s.action(Action::OpenCustomPanel("keys".into()));
        assert!(choose_in(&mut s, 0, 0).is_some());
        s.technique.execution_succeeded();
        assert_eq!(s.technique.holding_key(), hold);
        assert_eq!(
            s.technique.phase(),
            Phase::Workflow(WorkflowPhase::KeyboardRepeating)
        );
        s
    }
    let cases: [Busy; 5] = [
        (|| key_tile(true), stop_repeat),
        (|| key_tile(false), stop_repeat),
        (
            || {
                let mut s = mouse_panel();
                s.technique.mouse.dragging = true;
                s
            },
            |s| s.technique.mouse.dragging = false,
        ),
        (
            || {
                let mut s = mouse_panel();
                s.technique.set_mouse_settings(100, 1000, 250, 120, true);
                s.technique.mouse_key(crate::scan_mouse::Key::Scroll(1));
                assert_eq!(
                    s.technique.phase(),
                    Phase::Workflow(WorkflowPhase::MouseScrolling)
                );
                s
            },
            stop_repeat,
        ),
        (
            || {
                let mut s = repeating_backspace(Release);
                s.technique.point.config.hide_panel_after_ms = Some(HIDE_AFTER_MS);
                s
            },
            stop_repeat,
        ),
    ];
    for (busy, end) in cases {
        let mut s = busy();
        let phase = s.technique.phase();
        unused_for(&mut s, 60_000);
        assert_eq!(s.technique.phase(), phase);
        assert!(!s.frame().tiles.is_empty());
        // A drag still held shows no message about hiding: nobody asked.
        assert!(!s.technique.mouse.error);
        end(&mut s);
        hides_at_its_time(&mut s);
    }
}

#[test]
fn hide_tiles_on_the_keyboard_and_mouse_leave_the_scan_in_place() {
    for target in [ExtraTarget::Keyboard, ExtraTarget::Mouse] {
        let mut s = highlight_hide_tile(target);
        let tiles = s.frame().tiles;
        assert_eq!(s.action(Action::Select), None);
        check_hidden_panel(&mut s, tiles, Action::Select);
    }
}

#[test]
fn pause_pauses_the_scan_the_tile_is_on() {
    // On one of the user's panels, the panel pauses and Select resumes it.
    let mut s = board_session(vec![board(
        "first",
        "First",
        vec![
            vec![("Pause", PanelAction::Pause)],
            vec![("Close", PanelAction::Close)],
        ],
    )]);
    open_only_panel(&mut s);
    assert_eq!(s.action(Action::Select), None);
    assert!(s.technique.menu.suspended());
    assert_eq!(s.action(Action::Select), None);
    assert!(!s.technique.menu.suspended());
    assert_eq!(s.technique.menu.custom_id.as_deref(), Some("first"));
    // Added to the mouse panel, the mouse panel waits for Select.
    let mut workflow = with_added_tiles(
        ExtraTarget::Mouse,
        vec![extra("Pause", PanelAction::Pause, 1)],
    );
    workflow.open_mouse(true);
    assert_eq!(
        workflow.choose_mouse_key(crate::scan_mouse::Key::Extra(0, 0)),
        None
    );
    assert!(workflow.mouse.suspended());
    assert_eq!(
        workflow.phase(),
        Phase::Workflow(WorkflowPhase::MouseSuspended)
    );
    // Added to the keyboard, the keyboard waits for Select. The keyboard
    // handles its own Pause before the tile reaches `panel_action`, so this
    // checks the behaviour, not the dispatcher.
    let mut workflow = with_added_tiles(
        ExtraTarget::Keyboard,
        vec![extra("Pause", PanelAction::Pause, 1)],
    );
    open_keyboard_from_home(&mut workflow);
    assert_eq!(
        workflow.choose_key(crate::scan_keyboard::Key::Extra(0, 0)),
        None
    );
    assert!(workflow.keyboard.suspended());
    assert_eq!(
        workflow.phase(),
        Phase::Workflow(WorkflowPhase::KeyboardSuspended)
    );
}

/// The index of the first tile on the open page with this action.
fn tile_index(menu: &Menu, action: &PanelAction) -> usize {
    (0..)
        .map_while(|index| menu.cell(index).map(|cell| (index, cell)))
        .find(|(_, cell)| cell.action == *action)
        .map(|(index, _)| index)
        .unwrap_or_else(|| panic!("no {action:?} tile"))
}

#[test]
fn back_on_a_menu_opened_from_the_mouse_panel_returns_to_it() {
    let mut workflow = with_added_tiles(ExtraTarget::Mouse, vec![]);
    workflow.handle(Action::OpenMouse);
    workflow.set_pointer(Some((300.0, 200.0)));
    open_more_clicks(&mut workflow);
    assert_eq!(workflow.menu.kind, Kind::Mouse);
    assert!(workflow.mouse_page_open() && workflow.parent_menu.is_empty());
    let back = tile_index(&workflow.menu, &PanelAction::Back);
    assert_eq!(workflow.selected(Item::Custom(back)), None);
    assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Mouse));
    assert!(!workflow.mouse_page_open());
}

#[test]
fn pause_reverse_and_close_tiles_on_a_built_in_menu() {
    use crate::builtin_panels::{default_document, key};
    let mut editing = default_document(Kind::Editing);
    editing.rows.insert(
        0,
        vec![
            extra("Pause", PanelAction::Pause, 1),
            extra("Reverse", PanelAction::Reverse, 1),
            extra("Close", PanelAction::Close, 1),
        ],
    );
    let overrides = crate::builtin_panels::by_kind(&std::collections::BTreeMap::from([(
        key(Kind::Editing),
        editing,
    )]));
    let mut s = board_session(vec![]);
    s.technique.set_menu_overrides(overrides);
    s.action(Action::Select);
    assert_eq!(choose_in(&mut s, 1, 1), None);
    assert_eq!(s.technique.menu.kind, Kind::Editing);
    assert!(s.technique.menu.custom_id.is_none());
    // Pause waits on the menu until Select.
    let pause = tile_index(&s.technique.menu, &PanelAction::Pause);
    assert_eq!(s.technique.selected(Item::Custom(pause)), None);
    assert!(s.technique.menu.suspended());
    assert_eq!(s.action(Action::Select), None);
    assert!(!s.technique.menu.suspended());
    assert_eq!(s.technique.menu.kind, Kind::Editing);
    // Reverse turns the menu's scan around and leaves it open.
    let reverse = tile_index(&s.technique.menu, &PanelAction::Reverse);
    assert_eq!(s.technique.selected(Item::Custom(reverse)), None);
    assert_eq!(s.technique.menu.kind, Kind::Editing);
    assert!(s.active());
    // Close ends scanning.
    let close = tile_index(&s.technique.menu, &PanelAction::Close);
    assert_eq!(s.technique.selected(Item::Custom(close)), None);
    assert!(s.technique.finished());
    assert!(!s.technique.menu_open());
}

#[test]
fn back_or_close_added_to_the_mouse_panel_stops_scanning() {
    for action in [PanelAction::Back, PanelAction::Close] {
        let mut workflow =
            with_added_tiles(ExtraTarget::Mouse, vec![extra("Leave", action.clone(), 1)]);
        workflow.open_mouse(true);
        assert_eq!(
            workflow.choose_mouse_key(crate::scan_mouse::Key::Extra(0, 0)),
            Some(Request::Close),
            "{action:?}"
        );
        assert!(workflow.stage == Stage::Idle);
    }
}

#[test]
fn reverse_added_to_the_mouse_panel_turns_its_scan_around() {
    let mut workflow = with_added_tiles(
        ExtraTarget::Mouse,
        vec![extra("Reverse", PanelAction::Reverse, 1)],
    );
    workflow.open_mouse(true);
    let highlighted = |workflow: &Workflow| {
        workflow
            .frame()
            .tiles
            .iter()
            .filter(|tile| tile.selected)
            .map(|tile| tile.text.clone())
            .collect::<Vec<_>>()
    };
    // Step forward twice, then Reverse makes Next step back.
    workflow.mouse.handle(Action::Next);
    let first = highlighted(&workflow);
    workflow.mouse.handle(Action::Next);
    assert_ne!(highlighted(&workflow), first);
    assert_eq!(
        workflow.choose_mouse_key(crate::scan_mouse::Key::Extra(0, 0)),
        None
    );
    assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Mouse));
    workflow.mouse.handle(Action::Next);
    assert_eq!(highlighted(&workflow), first);
}

#[test]
fn a_menu_opened_from_a_tile_goes_back_to_where_the_tile_was() {
    let editing = || {
        extra(
            "Editing",
            PanelAction::OpenPanel {
                panel: BuiltInPanel::Menu(Kind::Editing),
            },
            1,
        )
    };
    // From the mouse panel, Back returns to it.
    let mut workflow = with_added_tiles(ExtraTarget::Mouse, vec![editing()]);
    workflow.open_mouse(true);
    assert_eq!(
        workflow.choose_mouse_key(crate::scan_mouse::Key::Extra(0, 0)),
        None
    );
    assert_eq!(workflow.menu.kind, Kind::Editing);
    assert_eq!(workflow.selected(Item::Back), None);
    assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Mouse));
    // From the keyboard, the keyboard closes and Back goes Home.
    let mut workflow = with_added_tiles(ExtraTarget::Keyboard, vec![editing()]);
    open_keyboard_from_home(&mut workflow);
    assert_eq!(
        workflow.choose_key(crate::scan_keyboard::Key::Extra(0, 0)),
        None
    );
    assert!(!workflow.keyboard_open());
    assert_eq!(workflow.menu.kind, Kind::Editing);
    assert_eq!(workflow.selected(Item::Back), None);
    assert!(workflow.home_open());
    // From one of the user's panels, Back returns to that panel.
    let mut s = board_session(vec![board(
        "first",
        "First",
        vec![vec![(
            "Editing",
            PanelAction::OpenPanel {
                panel: BuiltInPanel::Menu(Kind::Editing),
            },
        )]],
    )]);
    open_only_panel(&mut s);
    assert_eq!(s.action(Action::Select), None);
    assert_eq!(s.technique.menu.kind, Kind::Editing);
    assert_eq!(s.technique.selected(Item::Back), None);
    assert_eq!(s.technique.menu.custom_id.as_deref(), Some("first"));
}

#[test]
fn back_and_close_tiles_leave_the_panel_they_are_on() {
    // Added to the keyboard, Back closes it as its own Close key does.
    let mut workflow = with_added_tiles(
        ExtraTarget::Keyboard,
        vec![extra("Back", PanelAction::Back, 1)],
    );
    open_keyboard_from_home(&mut workflow);
    assert_eq!(
        workflow.choose_key(crate::scan_keyboard::Key::Extra(0, 0)),
        None
    );
    assert!(!workflow.keyboard_open());
    assert!(workflow.home_open());
    // On one of the user's panels, Close ends scanning without a request.
    let mut s = board_session(vec![board(
        "first",
        "First",
        vec![vec![("Close", PanelAction::Close)]],
    )]);
    open_only_panel(&mut s);
    crate::prediction::assert_ends_prediction(|| {
        assert_eq!(s.action(Action::Select), None);
    });
    assert!(!s.active());
}

#[test]
fn extra_tiles_on_the_keyboard_type_like_keys_and_close_it() {
    use crate::scan_keyboard::{Key, Page};
    let screen = SCREEN;
    let mut workflow = workflow_on(&last_mode(), screen);
    workflow.set_panel_extras(extra_rows(
        ExtraTarget::Keyboard,
        vec![vec![
            extra(
                "Hello",
                PanelAction::Text {
                    text: "Hello".into(),
                },
                1,
            ),
            extra("Done", PanelAction::Close, 1),
        ]],
    ));
    workflow.open_home();
    assert_eq!(
        workflow.selected(Item::Keyboard),
        Some(Request::OpenKeyboard)
    );
    workflow.execution_succeeded();
    assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Keyboard));
    // The row sits above the page row, on every page.
    let frame = workflow.frame();
    assert!(tile_rect(&frame, "Hello").y < tile_rect(&frame, "Letters").y);
    assert!(tile_rect(&frame, "Hello").y > tile_rect(&frame, "Space").y);
    assert_eq!(workflow.choose_key(Key::Page(Page::Symbols)), None);
    let frame = workflow.frame();
    assert!(tile_rect(&frame, "Hello").y < tile_rect(&frame, "Show numbers").y);
    // Typing waits for the result like a key, then scans on.
    assert_eq!(
        workflow.choose_key(Key::Extra(0, 0)),
        Some(Request::Text("Hello".into()))
    );
    assert_eq!(
        workflow.handle(Action::Select),
        None,
        "waiting for the text"
    );
    workflow.execution_succeeded();
    assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Keyboard));
    assert!(!workflow.keyboard.suspended());
    // A tile that cannot act leaves the keyboard scanning.
    workflow.set_panels(vec![]);
    workflow.set_panel_extras(extra_rows(
        ExtraTarget::Keyboard,
        vec![vec![
            extra(
                "Gone",
                PanelAction::OpenCustomPanel {
                    id: "greetings".into(),
                },
                1,
            ),
            extra("Done", PanelAction::Close, 1),
        ]],
    ));
    workflow.open_home();
    workflow.selected(Item::Keyboard);
    workflow.execution_succeeded();
    assert_eq!(workflow.choose_key(Key::Extra(0, 0)), None);
    // So does a tile that opens the keyboard from the keyboard.
    workflow.set_panel_extras(extra_rows(
        ExtraTarget::Keyboard,
        vec![vec![
            extra(
                "Keys",
                PanelAction::OpenPanel {
                    panel: BuiltInPanel::Keyboard,
                },
                1,
            ),
            extra("Done", PanelAction::Close, 1),
        ]],
    ));
    workflow.open_home();
    workflow.selected(Item::Keyboard);
    workflow.execution_succeeded();
    assert_eq!(workflow.choose_key(Key::Extra(0, 0)), None);
    assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Keyboard));
    assert!(!workflow.keyboard.suspended());
    // Close closes the keyboard; opened from Home, it goes back there.
    assert_eq!(workflow.choose_key(Key::Extra(0, 1)), None);
    assert!(!workflow.keyboard_open());
    assert!(workflow.home_open());
    // A row of wide tiles shares the keyboard's width; the keys decide it.
    let mut plain = workflow_on(&last_mode(), screen);
    plain.open_home();
    plain.selected(Item::Keyboard);
    plain.execution_succeeded();
    let mut wide = workflow_on(&last_mode(), screen);
    wide.set_panel_extras(extra_rows(
        ExtraTarget::Keyboard,
        vec![(0..8)
            .map(|n| extra(&format!("Tile {n}"), PanelAction::Close, 4))
            .collect()],
    ));
    wide.open_home();
    wide.selected(Item::Keyboard);
    wide.execution_succeeded();
    let (before, after) = (plain.frame(), wide.frame());
    assert_eq!(before.tiles[0].rect.width, after.tiles[0].rect.width);
    assert_eq!(
        tile_rect(&after, "Tile 0").width,
        tile_rect(&after, "Tile 7").width
    );
}

#[test]
fn mouse_keyboard_return_and_drag_state() {
    let screen = SCREEN;
    let mut workflow = workflow_on(&last_mode(), screen);
    workflow.open_mouse(true);
    assert_eq!(
        workflow.mouse_key(crate::scan_mouse::Key::Drag),
        Some(Request::MouseDrag)
    );
    assert!(workflow.mouse.dragging);
    assert_eq!(
        workflow.mouse_feedback(),
        Some(crate::input::PointerFeedback::Drag)
    );
    assert_eq!(
        workflow.mouse_key(crate::scan_mouse::Key::Keyboard),
        Some(Request::OpenKeyboard)
    );
    assert!(!workflow.mouse.dragging);
    assert_eq!(workflow.mouse_feedback(), None);
    workflow.execution_succeeded();
    assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Keyboard));
    assert_eq!(workflow.returns_to, Some(ReturnTo::MousePanel));
    workflow.keyboard_closed();
    assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Mouse));
    assert_eq!(
        workflow.control_mode(),
        crate::point_scan::ControlMode::Mouse
    );
    assert_eq!(
        workflow.mouse_feedback(),
        Some(crate::input::PointerFeedback::Move)
    );
    workflow.reset();
    assert_eq!(
        workflow.control_mode(),
        crate::point_scan::ControlMode::Mouse
    );
    workflow.start();
    assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Mouse));
}

#[test]
fn mouse_input_failure_clears_repeat_and_ring_until_resumed() {
    let mut workflow = session(false).technique;
    workflow.open_mouse(true);
    workflow.mouse_key(crate::scan_mouse::Key::Move(1, 0));
    assert!(matches!(
        workflow.mouse_feedback(),
        Some(crate::input::PointerFeedback::RepeatMove { .. })
    ));
    workflow.execution_failed("input failed".into());
    assert_eq!(workflow.mouse_feedback(), None);
    assert!(!workflow.stop_mouse_repeat());
    workflow.handle(Action::Select);
    assert_eq!(
        workflow.mouse_feedback(),
        Some(crate::input::PointerFeedback::Move)
    );
}
fn session(automatic: bool) -> Session<Workflow> {
    Session::new(
        workflow_on(
            &Config {
                automatic,
                block_interval_ms: 250,
                ..last_mode()
            },
            LEFT_SCREEN,
        ),
        automatic,
    )
}
#[test]
fn direct_keyboard_opens_from_every_workflow_and_cancels_pending_actions() {
    for stage in [
        Stage::Idle,
        Stage::Point,
        Stage::Menu,
        Stage::Countdown,
        Stage::Destination,
        Stage::Executing,
    ] {
        let mut s = session(false);
        s.action(Action::Select);
        s.action(Action::Pause);
        s.technique.stage = stage;
        s.technique.pending = Some(default_click((10, 20)));
        assert_eq!(s.action(Action::OpenKeyboard), Some(Request::OpenKeyboard));
        assert!(s.active());
        assert!(!s.paused());
        assert!(s.take_selection().is_none());
        s.technique.execution_succeeded();
        assert_eq!(
            s.technique.phase(),
            Phase::Workflow(WorkflowPhase::Keyboard)
        );
    }
    let mut idle = session(false);
    assert_eq!(
        idle.action(Action::OpenKeyboard),
        Some(Request::OpenKeyboard)
    );
    assert!(idle.active());
}
#[test]
fn chosen_keyboard_layout_opens_from_point_and_mouse_and_survives_save_failure() {
    use crate::point_scan::{ControlMode, KeyboardLayout};
    let screen = SCREEN;
    for mode in [ControlMode::Point, ControlMode::Mouse] {
        for layout in [KeyboardLayout::CommonLetters, KeyboardLayout::SimpleQwerty] {
            let config = Config {
                control_mode: mode,
                keyboard_layout: layout,
                ..last_mode()
            };
            let mut workflow = workflow_on(&config, screen);
            if mode == ControlMode::Mouse {
                workflow.handle(Action::OpenMouse);
            }
            assert_eq!(
                workflow.handle(Action::OpenKeyboard),
                Some(Request::OpenKeyboard)
            );
            workflow.execution_succeeded();
            assert_eq!(workflow.keyboard.layout, layout);
            workflow.keyboard_layout_pending = true;
            workflow.execution_failed("Cannot save scanning settings.".into());
            assert_eq!(workflow.keyboard.layout, layout);
            assert!(!workflow.keyboard.suspended());
            let next = Config {
                keyboard_layout: KeyboardLayout::Qwerty,
                ..config
            };
            workflow.apply_config(next.point(), false);
            assert_eq!(workflow.keyboard.layout, KeyboardLayout::Qwerty);
            workflow.keyboard_closed();
            if mode == ControlMode::Mouse {
                assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Mouse));
            }
        }
    }
}
#[test]
fn the_number_line_is_saved_shown_and_still_there_when_the_keyboard_opens_again() {
    use crate::scan_keyboard::Key;
    use crate::scan_menu::Setting;
    let mut config = last_mode();
    let mut workflow = workflow_on(&config, SCREEN);
    let open = |workflow: &mut Workflow| {
        workflow.handle(Action::OpenKeyboard);
        workflow.execution_succeeded();
    };
    let shown = |workflow: &Workflow| workflow.frame().tiles.iter().any(|tile| tile.text == "7");
    open(&mut workflow);
    assert!(!shown(&workflow));
    let request = Some(Request::Setting(Setting::KeyboardNumberLine(true)));
    assert_eq!(workflow.choose_key(Key::Numbers), request);
    workflow.execution_failed("Cannot save scanning settings.".into());
    assert!(!shown(&workflow));
    assert!(!workflow.keyboard.suspended());

    assert_eq!(workflow.choose_key(Key::Numbers), request);
    Setting::KeyboardNumberLine(true).apply(&mut config);
    workflow.apply_config(config.point(), false);
    workflow.execution_succeeded();
    assert!(shown(&workflow));
    workflow.keyboard_closed();
    open(&mut workflow);
    assert!(shown(&workflow));
}
#[test]
fn a_point_scan_follows_the_window_only_while_nothing_is_chosen() {
    let mut s = session(false);
    s.action(Action::Select);
    assert!(s.technique.follows_foreground());
    // Pausing chooses nothing.
    s.action(Action::Pause);
    s.action(Action::Pause);
    assert!(s.technique.follows_foreground());
    s.action(Action::Select);
    assert!(!s.technique.follows_foreground());
    s.action(Action::Select);
    // The source of a drag was chosen over a window.
    s.technique.selected(Item::Drag);
    assert_eq!(
        s.technique.phase(),
        Phase::Workflow(WorkflowPhase::DragDestination)
    );
    assert!(!s.technique.follows_foreground());
    // A scan restarted by a change of mode has nothing chosen in it.
    s.technique.apply_config(last_mode().point(), true);
    assert!(s.technique.follows_foreground());
}
#[test]
fn a_keyboard_that_fails_to_open_from_the_mouse_panel_returns_to_it() {
    let mut s = session(false);
    open(&mut s);
    assert_ne!(s.technique.source, (0, 0));
    assert_eq!(
        s.technique.selected(Item::MousePanel),
        Some(Request::OpenMouse)
    );
    // The point chosen before is not kept.
    assert_eq!(s.technique.source, (0, 0));
    assert_eq!(
        s.technique.mouse_key(crate::scan_mouse::Key::Keyboard),
        Some(Request::OpenKeyboard)
    );
    s.technique.execution_failed("Cleanup failed".into());
    assert_eq!(
        s.technique.phase(),
        Phase::Workflow(WorkflowPhase::MouseSuspended)
    );
    assert_eq!(s.technique.returns_to, None);
    assert_eq!(
        s.frame().label.map(|label| label.text).as_deref(),
        Some("Mouse action failed · Select to resume")
    );
}
#[test]
fn custom_predictions_follow_only_prediction_cells_and_skip_missing_words() {
    let mut workflow = workflow_on(&Config::default(), SCREEN);
    workflow.point.config.menu_scan.pattern = crate::scan_preferences::Pattern::Linear;
    workflow.set_panels(vec![board(
        "words",
        "Words",
        vec![
            vec![
                ("First", PanelAction::Prediction),
                ("Back", PanelAction::Back),
            ],
            vec![
                ("Second", PanelAction::Prediction),
                ("Third", PanelAction::Prediction),
            ],
        ],
    )]);
    assert!(workflow.open_custom("words"));
    assert_eq!(workflow.menu.chosen(), Some((0, 1)));
    assert!(workflow
        .menu_frame()
        .tiles
        .iter()
        .any(|tile| tile.selected && tile.text == "Back"));
    workflow.prediction_keyboard().unwrap().predictions(
        Some(crate::prediction::worker::Batch {
            token: 42,
            words: crate::prediction::slots(["water", "walk", "want"]),
        }),
        false,
    );
    workflow.sync_panel_predictions();
    assert_eq!(
        workflow.menu.frame_labels(),
        [vec!["water", "Back"], vec!["walk", "want"]]
    );
    workflow.handle(Action::Next);
    assert_eq!(workflow.menu.chosen(), Some((1, 0)));
    suggest_water(workflow.prediction_keyboard().unwrap());
    workflow.sync_panel_predictions();
    assert_eq!(workflow.menu.chosen(), Some((1, 0)));
    assert_eq!(workflow.handle(Action::Select), None);
    assert_eq!(workflow.menu.chosen(), Some((0, 0)));
    assert_eq!(workflow.menu.frame_labels()[1], ["", ""]);
    assert_eq!(
        workflow.handle(Action::Select),
        Some(Request::Prediction { token: 7, index: 0 })
    );
    assert!(workflow.menu_open());
    workflow.keyboard.predictions(None, false);
    assert!(workflow.keyboard.succeeded());
    workflow.sync_panel_predictions();
    workflow.keyboard.predictions(
        Some(crate::prediction::worker::Batch {
            token: 8,
            words: crate::prediction::slots(["please"]),
        }),
        false,
    );
    workflow.sync_panel_predictions();
    assert_eq!(workflow.menu.frame_labels()[0][0], "please");
    assert_eq!(
        workflow.handle(Action::Select),
        Some(Request::Prediction { token: 8, index: 0 })
    );
}

#[test]
fn a_single_prediction_row_cannot_swap_the_word_under_the_highlight() {
    let mut workflow = workflow_on(&Config::default(), SCREEN);
    workflow.set_panels(vec![board(
        "words",
        "Words",
        vec![
            vec![("Word", PanelAction::Prediction)],
            vec![("Back", PanelAction::Back)],
        ],
    )]);
    assert!(workflow.open_custom("words"));
    suggest_water(workflow.prediction_keyboard().unwrap());
    workflow.sync_panel_predictions();
    workflow.handle(Action::Next);
    assert!(workflow
        .menu_frame()
        .tiles
        .iter()
        .any(|tile| tile.selected && tile.text == "water"));
    workflow.prediction_keyboard().unwrap().predictions(
        Some(crate::prediction::worker::Batch {
            token: 8,
            words: crate::prediction::slots(["walk"]),
        }),
        false,
    );
    workflow.sync_panel_predictions();
    assert_eq!(workflow.menu.handle(Action::Select), None);
    assert_eq!(workflow.menu.handle(Action::Select), Some(Item::Custom(1)));
}

#[test]
fn panel_word_choice_uses_the_batch_and_slot_shown() {
    let mut workflow = workflow_on(&Config::default(), SCREEN);
    workflow.set_panels(vec![board(
        "words",
        "Words",
        vec![vec![
            ("First", PanelAction::Prediction),
            ("Back", PanelAction::Back),
            ("Second", PanelAction::Prediction),
        ]],
    )]);
    assert!(workflow.open_custom("words"));
    workflow.prediction_keyboard().unwrap().predictions(
        Some(crate::prediction::worker::Batch {
            token: 21,
            words: crate::prediction::slots(["walk", "water"]),
        }),
        false,
    );
    workflow.sync_panel_predictions();
    assert_eq!(
        workflow.selected(Item::Custom(2)),
        Some(Request::Prediction {
            token: 21,
            index: 1
        })
    );
    workflow.execution_failed("Prediction is unavailable.".into());
    assert!(workflow.prediction_panel_open());
    assert!(workflow.menu.suspended());
    assert_eq!(workflow.menu.frame_labels()[0], ["", "Back", ""]);
    assert_eq!(workflow.handle(Action::Select), None);
    assert!(!workflow.menu.suspended());
    assert!(workflow.prediction_panel_open());
}

fn suggest_water(keyboard: &mut crate::scan_keyboard::Keyboard) {
    keyboard.predictions(
        Some(crate::prediction::worker::Batch {
            token: 7,
            words: crate::prediction::slots(["water"]),
        }),
        false,
    );
}

#[test]
fn predictions_tile_opens_the_current_suggestions_only_from_the_keyboard() {
    let mut workflow = with_added_tiles(
        ExtraTarget::Keyboard,
        vec![extra("Words", PanelAction::Predictions, 1)],
    );
    open_keyboard_from_home(&mut workflow);
    workflow
        .keyboard
        .configure_predictions(true, crate::point_scan::PredictionPosition::Tile);
    suggest_water(&mut workflow.keyboard);
    let before = workflow.frame();
    for origin in [
        TileOrigin::Panel,
        TileOrigin::BuiltInMenu,
        TileOrigin::Added(ExtraTarget::Mouse),
    ] {
        assert_eq!(
            workflow.panel_action(PanelAction::Predictions, origin),
            None
        );
        assert_eq!(workflow.frame(), before);
    }
    assert_eq!(
        workflow.choose_key(crate::scan_keyboard::Key::Extra(0, 0)),
        None
    );
    assert!(workflow
        .frame()
        .tiles
        .iter()
        .any(|tile| tile.text == "water"));
}

#[test]
fn another_window_in_front_takes_the_suggestions_and_nothing_else() {
    let mut s = session(false);
    s.action(Action::OpenKeyboard);
    s.technique.execution_succeeded();
    let keyboard = &mut s.technique.keyboard;
    keyboard.modifiers[1] = crate::scan_keyboard::Modifier::Locked;
    keyboard.caps = true;
    suggest_water(keyboard);
    s.action(Action::Next);
    s.action(Action::Next);
    s.action(Action::Select);
    s.action(Action::Next);
    let selected = |s: &Session<Workflow>| {
        let tiles = s.frame().tiles;
        let selected: Vec<_> = tiles.into_iter().filter(|t| t.selected).collect();
        assert_eq!(selected.len(), 1);
        selected[0].text.clone()
    };
    let key = selected(&s);
    s.technique.typing_moved();
    assert!(s.technique.keyboard_open());
    assert_eq!(
        s.technique.keyboard.modifiers[1],
        crate::scan_keyboard::Modifier::Locked
    );
    assert!(s.technique.keyboard.caps);
    assert_eq!(selected(&s), key);
    assert!(!s.frame().tiles.iter().any(|t| t.text == "water"));
    // The keyboard follows its display without closing.
    let area = Rect {
        x: 1920.0,
        y: 0.0,
        width: 1280.0,
        height: 680.0,
    };
    let before = s.frame().tiles[0].rect;
    s.technique.set_keyboard_display(area, area, 1.0);
    assert!(s.technique.keyboard_open());
    assert_eq!(selected(&s), key);
    let after = s.frame().tiles[0].rect;
    assert_ne!(after, before);
    assert!(after.x >= area.x && after.y + after.height <= area.y + area.height);
}
#[test]
fn keyboard_opening_waits_for_cleanup_and_failure_stays_in_menu() {
    let mut s = session(false);
    let w = &mut s.technique;
    w.source = (120, 230);
    assert_eq!(w.selected(Item::Keyboard), Some(Request::OpenKeyboard));
    assert_eq!(w.phase(), Phase::Workflow(WorkflowPhase::KeyboardOpening));
    assert!(w.handle(Action::Select).is_none());
    w.execution_failed("Cleanup failed".into());
    assert_eq!(w.phase(), Phase::Workflow(WorkflowPhase::MenuSuspended));
    w.error = None;
    assert_eq!(w.selected(Item::Keyboard), Some(Request::OpenKeyboard));
    w.execution_succeeded();
    assert_eq!(w.phase(), Phase::Workflow(WorkflowPhase::Keyboard));
    w.keyboard.modifiers[0] = crate::scan_keyboard::Modifier::Locked;
    w.keyboard.caps = true;
    w.execution_failed("Do not expose provider details".into());
    assert_eq!(w.phase(), Phase::Workflow(WorkflowPhase::KeyboardSuspended));
    assert_eq!(
        w.keyboard.modifiers,
        [crate::scan_keyboard::Modifier::Off; 4]
    );
    w.reset();
    assert!(!w.keyboard.caps);
    assert!(w.frame().tiles.is_empty());
}
#[test]
fn typing_wait_survives_pause_hold_and_predictions_but_not_stop_or_config_reset() {
    let mut s = session(true);
    let config = Config {
        keyboard_wait_after_typing: true,
        block_interval_ms: 250,
        ..last_mode()
    };
    s.technique.apply_config(config.point(), false);
    s.action(Action::Select);
    s.technique.selected(Item::Keyboard);
    s.technique.execution_succeeded();
    // The saved choice also waits when the keyboard opens.
    assert_eq!(
        s.technique.phase(),
        Phase::Workflow(WorkflowPhase::KeyboardSuspended)
    );
    assert!(s.action(Action::Select).is_none());
    assert_eq!(
        s.technique.phase(),
        Phase::Workflow(WorkflowPhase::Keyboard)
    );
    assert!(s.action(Action::Select).is_none());
    assert!(matches!(
        s.action(Action::Select),
        Some(Request::Keyboard(_))
    ));
    s.technique.execution_succeeded();
    assert_eq!(
        s.technique.phase(),
        Phase::Workflow(WorkflowPhase::KeyboardSuspended)
    );
    let waiting = s.frame();
    s.action(Action::Pause);
    s.tick(250, false);
    s.action(Action::Pause);
    s.tick(250, true);
    s.tick(250, false);
    assert_eq!(s.frame(), waiting);
    assert!(s.action(Action::Select).is_none());
    assert_eq!(
        s.technique.phase(),
        Phase::Workflow(WorkflowPhase::Keyboard)
    );
    let resumed = s.frame();
    s.tick(249, false);
    assert_eq!(s.frame(), resumed);
    s.tick(1, false);
    assert_ne!(s.frame(), resumed);
    s.action(Action::Stop);
    assert!(!s.active());
    s.technique.execution_succeeded();
    assert_eq!(s.technique.phase(), Phase::default());
    s.technique.apply_config(config.point(), true);
    s.technique.selected(Item::Keyboard);
    s.technique.execution_succeeded();
    // Only the wait to start scanning the newly opened keyboard.
    assert_eq!(
        s.technique.phase(),
        Phase::Workflow(WorkflowPhase::KeyboardSuspended)
    );
    let frame = s.technique.frame();
    assert!(frame.label.is_none(), "the wait is not written out");
    assert!(frame.tiles.iter().all(|tile| !tile.selected));
}
fn keyboard_session(edge: crate::point_scan::MouseRepeatStopEdge) -> Session<Workflow> {
    let config = Config {
        automatic: false,
        mouse_repeat_stop_edge: edge,
        ..last_mode()
    };
    let screen = SCREEN;
    let mut s = Session::new(workflow_on(&config, screen), false);
    assert_eq!(s.action(Action::OpenKeyboard), Some(Request::OpenKeyboard));
    s.technique.execution_succeeded();
    assert_eq!(
        s.technique.phase(),
        Phase::Workflow(WorkflowPhase::Keyboard)
    );
    s.technique.set_key_repeat_settings(true, 250, 500);
    s
}
fn typed(request: Option<Request>, name: &'static str) -> bool {
    matches!(
        request,
        Some(Request::Keyboard(stroke))
            if stroke.key == crate::scan_keyboard::Key::Named(name)
    )
}
/// Chooses Backspace and lets the first press succeed.
fn repeating_backspace(edge: crate::point_scan::MouseRepeatStopEdge) -> Session<Workflow> {
    let mut s = keyboard_session(edge);
    let request = s
        .technique
        .choose_key(crate::scan_keyboard::Key::Named("Backspace"));
    assert!(typed(request, "Backspace"));
    // Nothing repeats until the first press has been typed.
    assert!(!s.technique.mouse_repeating());
    s.technique.execution_succeeded();
    assert!(s.technique.mouse_repeating());
    s
}
#[test]
fn chosen_navigation_keys_repeat_until_a_switch_stops_them() {
    use crate::point_scan::MouseRepeatStopEdge::{Press, Release};
    for edge in [Press, Release] {
        let mut s = repeating_backspace(edge);
        assert_eq!(
            s.technique.phase(),
            Phase::Workflow(WorkflowPhase::KeyboardRepeating)
        );
        assert_eq!(s.technique.mouse_repeat_stop_edge(), edge);
        let frame = s.frame();
        assert!(frame.tiles.iter().all(|tile| !tile.selected));
        assert!(frame.label.is_none());
        let repeating: Vec<_> = frame
            .tiles
            .iter()
            .filter(|tile| tile.text.ends_with("\nRepeating"))
            .collect();
        assert_eq!(repeating.len(), 1);
        assert_eq!(repeating[0].text, "\u{232B}\nRepeating");
        assert!(repeating[0].style.unwrap().active);

        s.tick(250, false);
        s.tick(249, false);
        assert!(s.take_selection().is_none());
        s.tick(1, false);
        assert!(typed(s.take_selection(), "Backspace"));
        s.technique.execution_succeeded();
        assert!(s.technique.mouse_repeating());
        s.tick(249, false);
        assert!(s.take_selection().is_none());
        s.tick(1, false);
        assert!(typed(s.take_selection(), "Backspace"));
        s.technique.execution_succeeded();

        assert!(s.technique.stop_mouse_repeat());
        assert!(s
            .frame()
            .tiles
            .iter()
            .all(|tile| !tile.text.ends_with("\nRepeating")));
        assert!(!s.technique.stop_mouse_repeat());
        assert_eq!(
            s.technique.phase(),
            Phase::Workflow(WorkflowPhase::Keyboard)
        );
        for _ in 0..4 {
            s.tick(250, false);
            assert!(s.take_selection().is_none());
        }
        assert!(!s.technique.mouse_repeating());
    }
}
#[test]
fn every_navigation_key_repeats_but_text_enter_and_other_keys_never_do() {
    use crate::scan_keyboard::Key;
    for name in [
        "ArrowUp",
        "ArrowDown",
        "ArrowLeft",
        "ArrowRight",
        "Tab",
        "Backspace",
        "Delete",
        "PageUp",
        "PageDown",
    ] {
        let mut s = keyboard_session(Default::default());
        if name != "Backspace" {
            s.technique
                .choose_key(Key::Page(crate::scan_keyboard::Page::Functions));
        }
        assert!(typed(s.technique.choose_key(Key::Named(name)), name));
        assert!(s
            .frame()
            .tiles
            .iter()
            .all(|tile| !tile.text.ends_with("\nRepeating")));
        s.technique.execution_succeeded();
        assert!(s.technique.mouse_repeating(), "{name}");
        let frame = s.frame();
        assert!(frame.label.is_none(), "{name}");
        assert!(frame.tiles.iter().all(|tile| !tile.selected), "{name}");
        let repeating: Vec<_> = frame
            .tiles
            .iter()
            .filter(|tile| tile.text.ends_with("\nRepeating"))
            .collect();
        assert_eq!(repeating.len(), 1, "{name}");
        assert!(repeating[0].style.unwrap().active, "{name}");
    }
    for key in [
        Key::Named("Enter"),
        Key::Named("Escape"),
        Key::Named("Home"),
        Key::Named("End"),
        Key::Named("F5"),
        Key::Character('a', 'A'),
        Key::Character(' ', ' '),
    ] {
        let mut s = keyboard_session(Default::default());
        assert!(matches!(
            s.technique.choose_key(key),
            Some(Request::Keyboard(_))
        ));
        s.technique.execution_succeeded();
        assert!(!s.technique.mouse_repeating(), "{key:?}");
        for _ in 0..8 {
            s.tick(250, false);
            assert!(s.take_selection().is_none(), "{key:?}");
        }
    }

    // Turned off, a navigation key is typed once as before.
    let mut s = keyboard_session(Default::default());
    s.technique.set_key_repeat_settings(false, 250, 500);
    assert!(typed(
        s.technique.choose_key(Key::Named("ArrowDown")),
        "ArrowDown"
    ));
    s.technique.execution_succeeded();
    assert!(!s.technique.mouse_repeating());
    for _ in 0..8 {
        s.tick(250, false);
        assert!(s.take_selection().is_none());
    }

    // A first press that fails never starts repeating.
    let mut s = keyboard_session(Default::default());
    s.technique.choose_key(Key::Named("Delete"));
    s.execution_failed("Input failed.".into());
    assert!(!s.technique.mouse_repeating());
    for _ in 0..8 {
        s.tick(250, false);
        assert!(s.take_selection().is_none());
    }
}
#[test]
fn shift_and_ctrl_repeat_with_the_key_but_window_shortcuts_never_do() {
    use crate::scan_keyboard::Key;
    let mut s = keyboard_session(Default::default());
    assert_eq!(s.technique.choose_key(Key::Modifier(0)), None);
    assert!(matches!(
        s.technique.choose_key(Key::Named("ArrowLeft")),
        Some(Request::Keyboard(stroke)) if stroke.modifiers == [true, false, false, false]
    ));
    s.technique.execution_succeeded();
    assert!(s.technique.mouse_repeating());
    assert!(s.frame().label.is_none());
    // The one-shot Shift goes with every repeated press.
    s.tick(250, false);
    s.tick(250, false);
    assert!(matches!(
        s.take_selection(),
        Some(Request::Keyboard(stroke)) if stroke.modifiers[0]
    ));

    for modifier in [2, 3] {
        let mut s = keyboard_session(Default::default());
        assert_eq!(s.technique.choose_key(Key::Modifier(modifier)), None);
        assert!(typed(
            s.technique.choose_key(Key::Named("ArrowRight")),
            "ArrowRight"
        ));
        s.technique.execution_succeeded();
        assert!(!s.technique.mouse_repeating(), "{modifier}");
    }
}
#[test]
fn a_key_repeat_ends_with_failure_settings_pause_window_and_scanning_changes() {
    for reason in [
        "failure", "off", "timing", "pause", "window", "select", "stop", "reset", "mouse", "config",
    ] {
        let mut s = repeating_backspace(Default::default());
        s.tick(250, false);
        s.tick(250, false);
        assert!(s.take_selection().is_some());
        s.technique.execution_succeeded();
        match reason {
            "failure" => s.execution_failed("Input failed.".into()),
            "off" => s.technique.set_key_repeat_settings(false, 250, 500),
            "timing" => s.technique.set_key_repeat_settings(true, 100, 500),
            "pause" => assert!(s.action(Action::Pause).is_none()),
            "window" => s.technique.typing_moved(),
            "select" => assert!(s.action(Action::Select).is_none()),
            "stop" => assert!(s.action(Action::Stop).is_none()),
            "reset" => s.reset(),
            "mouse" => assert!(s.action(Action::OpenMouse).is_some()),
            _ => s.technique.apply_config(last_mode().point(), true),
        }
        s.tick(250, false);
        assert!(!s.technique.mouse_repeating(), "{reason}");
        assert!(
            s.frame()
                .tiles
                .iter()
                .all(|tile| !tile.text.ends_with("\nRepeating")),
            "{reason}"
        );
        assert_ne!(
            s.technique.phase(),
            Phase::Workflow(WorkflowPhase::KeyboardRepeating),
            "{reason}"
        );
        for _ in 0..8 {
            s.tick(250, false);
            assert!(s.take_selection().is_none(), "{reason}");
        }
    }
    // The same settings arriving again leave the repeat running.
    let mut s = repeating_backspace(Default::default());
    s.technique.set_key_repeat_settings(true, 250, 500);
    assert!(s.technique.mouse_repeating());
}
fn open(s: &mut Session<Workflow>) {
    for _ in 0..3 {
        assert_eq!(s.action(Action::Select), None);
    }
    assert_eq!(s.technique.phase(), Phase::Workflow(WorkflowPhase::Menu));
}
#[test]
fn a_chosen_point_is_marked_by_a_crosshair_that_stays_on_screen() {
    let mut s = session(false);
    open(&mut s);
    s.technique.source = (-500, 400);
    let rect = |x, y, width, height| Rect {
        x,
        y,
        width,
        height,
    };
    // The menu draws no strips of its own, so these are the whole marker.
    assert_eq!(
        s.technique.frame().strips,
        vec![
            rect(-516.0, 399.0, 12.0, 2.0),
            rect(-496.0, 399.0, 12.0, 2.0),
            rect(-501.0, 384.0, 2.0, 12.0),
            rect(-501.0, 404.0, 2.0, 12.0),
        ]
    );
    // At the top-left corner only the arms pointing into the screen are
    // drawn, at full thickness along its edges.
    s.technique.source = (-1000, 20);
    assert_eq!(
        s.technique.frame().strips,
        vec![
            rect(-996.0, 20.0, 12.0, 2.0),
            rect(-1000.0, 24.0, 2.0, 12.0)
        ]
    );
    // Home marks no point.
    s.technique.selected(Item::Home);
    assert!(s.technique.frame().strips.is_empty());
}
fn choose(s: &mut Session<Workflow>, row: usize, column: usize) -> Option<Request> {
    for _ in 0..row {
        s.action(Action::Next);
    }
    s.action(Action::Select);
    for _ in 0..column {
        s.action(Action::Next);
    }
    s.action(Action::Select)
}
#[test]
fn closing_every_page_clears_nested_workflow_and_waits_for_a_new_select() {
    for automatic in [false, true] {
        for kind in crate::scan_menu::ALL_MENU_KINDS {
            let mut s = session(automatic);
            open(&mut s);
            s.technique.selected(Item::Group(Kind::Mouse));
            s.technique.selected(Item::Group(Kind::Browser));
            s.technique.open(kind);
            s.technique.destination = (40, 50);
            s.technique.elapsed = 123;
            s.technique.pending = Some(default_click((10, 20)));
            let keys: Vec<_> = s
                .frame()
                .tiles
                .into_iter()
                .filter(|tile| {
                    tile.style.is_some_and(|style| {
                        !matches!(
                            style.role,
                            crate::scanning::TileRole::Panel
                                | crate::scanning::TileRole::MenuBar
                                | crate::scanning::TileRole::Title
                        )
                    })
                })
                .collect();
            let first = keys.first().expect("menu actions");
            let rows = keys
                .iter()
                .filter(|tile| tile.rect.x == first.rect.x)
                .count();
            // The power confirmation pages and Move window keep Close menu in
            // the third column.
            let close = if matches!(kind, Kind::ShutDown | Kind::Restart | Kind::MoveWindow) {
                2
            } else {
                1
            };
            assert_eq!(choose(&mut s, rows - 1, close), None, "{kind:?}");
            assert!(!s.active());
            assert!(s.technique.stage == Stage::Idle);
            assert!(s.technique.parent_menu.is_empty());
            assert!(s.technique.pending.is_none());
            assert_eq!(s.technique.source, (0, 0));
            assert_eq!(s.technique.destination, (0, 0));
            assert_eq!(s.technique.elapsed, 0);
            assert!(s.frame().tiles.is_empty());
            s.tick(5000, false);
            assert_eq!(s.take_selection(), None);
            assert!(!s.active());
            assert_eq!(s.action(Action::Select), None);
            assert!(s.active());
            assert!(s.technique.stage == Stage::Point);
        }
    }
}
fn auto_session(
    mode: crate::point_scan::Mode,
    automatic: bool,
) -> crate::scanning::Session<Workflow> {
    let config = crate::point_scan::Config {
        mode,
        automatic,
        auto_select_enabled: true,
        ..last_mode()
    };
    let workflow = workflow_on(
        &config,
        Rect {
            x: -1000.0,
            y: -100.0,
            width: 800.0,
            height: 600.0,
        },
    );
    let mut session = crate::scanning::Session::new(workflow, automatic);
    let presses = if mode == crate::point_scan::Mode::Grid {
        5
    } else {
        3
    };
    for _ in 0..presses {
        assert_eq!(session.action(Action::Select), None);
    }
    assert!(session.technique.auto_selecting());
    session
}
fn advance_auto(session: &mut crate::scanning::Session<Workflow>, duration: u64, held: bool) {
    for _ in 0..duration / 100 {
        session.tick(100, held);
    }
    session.tick(duration % 100, held);
}
#[test]
fn auto_click_runs_once_in_every_scan_mode_and_then_waits() {
    for mode in [crate::point_scan::Mode::Line, crate::point_scan::Mode::Grid] {
        for automatic in [false, true] {
            let mut session = auto_session(mode, automatic);
            let target = session.technique.source;
            advance_auto(&mut session, 999, false);
            assert_eq!(session.take_selection(), None);
            assert_eq!(session.frame().countdown.as_ref().unwrap().point, target);
            session.tick(1, false);
            assert_eq!(session.take_selection(), Some(default_click(target)));
            assert!(!session.active());
            advance_auto(&mut session, 2000, false);
            assert_eq!(session.take_selection(), None);
            assert!(session.frame().countdown.is_none());
        }
    }
}
#[test]
fn short_hide_press_with_a_keyboard_hold_cancels_the_countdown() {
    let mut session = auto_session(crate::point_scan::Mode::Line, false);
    let mut settings = crate::switches::Settings::migrate(&Config::default());
    let binding = &mut settings.bindings[1];
    binding.press_action = Action::HidePanel;
    binding.hold_actions = vec![Action::OpenKeyboard];
    let mut gestures = crate::switch_gestures::Gestures::default();
    let id = &settings.bindings[1].id;
    gestures.pressed_for_scan(id, 0, &settings, session.technique.auto_selecting());
    let action = gestures.released(id, 100).unwrap();
    assert_eq!(action, Action::HidePanel);
    assert_eq!(session.action(action), None);
    assert!(session.technique.menu_open());
    advance_auto(&mut session, 2000, false);
    assert_eq!(session.take_selection(), None);
}

#[test]
fn held_switch_and_pause_freeze_countdown_and_menu_consumes_selection() {
    let mut session = auto_session(crate::point_scan::Mode::Line, false);
    advance_auto(&mut session, 900, false);
    advance_auto(&mut session, 2000, true);
    assert_eq!(session.frame().countdown.unwrap().permille, 900);
    session.action(Action::Pause);
    advance_auto(&mut session, 2000, false);
    assert_eq!(session.frame().countdown.unwrap().permille, 900);
    session.action(Action::Pause);
    assert_eq!(session.action(Action::Select), None);
    assert_eq!(
        session.technique.phase(),
        Phase::Workflow(WorkflowPhase::Menu)
    );
    advance_auto(&mut session, 2000, false);
    assert_eq!(session.take_selection(), None);
    assert!(!session.frame().tiles.is_empty());
}
#[test]
fn pause_resumes_remaining_time_and_reset_discards_even_pending_click() {
    let mut session = auto_session(crate::point_scan::Mode::Line, true);
    advance_auto(&mut session, 900, false);
    session.action(Action::Pause);
    advance_auto(&mut session, 500, false);
    session.action(Action::Pause);
    advance_auto(&mut session, 99, false);
    assert_eq!(session.take_selection(), None);
    session.tick(1, false);
    session.reset();
    assert_eq!(session.take_selection(), None);
    for action in [Action::Cancel, Action::Stop] {
        let mut session = auto_session(crate::point_scan::Mode::Line, false);
        session.action(action);
        advance_auto(&mut session, 2000, false);
        assert_eq!(session.take_selection(), None);
    }
}
#[test]
fn config_changes_cancel_countdown_and_auto_click_errors_offer_menu_return() {
    let mut session = auto_session(crate::point_scan::Mode::Line, false);
    let config = session.technique.point.config.clone();
    session.technique.apply_config(config, false);
    advance_auto(&mut session, 2000, false);
    assert_eq!(session.take_selection(), None);
    let mut session = auto_session(crate::point_scan::Mode::Line, false);
    advance_auto(&mut session, 1000, false);
    assert!(session.take_selection().is_some());
    session.execution_failed("Cleanup failed".into());
    let frame = session.frame();
    assert!(frame.label.unwrap().text.starts_with("Cleanup failed"));
    assert_eq!(session.action(Action::Select), None);
    assert_eq!(
        session.technique.phase(),
        Phase::Workflow(WorkflowPhase::Menu)
    );
    assert_eq!(session.take_selection(), None);
}
#[test]
fn auto_selection_excludes_drag_destinations() {
    let mut session = auto_session(crate::point_scan::Mode::Line, false);
    session.action(Action::Select);
    session.technique.selected(Item::Drag);
    session.action(Action::Select);
    session.action(Action::Select);
    assert_eq!(
        session.technique.phase(),
        Phase::Workflow(WorkflowPhase::DragConfirmation)
    );
    assert!(session.frame().countdown.is_none());
}
#[test]
fn countdown_artwork_has_transparent_center_and_growing_colour() {
    let mut countdown = crate::scanning::Countdown {
        point: (-200, 50),
        scale: 2.0,
        permille: 100,
        color: crate::scanning::ScannerColor::Green,
    };
    let early = countdown.bitmap(2.0).unwrap();
    countdown.permille = 900;
    let late = countdown.bitmap(2.0).unwrap();
    assert_eq!(late.pixel(128, 128).unwrap().alpha(), 0);
    let alpha = |p: &tiny_skia::Pixmap| p.pixels().iter().map(|p| p.alpha() as u64).sum::<u64>();
    assert!(alpha(&late) > alpha(&early));
    let rect = countdown.rect();
    assert_eq!(rect.x + rect.width / 2.0, -200.0);
    assert_eq!(rect.y + rect.height / 2.0, 50.0);
}

#[test]
fn nested_back_restores_parent_and_pause_resumes_without_selection() {
    let mut w = workflow_on(&last_mode(), SCREEN);
    w.source = (120, 80);
    w.stage = Stage::Menu;
    w.selected(Item::Group(Kind::Mouse));
    w.selected(Item::Group(Kind::Browser));
    w.selected(Item::Group(Kind::Tabs));
    assert_eq!(w.parent_menu.len(), 3);
    w.selected(Item::Back);
    assert_eq!(w.menu.kind, Kind::Browser);
    w.selected(Item::Back);
    assert_eq!(w.menu.kind, Kind::Mouse);
    w.selected(Item::Pause);
    let frame = w.frame();
    w.advance(5000);
    assert_eq!(w.frame(), frame);
    assert!(w.handle(Action::Select).is_none());
    assert!(!w.menu.suspended());
    assert_eq!(w.source, (120, 80));
}
#[test]
fn menu_errors_stay_clear_of_the_panel_inside_the_work_area() {
    use crate::{scan_panel::Dock, scan_preferences::PanelSize};
    let message = "Release modifiers and end switch forwarding before selecting an action.";
    let display = |x: f64, y: f64, width: f64, height: f64, scale: f64| {
        (
            Rect {
                x,
                y,
                width: width * scale,
                height: height * scale,
            },
            scale,
        )
    };
    let mut moved = 0;
    for (screen, scale) in [
        display(-1920.0, -200.0, 1280.0, 720.0, 1.5),
        display(0.0, 0.0, 1280.0, 720.0, 1.0),
        display(0.0, 0.0, 1280.0, 720.0, 2.0),
        display(0.0, 0.0, 1366.0, 768.0, 1.0),
        display(0.0, 0.0, 1920.0, 1080.0, 1.0),
    ] {
        // A taskbar along the bottom.
        let area = Rect {
            height: screen.height - 48.0 * scale,
            ..screen
        };
        for size in [PanelSize::Small, PanelSize::Medium, PanelSize::Large] {
            for dock in crate::scan_panel::position_rows(|dock| dock, Dock::default())[..3]
                .iter()
                .flatten()
                .copied()
            {
                for pointer in [false, true] {
                    let mut config = Config {
                        panel_avoids_pointer: true,
                        ..last_mode()
                    };
                    config.scan_preferences.panel_size = size;
                    let mut w = Workflow::new(config.point(), screen, scale).unwrap();
                    w.set_keyboard_area(area);
                    w.set_dock(dock);
                    w.stage = Stage::Menu;
                    w.execution_failed(message.into());
                    let docked = w.frame().tiles[0].rect;
                    if pointer {
                        // Over the docked panel, which then moves out of the way.
                        w.set_pointer(Some((docked.x + 1.0, docked.y + docked.height / 2.0)));
                        if w.moved.is_some() {
                            moved += 1;
                            assert_ne!(w.frame().tiles[0].rect, docked);
                        }
                    }
                    let frame = w.frame();
                    let panel = frame.tiles[0].rect;
                    let label = frame.label.unwrap();
                    let rect = label.rect;
                    let case = format!("{screen:?} {size:?} {dock:?} pointer {pointer}");
                    assert!(
                        rect.y >= area.y - 0.001
                            && rect.y + rect.height <= area.y + area.height + 0.001,
                        "{case}"
                    );
                    assert!(
                        rect.x >= area.x - 0.001
                            && rect.x + rect.width <= area.x + area.width + 0.001,
                        "{case}"
                    );
                    // Every one of these displays has room beside or around the panel.
                    let apart = rect.y + rect.height <= panel.y + 0.001
                        || rect.y >= panel.y + panel.height - 0.001
                        || rect.x + rect.width <= panel.x + 0.001
                        || rect.x >= panel.x + panel.width - 0.001;
                    assert!(apart, "{case}: {rect:?} over {panel:?}");
                    assert!(rect.width >= 240.0 * scale - 0.001, "{case}");
                    assert_eq!(label.hud.unwrap().screen, screen);
                }
            }
        }
    }
    assert!(moved > 0, "some panels moved away from the pointer");
    // An empty message still says what happened.
    let mut w = workflow_on(&last_mode(), SCREEN);
    w.stage = Stage::Menu;
    w.execution_failed(String::new());
    assert_eq!(
        w.frame().label.unwrap().text,
        "Action failed.\nSelect to return"
    );
}
#[test]
fn command_failure_preserves_point_and_requires_acknowledgement() {
    let mut w = workflow_on(&last_mode(), SCREEN);
    w.source = (120, 80);
    w.stage = Stage::Menu;
    assert!(matches!(
        w.selected(Item::Command(crate::scan_menu::Command::Copy)),
        Some(Request::Command { .. })
    ));
    w.point.config.menu_scan.panel_size = crate::scan_preferences::PanelSize::Small;
    // The longest messages an action can fail with.
    for message in [
        "Release modifiers and end switch forwarding before selecting an action.",
        crate::switch_runtime::KEYBOARD_ENTRY_MESSAGE,
    ] {
        for dock in [
            crate::scan_panel::Dock { column: 1, row: 0 },
            crate::scan_panel::Dock::default(),
        ] {
            w.set_dock(dock);
            w.stage = Stage::Menu;
            w.execution_failed(message.into());
            // The message is shown clear of the panel, which has no status line.
            let frame = w.frame();
            assert!(frame.tiles.iter().all(|tile| !tile.selected));
            let label = frame.label.unwrap();
            assert_eq!(label.text, format!("{message}\nSelect to return"));
            assert!(label.hud.is_some());
            let panel = frame.tiles[0].rect;
            assert!(
                label.rect.y + label.rect.height <= panel.y
                    || label.rect.y >= panel.y + panel.height,
                "{dock:?}"
            );
            assert!(label.rect.y >= 0.0 && label.rect.y + label.rect.height <= 720.0);
            assert!(w.handle(Action::Select).is_none());
            assert!(w.frame().label.is_none());
        }
    }
    assert_eq!(w.selected(Item::LeftClick), Some(default_click((120, 80))));
}
#[test]
fn scanner_colour_follows_action_scroll_and_drag_menus() {
    use crate::scanning::ScannerColor::*;
    for color in [Red, Green, Blue, Yellow] {
        let mut s = session(false);
        s.technique.point.config.scanner_color = color;
        s.technique.point.config.scan.color = color;
        s.technique.point.config.menu_scan.color = color;
        s.technique.point.config.keyboard_scan.color = color;
        open(&mut s);
        for kind in [Kind::Actions, Kind::Scroll, Kind::ConfirmDrag] {
            s.technique.open(kind);
            let frame = s.frame();
            assert_eq!(frame.color, color);
            assert!(!frame.tiles.is_empty());
            assert!(frame.tiles.iter().all(|tile| tile.color == color));
        }
    }
}
#[test]
fn point_selection_never_clicks_and_menu_clicks_complete_once() {
    for (column, right, count) in [(0, false, 1), (1, true, 1), (2, false, 2)] {
        let mut s = session(false);
        open(&mut s);
        // The background, the title and Settings, and eleven actions.
        assert_eq!(s.frame().tiles.len(), 14);
        assert_eq!(
            choose(&mut s, 0, column),
            Some(Request::Click {
                point: (-1000, 20),
                right,
                count
            })
        );
        assert!(!s.active());
        assert!(s.frame().tiles.is_empty());
        assert_eq!(s.take_selection(), None);
    }
}
#[test]
fn scrolling_retains_direction_and_back_restarts_the_action_menu() {
    let mut s = session(false);
    open(&mut s);
    choose(&mut s, 1, 0);
    assert_eq!(
        choose(&mut s, 0, 1),
        Some(Request::Scroll {
            point: (-1000, 20),
            dx: 0,
            dy: -3
        })
    );
    assert_eq!(
        s.action(Action::Select),
        Some(Request::Scroll {
            point: (-1000, 20),
            dx: 0,
            dy: -3
        })
    );
    s.action(Action::Next);
    s.action(Action::Select);
    s.action(Action::Next);
    s.action(Action::Next);
    assert_eq!(s.action(Action::Select), None);
    assert_eq!(s.action(Action::Select), None);
    assert_eq!(s.technique.menu.kind, Kind::Actions);
    // Back scans Actions from the top again, so Scroll takes the same
    // moves as the first time rather than continuing from the old row.
    assert_eq!(choose(&mut s, 1, 0), None);
    assert_eq!(s.technique.menu.kind, Kind::Scroll);
}
#[test]
fn drag_waits_for_confirmation_and_ticks_in_manual_mode() {
    let mut s = session(false);
    open(&mut s);
    assert_eq!(choose(&mut s, 1, 1), None);
    assert_eq!(
        s.technique.phase(),
        Phase::Workflow(WorkflowPhase::DragDestination)
    );
    s.action(Action::Next);
    s.action(Action::Select);
    s.action(Action::Next);
    s.action(Action::Select);
    assert_eq!(s.take_selection(), None);
    assert_eq!(choose(&mut s, 0, 0), Some(Request::DragStart((-1000, 20))));
    assert_eq!(s.action(Action::Select), None);
    s.tick(150, true);
    assert!(matches!(s.take_selection(), Some(Request::DragMove(_))));
    s.tick(150, false);
    assert!(matches!(s.take_selection(), Some(Request::DragEnd(_))));
    assert!(!s.active());
    assert!(s.frame().strips.is_empty());
}
#[test]
fn cancellation_discards_pending_drag_output() {
    let mut s = session(false);
    open(&mut s);
    choose(&mut s, 1, 1);
    s.action(Action::Select);
    s.action(Action::Select);
    choose(&mut s, 0, 0);
    s.tick(33, false);
    s.action(Action::Cancel);
    assert_eq!(s.take_selection(), None);
    assert!(!s.active());
    assert!(s.frame().tiles.is_empty());
    assert!(s.frame().label.is_none());
}
#[test]
fn automatic_menu_pauses_preserving_target_and_select_only_resumes() {
    let mut s = session(true);
    open(&mut s);
    for _ in 0..12 {
        s.tick(250, false);
        s.take_selection();
    }
    assert_eq!(
        s.technique.phase(),
        Phase::Workflow(WorkflowPhase::MenuSuspended)
    );
    assert!(!s.frame().tiles.is_empty());
    assert_eq!(s.action(Action::Select), None);
    assert_eq!(s.technique.phase(), Phase::Workflow(WorkflowPhase::Menu));
    assert_eq!(choose(&mut s, 0, 0), Some(default_click((-1000, 20))));
}
#[test]
fn existing_phase_strings_are_preserved() {
    assert_eq!(
        serde_json::to_value(Phase::Point(crate::point_scan::Phase::RowEscape)).unwrap(),
        "rowEscape"
    );
    assert_eq!(
        serde_json::to_value(Phase::Workflow(WorkflowPhase::MenuSuspended)).unwrap(),
        "menuSuspended"
    );
}
#[test]
fn confirmed_drag_clears_pause_and_cannot_be_paused_with_button_held() {
    let mut s = session(true);
    open(&mut s);
    choose(&mut s, 1, 1);
    s.action(Action::Select);
    s.action(Action::Select);
    s.action(Action::Pause);
    assert!(s.paused());
    assert!(matches!(choose(&mut s, 0, 0), Some(Request::DragStart(_))));
    assert!(!s.paused());
    s.action(Action::Pause);
    assert!(!s.paused());
    s.tick(250, false);
    s.take_selection();
    s.tick(50, false);
    assert!(matches!(s.take_selection(), Some(Request::DragEnd(_))));
}
#[test]
fn point_reselection_cancel_and_drag_confirmation_back_paths() {
    let mut s = session(false);
    open(&mut s);
    assert_eq!(choose(&mut s, 3, 0), None);
    assert_eq!(
        s.technique.phase(),
        Phase::Point(crate::point_scan::Phase::X)
    );
    s.action(Action::Select);
    s.action(Action::Select);
    assert_eq!(choose(&mut s, 3, 1), None);
    assert!(!s.active());
    open(&mut s);
    choose(&mut s, 1, 1);
    s.action(Action::Select);
    s.action(Action::Select);
    assert_eq!(choose(&mut s, 0, 1), None);
    assert_eq!(
        s.technique.phase(),
        Phase::Workflow(WorkflowPhase::DragDestination)
    );
    s.action(Action::Select);
    s.action(Action::Select);
    assert_eq!(choose(&mut s, 1, 0), None);
    assert_eq!(s.technique.menu.kind, Kind::Actions);
    assert_eq!(s.take_selection(), None);
}
#[test]
fn session_uses_each_areas_automatic_setting_without_ignoring_pause_or_hold() {
    use crate::scan_preferences::Area;
    let mut config = crate::point_scan::Config {
        automatic: false,
        ..last_mode()
    };
    config.scan_preferences.menu.automatic = Some(true);
    config.scan_preferences.menu.interval_ms = Some(250);
    config.scan_preferences.keyboard.automatic = Some(false);
    let mut s = session(false);
    s.technique.apply_config(config.point(), false);
    s.action(Action::Select);
    let initial = s.frame();
    s.tick(250, false);
    assert_eq!(s.frame(), initial);
    s.action(Action::Select);
    s.action(Action::Select);
    let menu = s.frame();
    s.tick(250, true);
    assert_eq!(s.frame(), menu);
    s.action(Action::Pause);
    s.tick(250, false);
    assert_eq!(s.frame(), menu);
    s.action(Action::Pause);
    s.tick(250, false);
    assert_ne!(s.frame(), menu);
    assert!(config.resolved(Area::Menu).automatic);
    s.technique.stage = Stage::Keyboard;
    let keyboard = s.frame();
    s.tick(250, false);
    assert_eq!(s.frame(), keyboard);
}

#[test]
fn home_follows_the_built_in_colours_setting_while_it_is_open() {
    let mut s = home_session();
    s.action(Action::Select);
    assert_eq!(s.technique.menu.kind, Kind::Home);
    let keyboard_tile = |s: &Session<Workflow>| {
        let frame = s.technique.frame();
        let tile = frame
            .tiles
            .iter()
            .find(|tile| tile.text == "Keyboard")
            .unwrap()
            .clone();
        (tile.style.unwrap().role, frame.tiles[0].band)
    };
    let blue = crate::scanning::TileRole::Tinted(crate::panel_theme::TileColor::Blue);
    assert_eq!(keyboard_tile(&s), (blue, None));
    // Turned off while Home is open: its tiles go plain at once, and Home
    // scans again from the top, as it does after a save.
    let selected = |s: &Session<Workflow>| {
        s.technique
            .frame()
            .tiles
            .iter()
            .filter(|t| t.selected)
            .map(|t| t.text.clone())
            .collect::<Vec<_>>()
    };
    let first = selected(&s);
    s.action(Action::Next);
    assert_ne!(selected(&s), first);
    let mut point = s.technique.point.config.clone();
    for options in [
        &mut point.menu_scan,
        &mut point.keyboard_scan,
        &mut point.mouse_scan,
        &mut point.scan,
    ] {
        options.panel_colors = false;
    }
    s.technique.apply_config(point.clone(), false);
    assert_eq!(s.technique.menu.kind, Kind::Home);
    assert_ne!(keyboard_tile(&s).0, blue);
    assert_eq!(selected(&s), first);
    // And back on.
    for options in [&mut point.menu_scan, &mut point.scan] {
        options.panel_colors = true;
    }
    s.technique.apply_config(point, false);
    assert_eq!(keyboard_tile(&s).0, blue);
}

#[test]
fn a_repeating_move_or_scroll_marks_its_key_until_it_stops() {
    use crate::scan_mouse::Key;
    let marked = |workflow: &Workflow| -> Vec<(String, bool)> {
        workflow
            .frame()
            .tiles
            .iter()
            .filter(|tile| tile.text.ends_with("\nMoving") || tile.text.ends_with("\nScrolling"))
            .map(|tile| {
                (
                    tile.text.clone(),
                    tile.style.is_some_and(|style| style.active),
                )
            })
            .collect()
    };
    for blocks in [false, true] {
        for (key, text) in [
            (Key::Move(1, -1), "↗\nMoving"),
            (Key::Move(0, 1), "↓\nMoving"),
            (Key::Scroll(1), "Scroll up\nScrolling"),
            (Key::Scroll(-1), "Scroll down\nScrolling"),
        ] {
            let mut workflow = session(false).technique;
            workflow.open_mouse(true);
            workflow.set_mouse_settings(100, 1000, 250, 120, true);
            workflow.mouse.blocks = blocks;
            assert!(marked(&workflow).is_empty());
            workflow.mouse_key(key);
            assert!(workflow.mouse_repeating(), "{text}");
            let frame = workflow.frame();
            assert!(frame.tiles.iter().all(|tile| !tile.selected), "{text}");
            assert!(frame.label.is_none(), "{text}");
            assert_eq!(marked(&workflow), [(text.to_owned(), true)]);
            assert!(workflow.stop_mouse_repeat());
            assert!(marked(&workflow).is_empty(), "{text}");
        }
    }
    // Without repeat, a single step marks nothing.
    let mut workflow = session(false).technique;
    workflow.open_mouse(true);
    workflow.set_mouse_settings(100, 1000, 250, 120, false);
    workflow.mouse_key(Key::Move(1, 0));
    assert!(marked(&workflow).is_empty());
}

#[test]
fn a_panel_with_no_way_out_gets_a_back_tile_while_scanning() {
    let text = || PanelAction::Text {
        text: "Hello".into(),
    };
    let mut session = Session::new(workflow_on(&last_mode(), SCREEN), true);
    session.technique.set_panels(vec![
        board(
            "a",
            "A",
            vec![vec![
                ("B", PanelAction::OpenCustomPanel { id: "b".into() }),
                ("Back", PanelAction::Back),
            ]],
        ),
        board("b", "B", vec![vec![("Hello", text())]]),
        board(
            "closes",
            "Closes",
            vec![vec![("Hello", text()), ("Close", PanelAction::Close)]],
        ),
        board(
            "home",
            "Home tile",
            vec![vec![
                ("Hello", text()),
                (
                    "Home",
                    PanelAction::OpenPanel {
                        panel: BuiltInPanel::Menu(Kind::Home),
                    },
                ),
            ]],
        ),
    ]);
    // Panel B, opened from panel A, only types text: Back is added below it.
    session.action(Action::OpenCustomPanel("a".into()));
    session.technique.selected(Item::Custom(0));
    assert_eq!(session.technique.menu.custom_id.as_deref(), Some("b"));
    assert_eq!(
        session.technique.menu.frame_labels(),
        vec![vec!["Hello".to_string()], vec!["Back".to_string()]]
    );
    assert_eq!(
        session.technique.selected(Item::Custom(0)),
        Some(Request::Text("Hello".into()))
    );
    session.technique.execution_succeeded();
    assert_eq!(session.technique.menu.custom_id.as_deref(), Some("b"));
    assert_eq!(session.technique.selected(Item::Custom(1)), None);
    assert_eq!(session.technique.menu.custom_id.as_deref(), Some("a"));
    // Opened by a switch, its Back leads Home.
    session.action(Action::OpenCustomPanel("b".into()));
    assert_eq!(session.technique.selected(Item::Custom(1)), None);
    assert!(session.technique.home_open());
    // Panels that already have Close or Home are scanned as saved.
    for (id, last) in [("closes", "Close"), ("home", "Home")] {
        session.action(Action::OpenCustomPanel(id.into()));
        assert_eq!(
            session.technique.menu.frame_labels(),
            vec![vec!["Hello".to_string(), last.to_string()]],
            "{id}"
        );
    }
}

mod navigation;

// Choosing tiles by touch.

fn touch_config() -> Config {
    let mut config = Config {
        block_interval_ms: 250,
        ..Config::default()
    };
    config.scan_preferences.touch_panels = true;
    config.scan_preferences.start_from = crate::scan_preferences::StartFrom::Beginning;
    config
}
fn touch_session(config: &Config, panels: Vec<CustomPanel>) -> Session<Workflow> {
    let mut session = Session::new(workflow_on(config, LEFT_SCREEN), config.automatic);
    session.technique.set_panels(panels);
    session
}
fn middle(rect: Rect) -> (f64, f64) {
    (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0)
}
/// The tile with exactly this label, which the panel's name never has here.
fn tile_at(s: &Session<Workflow>, text: &str) -> (f64, f64) {
    let tile = s
        .frame()
        .tiles
        .into_iter()
        .find(|tile| tile.text == text && !matches!(tile.style, Some(style) if style.role == crate::scanning::TileRole::Title))
        .unwrap_or_else(|| panic!("no tile {text}"));
    middle(tile.rect)
}
fn touch_tile(s: &mut Session<Workflow>, text: &str) -> Option<Request> {
    let at = tile_at(s, text);
    s.touch(at)
}
fn highlighted(s: &Session<Workflow>) -> Vec<String> {
    s.frame()
        .tiles
        .into_iter()
        .filter(|tile| tile.selected)
        .map(|tile| tile.text)
        .collect()
}
/// A panel of keys, a click, a scroll and links, opened from Home.
fn touch_board(config: &Config) -> Session<Workflow> {
    let key = |label, keys: &[&str], repeat| {
        (
            label,
            PanelAction::Key {
                keys: keys.iter().map(|key| (*key).into()).collect(),
                repeat,
                hold: false,
            },
        )
    };
    let mut s = touch_session(
        config,
        vec![
            board(
                "first",
                "First",
                vec![
                    vec![
                        key("Save", &["Ctrl", "S"], false),
                        (
                            "Click",
                            PanelAction::Click {
                                button: MouseButton::Left,
                                count: 2,
                            },
                        ),
                        (
                            "Up",
                            PanelAction::Scroll {
                                direction: ScrollDirection::Up,
                            },
                        ),
                    ],
                    vec![
                        key("Tab", &["Tab"], true),
                        (
                            "Second",
                            PanelAction::OpenCustomPanel {
                                id: "second".into(),
                            },
                        ),
                        (
                            "Shift click",
                            PanelAction::Command {
                                command: crate::scan_menu::Command::ShiftClick,
                            },
                        ),
                    ],
                    vec![(
                        "Both",
                        PanelAction::Sequence {
                            steps: vec![
                                PanelAction::Text { text: "hi".into() },
                                PanelAction::Click {
                                    button: MouseButton::Right,
                                    count: 1,
                                },
                            ],
                        },
                    )],
                ],
            ),
            board("second", "Second", vec![vec![("Back", PanelAction::Back)]]),
        ],
    );
    s.technique.set_key_repeat_settings(true, 250, 500);
    s.action(Action::Select);
    assert_eq!(touch_tile(&mut s, "My panels"), None);
    assert_eq!(touch_tile(&mut s, "First"), None);
    assert_eq!(s.technique.menu.custom_id.as_deref(), Some("first"));
    s
}

#[test]
fn a_touch_chooses_a_tile_wherever_the_highlight_is_in_every_pattern() {
    use crate::scan_preferences::Pattern;
    for (pattern, row_groups) in [
        (Pattern::Grouped, false),
        (Pattern::Grouped, true),
        (Pattern::Linear, false),
    ] {
        let mut config = touch_config();
        config.scan_preferences.pattern = pattern;
        config.scan_preferences.row_groups = row_groups;
        let mut s = touch_session(&config, vec![]);
        // A touch never starts a scan.
        assert_eq!(s.touch((-500.0, 400.0)), None);
        assert!(!s.active());
        s.action(Action::Select);
        assert_eq!(s.frame().clicks, crate::scanning::ClickArea::Panel);
        // The highlight is on another row.
        s.action(Action::Next);
        assert!(!highlighted(&s).contains(&"Keyboard".to_owned()));
        assert_eq!(
            touch_tile(&mut s, "Keyboard"),
            Some(Request::OpenKeyboard),
            "{pattern:?} {row_groups}"
        );
        s.technique.execution_succeeded();
        // The keyboard takes touches too, in one touch, with the scan on its rows.
        assert_eq!(s.frame().clicks, crate::scanning::ClickArea::Panel);
        for letter in ['m', 'q'] {
            let request = touch_tile(&mut s, &letter.to_string());
            assert!(
                matches!(&request, Some(Request::Keyboard(stroke)) if stroke.character() == Some(letter)),
                "{pattern:?} {row_groups} {letter}: {request:?}"
            );
            s.technique.execution_succeeded();
        }
    }
}

#[test]
fn without_the_setting_a_touch_does_nothing_and_only_settings_takes_clicks() {
    let mut config = touch_config();
    config.scan_preferences.touch_panels = false;
    let mut s = touch_session(&config, vec![]);
    s.action(Action::Select);
    let before = s.frame();
    assert_eq!(before.clicks, crate::scanning::ClickArea::MenuBar);
    assert_eq!(touch_tile(&mut s, "Keyboard"), None);
    assert_eq!(s.frame(), before);
    let panel = before.tiles[0].rect;
    let bar = crate::scan_panel::menu_bar(&before).unwrap();
    assert!(s.technique.takes_clicks_at((bar.x + 1.0, bar.y + 1.0)));
    assert!(!s
        .technique
        .takes_clicks_at((panel.x + 1.0, panel.y + panel.height - 1.0)));
    assert!(!s.technique.takes_clicks_at(tile_at(&s, "Keyboard")));
}

#[test]
fn a_touch_that_misses_every_tile_chooses_nothing_and_moves_nothing() {
    let mut s = touch_board(&touch_config());
    s.action(Action::Next);
    let before = s.frame();
    let panel = before.tiles[0].rect;
    let save = tile_rect(&before, "Save");
    let click = tile_rect(&before, "Click");
    let misses = [
        // The background below the keys, the panel's name and Settings.
        (panel.x + 1.0, panel.y + panel.height - 1.0),
        (before.tiles[1].rect.x + 1.0, before.tiles[1].rect.y + 1.0),
        middle(before.tiles[2].rect),
        // The gap between two keys, and a key's right and bottom edges.
        ((save.x + save.width + click.x) / 2.0, save.y + 1.0),
        (save.x + save.width, save.y + 1.0),
        (save.x + 1.0, save.y + save.height),
        // Off the panel, on this display and on another.
        (panel.x - 2.0, panel.y + 1.0),
        (500.0, 500.0),
    ];
    for miss in misses {
        assert_eq!(s.touch(miss), None, "{miss:?}");
        assert_eq!(s.frame(), before, "{miss:?}");
    }
    // The whole panel takes the click all the same, so none of those that
    // landed on it reaches the window behind.
    for (index, inside) in misses[..6].iter().enumerate() {
        assert!(s.technique.takes_clicks_at(*inside), "{index}");
    }
    assert!(!s.technique.takes_clicks_at(misses[6]));
    assert!(!s.technique.takes_clicks_at(misses[7]));
    // The first and last points of a key are the key.
    assert_eq!(
        s.touch((save.x, save.y)),
        Some(Request::Press(press(&["Ctrl", "S"])))
    );
}

#[test]
fn touched_tiles_act_as_selected_ones_do_and_open_and_leave_panels() {
    let mut s = touch_board(&touch_config());
    assert_eq!(
        touch_tile(&mut s, "Save"),
        Some(Request::Press(press(&["Ctrl", "S"])))
    );
    s.technique.execution_succeeded();
    // The scan carries on from the top, as it does after a switch chose.
    assert_eq!(highlighted(&s), ["Save", "Click", "Up"]);
    // A tile that acts leaves the same panel open; a link opens another,
    // which is told apart whatever the two look like.
    let first = s.technique.open_panel();
    assert_eq!(
        touch_tile(&mut s, "Save"),
        Some(Request::Press(press(&["Ctrl", "S"])))
    );
    s.technique.execution_succeeded();
    assert_eq!(s.technique.open_panel(), first);
    assert_eq!(touch_tile(&mut s, "Second"), None);
    assert_eq!(s.technique.menu.custom_id.as_deref(), Some("second"));
    assert_ne!(s.technique.open_panel(), first);
    assert_eq!(touch_tile(&mut s, "Back"), None);
    assert_eq!(s.technique.menu.custom_id.as_deref(), Some("first"));
    assert_eq!(s.technique.open_panel(), first);
    // Each touch counts as using a switch: none of them was handled as a
    // touch once it was over.
    assert!(!s.technique.touched);
}

#[test]
fn a_touched_tile_that_acts_at_the_pointer_is_refused_with_a_reason() {
    let mut s = touch_board(&touch_config());
    // The touch itself put the pointer on the tile.
    for tile in ["Click", "Up", "Shift click", "Both"] {
        let at = tile_at(&s, tile);
        s.technique.set_pointer(Some(at));
        let before = s.frame().tiles[0].clone();
        assert_eq!(s.touch(at), None, "{tile}");
        assert_eq!(
            s.technique.error.as_deref(),
            Some(TOUCH_AT_POINTER),
            "{tile}"
        );
        assert!(!s.technique.touched, "{tile}");
        let frame = s.frame();
        // The reason is shown beside the panel, with how to carry on.
        assert!(
            frame.label.unwrap().text.starts_with(TOUCH_AT_POINTER),
            "{tile}"
        );
        assert_eq!(frame.tiles[0], before, "{tile}: the panel stays");
        assert!(highlighted(&s).is_empty(), "{tile}");
        // The panel waits behind the reason, however long it is left.
        let waiting = Phase::Workflow(WorkflowPhase::MenuSuspended);
        assert_eq!(s.technique.phase(), waiting, "{tile}");
        let shown = s.frame();
        for _ in 0..PASSES_OF_ANY_MENU {
            s.tick(250, false);
        }
        assert_eq!(s.frame(), shown, "{tile}");
        assert_eq!(s.technique.phase(), waiting, "{tile}");
        // The next touch on any tile only dismisses the message.
        assert_eq!(touch_tile(&mut s, "Save"), None, "{tile}");
        assert_eq!(s.technique.error, None, "{tile}");
        assert!(!highlighted(&s).is_empty(), "{tile}");
        assert_eq!(
            s.technique.phase(),
            Phase::Workflow(WorkflowPhase::Menu),
            "{tile}"
        );
    }
    // A switch still chooses such a tile, with the pointer where it is.
    // The highlight was left further down, so step round to the first row.
    while highlighted(&s) != ["Save", "Click", "Up"] {
        s.action(Action::Next);
    }
    s.technique.set_pointer(Some((-300.0, 200.0)));
    assert_eq!(
        choose_in(&mut s, 0, 1),
        Some(Request::MouseClick {
            right: false,
            count: 2
        })
    );
    s.technique.execution_succeeded();
    assert_eq!(
        choose_in(&mut s, 0, 2),
        Some(Request::Scroll {
            point: (-300, 200),
            dx: 0,
            dy: 3
        })
    );
}

#[test]
fn a_touched_click_lands_on_the_chosen_point_when_there_is_one() {
    let mut s = touch_session(&touch_config(), vec![]);
    s.action(Action::Select);
    assert_eq!(touch_tile(&mut s, "Point"), Some(Request::OpenPoint));
    s.action(Action::Select);
    s.action(Action::Select);
    assert_eq!(s.technique.menu.kind, Kind::Actions);
    let chosen = s.technique.source;
    // The touch moved the pointer onto the menu; the click goes to the point.
    let at = tile_at(&s, "Left click");
    s.technique.set_pointer(Some(at));
    assert_ne!((at.0.round() as i32, at.1.round() as i32), chosen);
    let request = s.touch(at);
    assert!(
        matches!(request, Some(Request::Click { point, right: false, count: 1 }) if point == chosen),
        "{request:?}"
    );
    assert_eq!(s.technique.error, None);
}

#[test]
fn a_touch_is_not_waited_for_after_a_selection_or_a_finished_pass() {
    let mut config = touch_config();
    config.automatic = true;
    config.scan_preferences.next_scan = crate::scan_preferences::NextScan::Wait;
    config.scan_preferences.pass_limit = 1;
    let mut s = touch_board(&config);
    let save = Some(Request::Press(press(&["Ctrl", "S"])));
    for _ in 0..3 {
        assert_eq!(touch_tile(&mut s, "Save"), save);
        s.technique.execution_succeeded();
        // The page now waits for a switch, and a switch would only resume it.
        assert_eq!(
            s.technique.phase(),
            Phase::Workflow(WorkflowPhase::MenuSuspended)
        );
        assert!(highlighted(&s).is_empty());
    }
    assert_eq!(s.action(Action::Select), None, "a switch resumes first");
    // Left alone for its one pass, the scan stops. A touch still chooses.
    for _ in 0..100 {
        s.tick(250, false);
    }
    assert_eq!(
        s.technique.phase(),
        Phase::Workflow(WorkflowPhase::MenuSuspended)
    );
    assert_eq!(touch_tile(&mut s, "Save"), save);
    s.technique.execution_succeeded();
    // The menu's own Pause is ended by a touch on a tile as well.
    s.technique.menu.suspend();
    assert_eq!(touch_tile(&mut s, "Save"), save);
}

#[test]
fn a_touch_stops_a_repeating_key_and_chooses_nothing() {
    let mut s = touch_board(&touch_config());
    assert_eq!(
        touch_tile(&mut s, "Tab"),
        Some(Request::Press(press(&["Tab"])))
    );
    s.technique.execution_succeeded();
    assert_eq!(repeating_tiles(&s), ["Tab\nRepeating"]);
    // Any tile stops it, and that tile does not act.
    assert_eq!(touch_tile(&mut s, "Save"), None);
    assert!(repeating_tiles(&s).is_empty());
    assert!(!s.technique.touched);
    for _ in 0..8 {
        s.tick(250, false);
        assert_eq!(s.take_selection(), None);
    }
    assert_eq!(
        touch_tile(&mut s, "Save"),
        Some(Request::Press(press(&["Ctrl", "S"])))
    );
}

#[test]
fn keyboard_touches_skip_keys_that_cannot_be_chosen_and_dismiss_a_failure() {
    use crate::scanning::TileRole;
    let mut s = touch_session(&touch_config(), vec![]);
    s.technique.set_panel_extras(extra_rows(
        ExtraTarget::Keyboard,
        vec![vec![
            extra(
                "Clicker",
                PanelAction::Click {
                    button: MouseButton::Left,
                    count: 1,
                },
                1,
            ),
            extra(
                "Greet",
                PanelAction::Text {
                    text: "Hello".into(),
                },
                1,
            ),
        ]],
    ));
    s.action(Action::Select);
    assert_eq!(touch_tile(&mut s, "Keyboard"), Some(Request::OpenKeyboard));
    s.technique.execution_succeeded();
    let by_role = |s: &Session<Workflow>, role: TileRole| {
        s.frame()
            .tiles
            .into_iter()
            .find(|tile| tile.style.is_some_and(|style| style.role == role))
            .map(|tile| middle(tile.rect))
    };
    // The page showing is not a key.
    let before = s.frame();
    let current = by_role(&s, TileRole::CurrentPage).expect("a current page");
    assert_eq!(s.touch(current), None);
    assert_eq!(s.frame(), before);
    // Another page's key turns to it.
    let page = s.technique.keyboard.pages;
    let other = by_role(&s, TileRole::Page).expect("another page");
    assert_eq!(s.touch(other), None);
    assert_ne!(s.technique.keyboard.pages, page);
    s.touch(by_role(&s, TileRole::Page).unwrap());
    // The user's own tile types; one that clicks at the pointer is refused
    // without a click, and the keyboard says why until the next touch.
    assert_eq!(
        touch_tile(&mut s, "Greet"),
        Some(Request::Text("Hello".into()))
    );
    s.technique.execution_succeeded();
    let at = tile_at(&s, "Clicker");
    s.technique.set_pointer(Some(at));
    assert_eq!(s.touch(at), None);
    assert!(!s.technique.touched);
    assert!(s.technique.keyboard.error);
    assert!(
        s.frame()
            .label
            .is_some_and(|label| label.text.starts_with(TOUCH_AT_POINTER)),
        "the keyboard says why"
    );
    assert_eq!(touch_tile(&mut s, "a"), None, "that touch only dismisses");
    assert!(!s.technique.keyboard.error);
    assert!(s
        .frame()
        .label
        .is_none_or(|label| !label.text.starts_with(TOUCH_AT_POINTER)));
    let typed = touch_tile(&mut s, "a");
    assert!(
        matches!(&typed, Some(Request::Keyboard(stroke)) if stroke.character() == Some('a')),
        "{typed:?}"
    );
    // A key that failed waits for Select, and a touch is that Select.
    s.execution_failed("Input failed.".into());
    assert!(s.technique.keyboard.error);
    assert_eq!(touch_tile(&mut s, "b"), None);
    assert!(!s.technique.keyboard.error);
    let typed = touch_tile(&mut s, "b");
    assert!(
        matches!(&typed, Some(Request::Keyboard(stroke)) if stroke.character() == Some('b')),
        "{typed:?}"
    );
}

#[test]
fn the_mouse_panel_and_a_hidden_panel_take_no_touches() {
    let mut s = touch_session(&touch_config(), vec![]);
    s.action(Action::Select);
    assert_eq!(touch_tile(&mut s, "Mouse"), Some(Request::OpenMouse));
    s.technique.execution_succeeded();
    assert_eq!(s.technique.phase(), Phase::Workflow(WorkflowPhase::Mouse));
    let frame = s.frame();
    assert_eq!(frame.clicks, crate::scanning::ClickArea::MenuBar);
    // Its keys act at the pointer, so clicks pass through it as before.
    let key = frame.tiles[3].rect;
    assert!(!s.technique.takes_clicks_at(middle(key)));
    assert_eq!(s.touch(middle(key)), None);
    assert_eq!(s.frame(), frame);
    let bar = crate::scan_panel::menu_bar(&frame).unwrap();
    assert!(s.technique.takes_clicks_at((bar.x + 1.0, bar.y + 1.0)));

    let mut s = touch_board(&touch_config());
    let save = tile_at(&s, "Save");
    assert!(s.technique.takes_clicks_at(save));
    s.action(Action::HidePanel);
    assert_eq!(s.frame().clicks, crate::scanning::ClickArea::MenuBar);
    assert!(s.frame().tiles.is_empty());
    assert!(!s.technique.takes_clicks_at(save));
    assert_eq!(s.touch(save), None);
    assert!(s.frame().tiles.is_empty(), "a touch does not bring it back");
    s.action(Action::Select);
    assert_eq!(s.touch(save), Some(Request::Press(press(&["Ctrl", "S"]))));
}

#[test]
fn a_panel_that_takes_touches_stays_under_the_pointer() {
    for touch in [false, true] {
        let mut config = touch_config();
        config.panel_avoids_pointer = true;
        config.scan_preferences.touch_panels = touch;
        let mut workflow = workflow_on(&config, LEFT_SCREEN);
        workflow.open_home();
        let home = workflow.frame().tiles[0].rect;
        workflow.set_pointer(Some((
            home.x + home.width / 2.0,
            home.y + home.height - 2.0,
        )));
        assert_eq!(
            workflow.frame().tiles[0].rect == home,
            touch,
            "a menu moves away only when it cannot be touched"
        );
        // The mouse panel passes clicks through either way, so it still moves.
        workflow.set_pointer(None);
        workflow.handle(Action::OpenMouse);
        let mouse = workflow.frame().tiles[0].rect;
        workflow.set_pointer(Some((
            mouse.x + mouse.width / 2.0,
            mouse.y + mouse.height - 2.0,
        )));
        assert_ne!(workflow.frame().tiles[0].rect, mouse, "touch {touch}");
    }
}

/// More quarter-second ticks than any menu here takes to reach its pass limit.
const PASSES_OF_ANY_MENU: usize = 400;

/// The open menu shows `message` and waits for Select behind it. Time and
/// the other switches change nothing, and Select only dismisses the message.
fn assert_menu_waits_with(s: &mut Session<Workflow>, message: &str) {
    let waiting = Phase::Workflow(WorkflowPhase::MenuSuspended);
    let shown = s.frame();
    assert_eq!(
        shown.label.as_ref().map(|label| label.text.clone()),
        Some(format!("{message}\nSelect to return"))
    );
    assert!(highlighted(s).is_empty(), "{message}");
    assert_eq!(s.technique.phase(), waiting, "{message}");
    for _ in 0..PASSES_OF_ANY_MENU {
        s.tick(250, false);
    }
    for action in [Action::Next, Action::Back, Action::Reverse] {
        assert_eq!(s.action(action), None, "{message}");
    }
    assert_eq!(s.frame(), shown, "{message}");
    assert_eq!(s.technique.phase(), waiting, "{message}");
    assert_eq!(s.action(Action::Select), None, "{message}");
    assert_eq!(s.technique.error, None, "{message}");
    assert_eq!(s.frame().label, None, "{message}");
    assert_eq!(
        s.technique.phase(),
        Phase::Workflow(WorkflowPhase::Menu),
        "{message}"
    );
}

/// Presses Select on a highlighted tile that cannot act, for `message`.
/// The menu waits with it, then scans on from that tile.
fn select_refused(s: &mut Session<Workflow>, message: &str) {
    let on = highlighted(s);
    assert_eq!(on.len(), 1, "{message}: one tile is highlighted");
    assert_eq!(s.action(Action::Select), None, "{message}");
    assert_menu_waits_with(s, message);
    assert_eq!(highlighted(s), on, "{message}");
    let scans_on = (0..PASSES_OF_ANY_MENU).any(|_| {
        s.tick(250, false);
        highlighted(s) != on
    });
    assert!(scans_on, "{message}");
}

#[test]
fn a_tile_that_cannot_act_says_why_and_its_menu_waits_for_select() {
    let tiles = [
        (
            "Up",
            PanelAction::Scroll {
                direction: ScrollDirection::Up,
            },
            POINTER_UNAVAILABLE,
        ),
        (
            "Shift click",
            PanelAction::Command {
                command: crate::scan_menu::Command::ShiftClick,
            },
            POINTER_UNAVAILABLE,
        ),
        (
            "Middle",
            PanelAction::Click {
                button: MouseButton::Middle,
                count: 1,
            },
            POINTER_UNAVAILABLE,
        ),
        (
            "Both",
            PanelAction::Sequence {
                steps: vec![
                    PanelAction::Text { text: "hi".into() },
                    PanelAction::Scroll {
                        direction: ScrollDirection::Down,
                    },
                ],
            },
            POINTER_UNAVAILABLE,
        ),
        (
            "Gone",
            PanelAction::OpenCustomPanel { id: "gone".into() },
            PANEL_GONE,
        ),
    ];
    for (column, (tile, _, message)) in tiles.iter().enumerate() {
        let row = tiles
            .iter()
            .map(|(label, action, _)| (*label, action.clone()))
            .collect();
        let mut s = board_session(vec![board("first", "First", vec![row])]);
        open_only_panel(&mut s);
        s.technique.set_pointer(None);
        // Into the row, then along it to the tile.
        assert_eq!(s.action(Action::Select), None, "{tile}");
        for _ in 0..column {
            s.action(Action::Next);
        }
        assert_eq!(highlighted(&s), [*tile]);
        select_refused(&mut s, message);
        assert_eq!(
            s.technique.menu.custom_id.as_deref(),
            Some("first"),
            "{tile}"
        );
    }
    // A panel deleted while My panels lists it.
    let mut s = board_session(vec![board(
        "first",
        "First",
        vec![vec![("A", PanelAction::Back)]],
    )]);
    s.action(Action::Select);
    assert_eq!(choose_in(&mut s, 3, 1), None);
    assert_eq!(s.technique.menu.kind, Kind::Panels);
    s.technique.panels.clear();
    select_refused(&mut s, PANEL_GONE);
    assert_eq!(s.technique.menu.kind, Kind::Panels);
}

#[test]
fn a_tile_added_to_the_mouse_panel_or_keyboard_says_there_when_the_pointer_is_unknown() {
    use crate::scan_mouse::Key;
    let scroll = || {
        extra(
            "Down",
            PanelAction::Scroll {
                direction: ScrollDirection::Down,
            },
            1,
        )
    };
    // The mouse panel says so in its own notice and scans on.
    let mut workflow = with_added_tiles(ExtraTarget::Mouse, vec![scroll()]);
    workflow.open_mouse(true);
    workflow.set_pointer(None);
    assert_eq!(workflow.choose_mouse_key(Key::Extra(0, 0)), None);
    assert_eq!(
        workflow.frame().label.map(|label| label.text).as_deref(),
        Some(POINTER_UNAVAILABLE_NOTICE)
    );
    assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Mouse));
    assert_eq!(workflow.error, None);
    // Nothing is left over for More clicks to show once the pointer is back.
    workflow.set_pointer(Some((640.0, 360.0)));
    assert_eq!(workflow.choose_mouse_key(Key::MoreClicks), None);
    assert_eq!(workflow.menu.kind, Kind::Mouse);
    assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Menu));
    assert_eq!(workflow.frame().label, None);

    // The keyboard says so above its keys and waits for Select.
    let mut workflow = with_added_tiles(ExtraTarget::Keyboard, vec![scroll()]);
    open_keyboard_from_home(&mut workflow);
    workflow.set_pointer(None);
    assert_eq!(
        workflow.choose_key(crate::scan_keyboard::Key::Extra(0, 0)),
        None
    );
    assert!(workflow
        .frame()
        .label
        .is_some_and(|label| label.text.starts_with(POINTER_UNAVAILABLE)));
    assert_eq!(
        workflow.phase(),
        Phase::Workflow(WorkflowPhase::KeyboardSuspended)
    );
    assert_eq!(workflow.error, None);
    assert_eq!(workflow.handle(Action::Select), None);
    assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Keyboard));
    assert!(workflow
        .frame()
        .label
        .is_none_or(|label| !label.text.starts_with(POINTER_UNAVAILABLE)));
}

#[test]
fn a_point_scan_started_over_a_message_leaves_it_behind() {
    let mut s = home_session();
    s.action(Action::Select);
    choose_in(&mut s, 0, 0);
    s.technique.execution_succeeded();
    assert!(matches!(s.technique.phase(), Phase::Point(_)));
    // A point is chosen and its action fails: the menu says so.
    s.technique.stage = Stage::Menu;
    s.technique.open(Kind::Actions);
    s.execution_failed("Input failed.".into());
    assert_eq!(s.technique.error.as_deref(), Some("Input failed."));
    assert_eq!(
        s.technique.phase(),
        Phase::Workflow(WorkflowPhase::MenuSuspended)
    );
    // A scanning method chosen in Settings starts the point scan again.
    let config = s.technique.point.config.clone();
    s.technique.apply_config(config, true);
    assert!(matches!(s.technique.phase(), Phase::Point(_)));
    assert_eq!(s.technique.error, None);
    // The menu the next point opens has nothing to say.
    s.technique.open(Kind::Actions);
    assert_eq!(s.technique.frame().label, None);
    assert_eq!(s.technique.phase(), Phase::Workflow(WorkflowPhase::Menu));
}

#[test]
fn the_runtime_reads_the_pointer_for_every_panel_whose_tiles_can_act_there() {
    use crate::scan_keyboard::Key;
    let scroll = || {
        extra(
            "Down",
            PanelAction::Scroll {
                direction: ScrollDirection::Down,
            },
            1,
        )
    };
    for avoids in [false, true] {
        let wants = |workflow: &mut Workflow| {
            workflow.point.config.panel_avoids_pointer = avoids;
            workflow.wants_pointer()
        };
        // Home, and the menus under it, can hold tiles of the user's own.
        let mut workflow = with_added_tiles(ExtraTarget::Mouse, vec![scroll()]);
        workflow.open_home();
        assert!(wants(&mut workflow), "Home, avoiding {avoids}");
        workflow.selected(Item::Group(Kind::Editing));
        assert_eq!(workflow.menu.kind, Kind::Editing);
        assert!(wants(&mut workflow), "Editing, avoiding {avoids}");
        // So can the user's panels, and More clicks acts there itself.
        workflow.open_home();
        workflow.handle(Action::OpenCustomPanel("greetings".into()));
        assert!(workflow.menu.custom_id.is_some());
        assert!(wants(&mut workflow), "a panel, avoiding {avoids}");
        workflow.open(Kind::Mouse);
        assert!(wants(&mut workflow), "More clicks, avoiding {avoids}");
        // The page a point opens acts at that point, so it only needs the
        // pointer to move out of its way.
        workflow.open(Kind::Actions);
        assert_eq!(wants(&mut workflow), avoids, "a point's page");
        // The keyboard needs it for tiles of the user's own, and has none here.
        open_keyboard_from_home(&mut workflow);
        assert_eq!(wants(&mut workflow), avoids, "the keyboard alone");
        // With one, it does, and the tile then acts at the pointer.
        let mut workflow = with_added_tiles(ExtraTarget::Keyboard, vec![scroll()]);
        open_keyboard_from_home(&mut workflow);
        assert!(wants(&mut workflow), "the keyboard, avoiding {avoids}");
        workflow.set_pointer(Some((321.4, 246.6)));
        assert_eq!(
            workflow.choose_key(Key::Extra(0, 0)),
            Some(Request::Scroll {
                point: (321, 247),
                dx: 0,
                dy: -3
            }),
            "avoiding {avoids}"
        );
        // No panel showing wants nothing.
        let mut workflow = workflow_on(&last_mode(), SCREEN);
        assert!(!wants(&mut workflow), "idle, avoiding {avoids}");
        workflow.use_point();
        assert!(!wants(&mut workflow), "a point scan, avoiding {avoids}");
    }
}
