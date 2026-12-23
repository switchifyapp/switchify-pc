//! Where scanning goes from each place: Select starting it, Back with
//! nothing left, Close, a failed action, closing the keyboard, and after an
//! action. Each row starts in one place, does one thing and names where it
//! ends up.
use super::*;
use crate::point_scan::{ControlMode, StartWith};
use crate::scan_menu::Command;

/// Where the workflow is, at the level the navigation rules talk about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Idle,
    Point,
    Home,
    MousePanel,
    Keyboard,
    Menu(Kind),
    Panel,
}

fn place(workflow: &Workflow) -> Place {
    match workflow.stage {
        Stage::Idle => Place::Idle,
        Stage::Point => Place::Point,
        Stage::Mouse => Place::MousePanel,
        Stage::Keyboard | Stage::KeyboardOpening => Place::Keyboard,
        Stage::Menu if workflow.menu.custom_id.is_some() => Place::Panel,
        Stage::Menu if workflow.menu.kind == Kind::Home => Place::Home,
        Stage::Menu => Place::Menu(workflow.menu.kind),
        other => panic!("not a navigation place: {other:?}"),
    }
}

/// A workflow in `mode`, starting scans as `start_with` says, with two
/// panels of the user's, one with Back and one without, and a known pointer.
fn scanning_in(mode: ControlMode, start_with: StartWith) -> Workflow {
    let config = Config {
        control_mode: mode,
        start_with,
        ..Config::default()
    };
    let mut workflow = workflow_on(&config, SCREEN);
    let copy = || {
        (
            "Copy",
            PanelAction::Key {
                keys: vec!["Primary".into(), "C".into()],
                repeat: false,
                hold: false,
            },
        )
    };
    workflow.set_panels(vec![
        board(
            "mine",
            "Mine",
            vec![vec![copy(), ("Back", PanelAction::Back)]],
        ),
        board(
            "stuck",
            "Stuck",
            vec![vec![copy(), ("Close", PanelAction::Close)]],
        ),
    ]);
    workflow.set_pointer(Some((10.0, 10.0)));
    workflow
}

/// The places a row can start from, each reached the way a switch user reaches it.
#[derive(Debug, Clone, Copy)]
enum From {
    Home,
    HomeMenu,
    HomePanel,
    MousePanel,
    MorePage,
    KeyboardFromHome,
    KeyboardFromMouse,
    KeyboardOnItsOwn,
    PointActions,
}

fn reach(workflow: &mut Workflow, from: From) {
    workflow.reset();
    match from {
        From::Home => workflow.open_home(),
        From::HomeMenu => {
            workflow.open_home();
            workflow.selected(Item::Group(Kind::Editing));
        }
        From::HomePanel => {
            workflow.open_home();
            workflow.selected(Item::Panels);
            workflow.selected(Item::OpenCustom(0));
        }
        From::MousePanel => {
            workflow.open_mouse(true);
        }
        From::MorePage => {
            workflow.open_mouse(true);
            workflow.mouse_key(crate::scan_mouse::Key::MoreClicks);
        }
        From::KeyboardFromHome => {
            workflow.open_home();
            workflow.selected(Item::Keyboard);
            workflow.execution_succeeded();
        }
        From::KeyboardFromMouse => {
            workflow.open_mouse(true);
            workflow.mouse_key(crate::scan_mouse::Key::Keyboard);
            workflow.execution_succeeded();
        }
        From::KeyboardOnItsOwn => {
            workflow.selected(Item::Keyboard);
            workflow.execution_succeeded();
        }
        From::PointActions => {
            workflow.open_point();
            workflow.open(Kind::Actions);
        }
    }
}

/// One thing the user does, or that happens, in a place.
#[derive(Debug, Clone, Copy)]
enum Event {
    Back,
    Close,
    Fails,
    KeyboardClosed,
    Acts,
}

fn happen(workflow: &mut Workflow, event: Event) {
    match event {
        Event::Back => {
            workflow.selected(Item::Back);
        }
        Event::Close if workflow.stage == Stage::Mouse => {
            workflow.mouse_key(crate::scan_mouse::Key::Close);
        }
        Event::Close => {
            workflow.selected(Item::Cancel);
        }
        Event::Fails => workflow.execution_failed("Unavailable.".into()),
        Event::KeyboardClosed => workflow.keyboard_closed(),
        Event::Acts => match workflow.stage {
            Stage::Mouse => {
                workflow.mouse_key(crate::scan_mouse::Key::Click);
            }
            Stage::Menu if workflow.menu.custom_id.is_some() => {
                workflow.selected(Item::Custom(0));
            }
            Stage::Menu if workflow.menu.kind == Kind::Mouse => {
                workflow.selected(Item::Command(Command::MiddleClick));
            }
            Stage::Menu if workflow.menu.kind == Kind::Actions => {
                workflow.selected(Item::LeftClick);
            }
            Stage::Menu => {
                workflow.selected(Item::Command(Command::SwitchNext));
            }
            other => panic!("no action to take in {other:?}"),
        },
    }
}

#[test]
fn select_starts_on_home_or_the_last_mode() {
    use ControlMode::{Mouse, Point};
    use StartWith::{Home, LastMode};
    let rows = [
        (Point, Home, false, Place::Home),
        (Mouse, Home, false, Place::Home),
        (Point, LastMode, false, Place::Point),
        (Mouse, LastMode, false, Place::MousePanel),
        // After an action, Select carries on in the mode whatever it is set to.
        (Point, Home, true, Place::Point),
        (Mouse, Home, true, Place::MousePanel),
    ];
    for (mode, start_with, resume, expected) in rows {
        let mut workflow = scanning_in(mode, start_with);
        workflow.resume = resume;
        workflow.start();
        assert_eq!(
            place(&workflow),
            expected,
            "{mode:?}, {start_with:?}, resume {resume}"
        );
    }
}

#[test]
fn each_place_goes_where_the_navigation_table_says() {
    use ControlMode::{Mouse, Point};
    use Event::*;
    // Where the mode matters, both modes are listed.
    let rows: &[(From, ControlMode, Event, Place)] = &[
        (From::Home, Point, Close, Place::Idle),
        (From::Home, Point, Fails, Place::Home),
        (From::Home, Point, Acts, Place::Home),
        (From::HomeMenu, Point, Back, Place::Home),
        (From::HomeMenu, Point, Close, Place::Idle),
        (From::HomeMenu, Point, Fails, Place::Home),
        (From::HomeMenu, Point, Acts, Place::Home),
        (From::HomePanel, Point, Back, Place::Menu(Kind::Panels)),
        (From::HomePanel, Point, Fails, Place::Home),
        (From::HomePanel, Point, Acts, Place::Panel),
        (From::MousePanel, Mouse, Close, Place::Idle),
        (From::MousePanel, Mouse, Fails, Place::MousePanel),
        (From::MousePanel, Mouse, Acts, Place::MousePanel),
        (From::MorePage, Mouse, Back, Place::MousePanel),
        (From::MorePage, Mouse, Close, Place::Idle),
        (From::MorePage, Mouse, Fails, Place::MousePanel),
        (From::MorePage, Mouse, Acts, Place::MousePanel),
        (From::KeyboardFromHome, Point, KeyboardClosed, Place::Home),
        (From::KeyboardFromHome, Mouse, KeyboardClosed, Place::Home),
        (From::KeyboardFromHome, Point, Fails, Place::Keyboard),
        (
            From::KeyboardFromMouse,
            Mouse,
            KeyboardClosed,
            Place::MousePanel,
        ),
        (From::KeyboardFromMouse, Mouse, Fails, Place::Keyboard),
        (From::KeyboardOnItsOwn, Point, KeyboardClosed, Place::Point),
        (
            From::KeyboardOnItsOwn,
            Mouse,
            KeyboardClosed,
            Place::MousePanel,
        ),
        (From::PointActions, Point, Back, Place::Menu(Kind::Actions)),
        (From::PointActions, Point, Close, Place::Idle),
        (From::PointActions, Point, Fails, Place::Menu(Kind::Actions)),
        // The next point scan waits for Select unless set to start by itself.
        (From::PointActions, Point, Acts, Place::Idle),
    ];
    for &(from, mode, event, expected) in rows {
        let mut workflow = scanning_in(mode, StartWith::Home);
        reach(&mut workflow, from);
        // Opening the mouse panel or a point scan sets the mode itself.
        workflow.point.config.control_mode = mode;
        happen(&mut workflow, event);
        assert_eq!(
            place(&workflow),
            expected,
            "{event:?} from {from:?} in {mode:?}"
        );
    }
}

/// A keyboard that fails to open leaves showing what it was opened from.
#[test]
fn a_keyboard_that_does_not_open_leaves_its_opener_showing() {
    for (from, expected) in [
        (From::Home, Place::Home),
        (From::MousePanel, Place::MousePanel),
    ] {
        let mut workflow = scanning_in(ControlMode::Point, StartWith::Home);
        reach(&mut workflow, from);
        match from {
            From::MousePanel => {
                workflow.mouse_key(crate::scan_mouse::Key::Keyboard);
            }
            _ => {
                workflow.selected(Item::Keyboard);
            }
        }
        workflow.execution_failed("Unavailable.".into());
        assert_eq!(place(&workflow), expected, "{from:?}");
    }
}

/// Panel scanning, started by Select, on `panel`.
fn panels_on(panel: crate::point_scan::StartPanel) -> Workflow {
    let mut workflow = scanning_in(ControlMode::Mouse, StartWith::LastMode);
    workflow.point.config.start_panel = panel;
    // The runtime opens a keyboard start panel, then reports it open.
    if workflow.start() == Some(Request::OpenKeyboard) {
        workflow.execution_succeeded();
    }
    workflow
}

#[test]
fn panels_starts_on_its_start_panel_and_a_deleted_panel_starts_on_home() {
    use crate::point_scan::StartPanel;
    for (panel, expected) in [
        (StartPanel::Mouse, Place::MousePanel),
        (StartPanel::Keyboard, Place::Keyboard),
        (StartPanel::Menu(Kind::Home), Place::Home),
        (StartPanel::Menu(Kind::Media), Place::Menu(Kind::Media)),
        (StartPanel::Custom("mine".into()), Place::Panel),
        (StartPanel::Custom("gone".into()), Place::Home),
        // Close alone would end scanning and Select would open it again,
        // never reaching Pause or Open Switchify.
        (StartPanel::Custom("stuck".into()), Place::Home),
    ] {
        let workflow = panels_on(panel.clone());
        assert_eq!(place(&workflow), expected, "{panel:?}");
        assert_eq!(workflow.error, None, "{panel:?}");
    }
    // Only the keyboard asks the runtime to open it, as a keyboard chosen from Home does.
    let mut workflow = scanning_in(ControlMode::Mouse, StartWith::LastMode);
    workflow.point.config.start_panel = StartPanel::Keyboard;
    assert_eq!(workflow.start(), Some(Request::OpenKeyboard));
    workflow.execution_succeeded();
    assert_eq!(workflow.phase(), Phase::Workflow(WorkflowPhase::Keyboard));
    workflow.point.config.start_panel = StartPanel::Menu(Kind::Media);
    assert_eq!(workflow.start(), None);
    // Point scanning never opens a start panel.
    let mut workflow = scanning_in(ControlMode::Point, StartWith::LastMode);
    workflow.point.config.start_panel = StartPanel::Menu(Kind::Media);
    workflow.start();
    assert_eq!(place(&workflow), Place::Point);
}

#[test]
fn a_start_panel_keeps_panels_open_and_leads_back_to_home() {
    use crate::point_scan::StartPanel;
    use Event::*;
    let media = StartPanel::Menu(Kind::Media);
    let mine = StartPanel::Custom("mine".into());
    let rows: &[(StartPanel, Event, Place)] = &[
        // Back leads to Home, which has Pause and Open Switchify.
        (media.clone(), Back, Place::Home),
        (mine.clone(), Back, Place::Home),
        (StartPanel::Keyboard, KeyboardClosed, Place::Home),
        (media.clone(), Close, Place::Idle),
        (mine.clone(), Close, Place::Idle),
        // An action or a failure comes back to the start panel.
        (media.clone(), Acts, Place::Menu(Kind::Media)),
        (mine.clone(), Acts, Place::Panel),
        (media.clone(), Fails, Place::Menu(Kind::Media)),
        (mine.clone(), Fails, Place::Panel),
    ];
    for (panel, event, expected) in rows {
        let mut workflow = panels_on(panel.clone());
        happen(&mut workflow, *event);
        assert_eq!(place(&workflow), *expected, "{event:?} on {panel:?}");
        if matches!(event, Fails) {
            assert!(workflow.error.is_some(), "{panel:?}");
        } else {
            // Home is under the start panel, as when it is chosen from Home.
            assert!(workflow.home_open() || !workflow.menu_open());
        }
    }
}

#[test]
fn away_from_the_start_panel_home_and_the_keyboard_behave_as_before() {
    use crate::point_scan::StartPanel;
    let mut workflow = panels_on(StartPanel::Menu(Kind::Media));
    // Home's own actions keep Home open.
    reach(&mut workflow, From::HomeMenu);
    happen(&mut workflow, Event::Acts);
    assert_eq!(place(&workflow), Place::Home);
    // A keyboard opened on its own closes to Home rather than opening a
    // start panel it may itself be.
    for panel in [StartPanel::Keyboard, StartPanel::Menu(Kind::Media)] {
        let mut workflow = panels_on(panel.clone());
        reach(&mut workflow, From::KeyboardOnItsOwn);
        assert_eq!(
            workflow.keyboard_close_to(),
            crate::scan_keyboard::CloseTo::Home,
            "{panel:?}"
        );
        happen(&mut workflow, Event::KeyboardClosed);
        assert_eq!(place(&workflow), Place::Home, "{panel:?}");
    }
    // In point scanning the start panel plays no part.
    let mut workflow = scanning_in(ControlMode::Point, StartWith::Home);
    workflow.point.config.start_panel = StartPanel::Menu(Kind::Editing);
    reach(&mut workflow, From::HomeMenu);
    happen(&mut workflow, Event::Acts);
    assert_eq!(place(&workflow), Place::Home);
}

#[test]
fn a_keyboard_opened_from_the_start_page_closes_back_to_it() {
    use crate::point_scan::StartPanel;
    for panel in [
        StartPanel::Menu(Kind::Media),
        StartPanel::Custom("mine".into()),
    ] {
        let mut workflow = panels_on(panel.clone());
        let expected = place(&workflow);
        assert_eq!(
            workflow.selected(Item::Keyboard),
            Some(Request::OpenKeyboard)
        );
        // A keyboard that does not open leaves the start page showing.
        workflow.execution_failed("Unavailable.".into());
        assert_eq!(place(&workflow), expected, "{panel:?}");
        workflow.error = None;
        workflow.selected(Item::Keyboard);
        workflow.execution_succeeded();
        // The key names the page it goes back to.
        let name = match &panel {
            StartPanel::Menu(_) => "Media",
            _ => "Mine",
        };
        assert_eq!(
            workflow.keyboard_close_to(),
            crate::scan_keyboard::CloseTo::StartPage(name.into())
        );
        assert!(workflow
            .frame()
            .tiles
            .iter()
            .any(|tile| tile.text == format!("Close to\n{name}")));
        happen(&mut workflow, Event::KeyboardClosed);
        assert_eq!(place(&workflow), expected, "{panel:?}");
        // And it still returns there after an action.
        happen(&mut workflow, Event::Acts);
        assert_eq!(place(&workflow), expected, "{panel:?}");
    }
}

#[test]
fn the_start_menu_opened_from_home_by_hand_returns_to_home() {
    use crate::point_scan::StartPanel;
    // Back to Home leaves the start page, so Home's actions keep Home.
    let mut workflow = panels_on(StartPanel::Menu(Kind::Media));
    happen(&mut workflow, Event::Back);
    assert_eq!(place(&workflow), Place::Home);
    happen(&mut workflow, Event::Acts);
    assert_eq!(place(&workflow), Place::Home);
    // The same menu chosen from Home is not the start page.
    workflow.selected(Item::Group(Kind::Media));
    assert_eq!(place(&workflow), Place::Menu(Kind::Media));
    happen(&mut workflow, Event::Acts);
    assert_eq!(place(&workflow), Place::Home);
}

#[test]
fn a_start_menu_waits_after_an_action_where_the_user_chose_to() {
    use crate::scan_preferences::NextScan;
    for next_scan in [NextScan::Standard, NextScan::Wait] {
        let mut workflow = scanning_in(ControlMode::Mouse, StartWith::LastMode);
        workflow.point.config.menu_scan.next_scan = next_scan;
        workflow.point.config.start_panel = crate::point_scan::StartPanel::Menu(Kind::Windows);
        workflow.start();
        happen(&mut workflow, Event::Acts);
        assert_eq!(place(&workflow), Place::Menu(Kind::Windows));
        assert_eq!(
            workflow.phase(),
            Phase::Workflow(if next_scan == NextScan::Wait {
                WorkflowPhase::MenuSuspended
            } else {
                WorkflowPhase::Menu
            }),
            "{next_scan:?}"
        );
    }
}

#[test]
fn menus_wait_when_opened_by_a_selection_but_not_by_the_select_that_starts() {
    use crate::scan_preferences::NextScan;
    for next_scan in [NextScan::Standard, NextScan::Automatic, NextScan::Wait] {
        let waits = next_scan == NextScan::Wait;
        let mut workflow = scanning_in(ControlMode::Mouse, StartWith::Home);
        workflow.point.config.menu_scan.next_scan = next_scan;
        workflow.start();
        assert!(!workflow.menu.suspended());
        let check = |workflow: &mut Workflow, step: &str| {
            assert_eq!(workflow.menu.suspended(), waits, "{next_scan:?} {step}");
            // A settings change does not end the wait.
            let config = workflow.point.config.clone();
            workflow.apply_config(config, false);
            assert_eq!(workflow.menu.suspended(), waits, "{next_scan:?} {step}");
            workflow.handle(Action::Select);
            // Select ended the wait, or went into the first row.
            assert!(!workflow.menu.suspended(), "{next_scan:?} {step}");
        };
        workflow.selected(Item::Group(Kind::Media));
        check(&mut workflow, "opening a menu");
        workflow.selected(Item::Setting(crate::scan_menu::Setting::FasterScan));
        check(&mut workflow, "choosing a setting");
        workflow.selected(Item::Reverse);
        check(&mut workflow, "Reverse");
        workflow.selected(Item::Back);
        assert_eq!(place(&workflow), Place::Home);
        check(&mut workflow, "Back");
        assert!(workflow.open_custom("mine"));
        check(&mut workflow, "opening a panel");
    }
}

#[test]
fn a_drag_left_alone_until_the_pass_limit_starts_no_wait() {
    use crate::scan_preferences::NextScan;
    let mut workflow = scanning_in(ControlMode::Point, StartWith::LastMode);
    workflow.point.config.menu_scan.next_scan = NextScan::Wait;
    workflow.open(Kind::Actions);
    assert!(workflow.menu.suspended());
    workflow.selected(Item::Drag);
    for _ in 0..100_000 {
        if workflow.stage != Stage::Destination {
            break;
        }
        workflow.advance(100);
    }
    assert_eq!(place(&workflow), Place::Menu(Kind::Actions));
    assert!(!workflow.menu.suspended());
}

#[test]
fn an_edit_to_an_open_panel_starts_no_wait() {
    use crate::scan_preferences::NextScan;
    let mut workflow = panels_on(crate::point_scan::StartPanel::Custom("mine".into()));
    workflow.point.config.menu_scan.next_scan = NextScan::Wait;
    let mut panels = workflow.panels.clone();
    panels[0].version += 1;
    workflow.set_panels(panels);
    assert_eq!(place(&workflow), Place::Panel);
    assert!(!workflow.menu.suspended());
}

/// Line only or Grid then line, chosen from a keyboard opened from Home,
/// starts a point scan; a failure in it opens the point action menu, as in
/// any point scan, rather than Home.
#[test]
fn a_point_scan_restarted_from_a_keyboard_fails_to_its_action_menu() {
    let mut workflow = scanning_in(ControlMode::Point, StartWith::Home);
    reach(&mut workflow, From::KeyboardFromHome);
    let config = workflow.point.config.clone();
    workflow.apply_config(config, true);
    assert_eq!(place(&workflow), Place::Point);
    workflow.execution_failed("Unavailable.".into());
    assert_eq!(place(&workflow), Place::Menu(Kind::Actions));
}

#[test]
fn a_start_page_needs_back_or_home_not_only_open_switchify() {
    use crate::point_scan::StartPanel;
    let mut workflow = scanning_in(ControlMode::Mouse, StartWith::LastMode);
    let mut panels = workflow.panels.clone();
    panels.push(board(
        "away",
        "Away",
        vec![vec![(
            "Switchify",
            PanelAction::OpenPanel {
                panel: crate::panel_actions::BuiltInPanel::Switchify,
            },
        )]],
    ));
    workflow.set_panels(panels);
    workflow.point.config.start_panel = StartPanel::Custom("away".into());
    workflow.start();
    // Open Switchify ends scanning, and Select would open the panel again.
    assert_eq!(place(&workflow), Place::Home);
}

#[test]
fn an_action_on_the_start_page_carries_on_from_the_selection_where_chosen() {
    use crate::scan_preferences::StartFrom;
    for start_from in [StartFrom::Selection, StartFrom::Beginning] {
        let mut config = Config {
            control_mode: ControlMode::Mouse,
            start_with: StartWith::LastMode,
            start_panel: crate::point_scan::StartPanel::Menu(Kind::Windows),
            block_interval_ms: 250,
            ..Config::default()
        };
        config.scan_preferences.menu.start_from = Some(start_from);
        let mut s = Session::new(workflow_on(&config, SCREEN), false);
        assert_eq!(s.action(Action::Select), None);
        assert_eq!(place(&s.technique), Place::Menu(Kind::Windows));
        assert!(matches!(
            choose_in(&mut s, 0, 1),
            Some(Request::Command { .. })
        ));
        assert_eq!(place(&s.technique), Place::Menu(Kind::Windows));
        assert_eq!(
            s.technique.menu.chosen() == Some((0, 1)),
            start_from == StartFrom::Selection,
            "{start_from:?}"
        );
    }
}

#[test]
fn an_edit_that_takes_the_way_home_off_the_start_page_opens_home() {
    use crate::point_scan::StartPanel;
    let without_back = |workflow: &Workflow| {
        let mut panels = workflow.panels.clone();
        panels[0].rows[0].retain(|cell| cell.action != PanelAction::Back);
        panels[0].version += 1;
        panels
    };
    // Edited while it shows.
    let mut workflow = panels_on(StartPanel::Custom("mine".into()));
    assert_eq!(place(&workflow), Place::Panel);
    let edited = without_back(&workflow);
    workflow.set_panels(edited);
    assert_eq!(place(&workflow), Place::Home);
    // Edited while a page opened from it shows, then Back.
    let mut workflow = panels_on(StartPanel::Custom("mine".into()));
    workflow.selected(Item::Group(Kind::Editing));
    assert_eq!(place(&workflow), Place::Menu(Kind::Editing));
    let edited = without_back(&workflow);
    workflow.set_panels(edited);
    assert_eq!(place(&workflow), Place::Menu(Kind::Editing));
    happen(&mut workflow, Event::Back);
    assert_eq!(place(&workflow), Place::Home);
    // Edited while a keyboard opened from it shows: Close now names Home.
    let mut workflow = panels_on(StartPanel::Custom("mine".into()));
    workflow.selected(Item::Keyboard);
    workflow.execution_succeeded();
    let edited = without_back(&workflow);
    workflow.set_panels(edited);
    assert_eq!(
        workflow.keyboard_close_to(),
        crate::scan_keyboard::CloseTo::Home
    );
    assert!(workflow
        .frame()
        .tiles
        .iter()
        .any(|tile| tile.text == "Close to\nHome"));
    happen(&mut workflow, Event::KeyboardClosed);
    assert_eq!(place(&workflow), Place::Home);
}

#[test]
fn choosing_another_start_panel_relabels_an_open_keyboards_close() {
    use crate::point_scan::StartPanel;
    let mut workflow = panels_on(StartPanel::Menu(Kind::Media));
    reach(&mut workflow, From::KeyboardOnItsOwn);
    assert_eq!(
        workflow.keyboard_close_to(),
        crate::scan_keyboard::CloseTo::Home
    );
    let mut config = workflow.point.config.clone();
    config.start_panel = StartPanel::Mouse;
    workflow.apply_config(config, false);
    assert!(workflow
        .frame()
        .tiles
        .iter()
        .any(|tile| tile.text == "Close to\nMouse"));
}

#[test]
fn a_switch_that_opens_the_start_page_in_panels_reaches_the_start_page() {
    use crate::point_scan::StartPanel;
    for (mode, expected) in [
        (ControlMode::Mouse, Place::Menu(Kind::Media)),
        // In point scanning, Media is any menu opened from Home.
        (ControlMode::Point, Place::Home),
    ] {
        let mut workflow = scanning_in(mode, StartWith::Home);
        workflow.point.config.start_panel = StartPanel::Menu(Kind::Media);
        workflow
            .open_for_switch(&TrialTarget::Menu { menu: Kind::Media })
            .unwrap();
        happen(&mut workflow, Event::Acts);
        assert_eq!(place(&workflow), expected, "{mode:?}");
    }
    // The editor's Try it opens it as any menu chosen from Home.
    let mut workflow = scanning_in(ControlMode::Mouse, StartWith::Home);
    workflow.point.config.start_panel = StartPanel::Menu(Kind::Media);
    workflow
        .open_for_trial(&TrialTarget::Menu { menu: Kind::Media })
        .unwrap();
    happen(&mut workflow, Event::Acts);
    assert_eq!(place(&workflow), Place::Home);
}

#[test]
fn a_page_opened_from_the_start_pages_keyboard_leads_back_to_the_start_page() {
    use crate::point_scan::StartPanel;
    let editing = PanelAction::OpenPanel {
        panel: crate::panel_actions::BuiltInPanel::Menu(Kind::Editing),
    };
    let mut workflow = panels_on(StartPanel::Custom("mine".into()));
    workflow.selected(Item::Keyboard);
    workflow.execution_succeeded();
    workflow.panel_action(editing.clone(), TileOrigin::Added(ExtraTarget::Keyboard));
    assert_eq!(place(&workflow), Place::Menu(Kind::Editing));
    happen(&mut workflow, Event::Acts);
    assert_eq!(place(&workflow), Place::Panel);
    // Back from the page leads to the start page too.
    workflow.selected(Item::Keyboard);
    workflow.execution_succeeded();
    workflow.panel_action(editing.clone(), TileOrigin::Added(ExtraTarget::Keyboard));
    happen(&mut workflow, Event::Back);
    assert_eq!(place(&workflow), Place::Panel);
    // From a keyboard opened anywhere else, the page leads to Home.
    let mut workflow = panels_on(StartPanel::Custom("mine".into()));
    reach(&mut workflow, From::KeyboardFromHome);
    workflow.panel_action(editing, TileOrigin::Added(ExtraTarget::Keyboard));
    happen(&mut workflow, Event::Acts);
    assert_eq!(place(&workflow), Place::Home);
}
