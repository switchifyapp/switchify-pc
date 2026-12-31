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
    scanning(&Config {
        control_mode: mode,
        start_with,
        ..Config::default()
    })
}

/// A workflow for `config` with those two panels and a known pointer.
fn scanning(config: &Config) -> Workflow {
    let mut workflow = workflow_on(config, SCREEN);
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

/// Line only or Grid then line, chosen anywhere but Home, starts a point
/// scan. That scan is in Point scanning whichever mode the tile was chosen
/// in, as one started with the Point scanning tile is.
#[test]
fn a_point_scan_restarted_from_a_panel_is_in_point_scanning() {
    use crate::scan_keyboard::CloseTo;
    for from in [From::MousePanel, From::MorePage, From::KeyboardFromMouse] {
        let mut workflow = scanning_in(ControlMode::Mouse, StartWith::LastMode);
        reach(&mut workflow, from);
        assert_eq!(workflow.control_mode(), ControlMode::Mouse, "{from:?}");
        let config = workflow.point.config.clone();
        workflow.apply_config(config, true);
        assert_eq!(place(&workflow), Place::Point, "{from:?}");
        assert_eq!(workflow.control_mode(), ControlMode::Point, "{from:?}");
        // A keyboard opened from the point that was chosen closes back to
        // point scanning, not to the mouse panel.
        workflow.open(Kind::Actions);
        workflow.selected(Item::Keyboard);
        workflow.execution_succeeded();
        assert_eq!(
            workflow.keyboard_close_to(),
            CloseTo::PointScanning,
            "{from:?}"
        );
        happen(&mut workflow, Event::KeyboardClosed);
        assert_eq!(place(&workflow), Place::Point, "{from:?}");
    }
}

/// With a panel kept on screen the settings name the mode every scan starts
/// in, and the restarted scan is still in Point scanning.
#[test]
fn a_point_scan_restarted_from_a_kept_panel_is_in_point_scanning() {
    let config = keeping(crate::point_scan::StartPanel::Mouse);
    let mut session = resting(&config, None);
    assert_eq!(session.technique.control_mode(), ControlMode::Mouse);
    session.technique.apply_config(config.point(), true);
    assert_eq!(place(&session.technique), Place::Point);
    assert_eq!(session.technique.control_mode(), ControlMode::Point);
}

/// Chosen from Home, or from a page opened from it, the setting is saved for
/// the next point scan. No scan starts, so the mode stays as it was.
#[test]
fn line_or_grid_chosen_from_home_leaves_the_mode_as_it_was() {
    for from in [From::Home, From::HomeMenu, From::HomePanel] {
        let mut workflow = scanning_in(ControlMode::Mouse, StartWith::Home);
        reach(&mut workflow, from);
        let before = place(&workflow);
        let config = workflow.point.config.clone();
        workflow.apply_config(config, true);
        assert_eq!(place(&workflow), before, "{from:?}");
        assert_eq!(workflow.control_mode(), ControlMode::Mouse, "{from:?}");
    }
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

// A panel kept on screen between scans.

/// Settings that keep `panel` on screen, scanning four steps a second.
fn keeping(panel: crate::point_scan::StartPanel) -> Config {
    let mut config = Config {
        start_panel: panel,
        block_interval_ms: 250,
        ..Config::default()
    };
    config.scan_preferences.keep_panel_on_screen = true;
    config
}

/// The session the runtime makes when no scan is running and a panel is
/// kept on screen: a new one, with what the one before left behind, resting.
fn resting(config: &Config, previous: Option<&Session<Workflow>>) -> Session<Workflow> {
    let mut session = Session::new(scanning(config), config.automatic);
    if let Some(previous) = previous {
        assert!(!previous.active());
        session.technique.resume_from(&previous.technique);
    }
    assert!(session.rest());
    session
}

/// Whether anything on the panel is highlighted for Select.
fn highlighted_anywhere(workflow: &Workflow) -> bool {
    workflow
        .frame()
        .tiles
        .iter()
        .any(|tile| tile.selected || tile.style.is_some_and(|style| style.row_scan.is_some()))
}

#[test]
fn a_kept_panel_rests_on_the_start_panel_without_a_highlight_until_select() {
    use crate::point_scan::StartPanel;
    use WorkflowPhase::{KeyboardSuspended, MenuSuspended, MouseSuspended};
    for (panel, expected, waiting) in [
        (StartPanel::Mouse, Place::MousePanel, MouseSuspended),
        (StartPanel::Keyboard, Place::Keyboard, KeyboardSuspended),
        (StartPanel::Menu(Kind::Home), Place::Home, MenuSuspended),
        (
            StartPanel::Menu(Kind::Media),
            Place::Menu(Kind::Media),
            MenuSuspended,
        ),
        (
            StartPanel::Custom("mine".into()),
            Place::Panel,
            MenuSuspended,
        ),
        // A panel that is gone, or has no way back to Home, gives way to Home.
        (
            StartPanel::Custom("gone".into()),
            Place::Home,
            MenuSuspended,
        ),
        (
            StartPanel::Custom("stuck".into()),
            Place::Home,
            MenuSuspended,
        ),
    ] {
        let waiting = Phase::Workflow(waiting);
        let mut session = resting(&keeping(panel.clone()), None);
        assert!(session.active(), "{panel:?}");
        let workflow = &mut session.technique;
        assert_eq!(place(workflow), expected, "{panel:?}");
        assert_eq!(workflow.phase(), waiting, "{panel:?}");
        assert_eq!(workflow.error, None, "{panel:?}");
        let shown = workflow.frame().tiles;
        assert!(!shown.is_empty(), "{panel:?}");
        assert!(!highlighted_anywhere(workflow), "{panel:?}");
        // Nothing moves while it rests, however long that is.
        for _ in 0..40 {
            session.tick(250, false);
        }
        assert_eq!(session.technique.frame().tiles, shown, "{panel:?}");
        // Select starts the scan from the beginning and chooses nothing.
        assert_eq!(session.action(Action::Select), None, "{panel:?}");
        let workflow = &mut session.technique;
        assert_eq!(place(workflow), expected, "{panel:?}");
        assert_ne!(workflow.phase(), waiting, "{panel:?}");
        assert!(highlighted_anywhere(workflow), "{panel:?}");
    }
    // The scan Select started moves by itself.
    let mut session = resting(&keeping(StartPanel::Menu(Kind::Media)), None);
    session.action(Action::Select);
    let first = session.technique.frame().tiles;
    session.tick(250, false);
    assert_ne!(session.technique.frame().tiles, first);
}

#[test]
fn a_kept_panel_scanned_by_hand_opens_with_its_highlight() {
    use crate::point_scan::StartPanel;
    for panel in [
        StartPanel::Mouse,
        StartPanel::Keyboard,
        StartPanel::Menu(Kind::Media),
    ] {
        let mut config = keeping(panel.clone());
        config.automatic = false;
        let mut session = resting(&config, None);
        // Waiting for Select would ignore Next and Previous.
        assert!(highlighted_anywhere(&session.technique), "{panel:?}");
        let first = session.technique.frame().tiles;
        assert_eq!(session.action(Action::Next), None, "{panel:?}");
        assert_ne!(session.technique.frame().tiles, first, "{panel:?}");
    }
}

#[test]
fn a_scan_that_ends_goes_back_to_the_kept_panel() {
    use crate::point_scan::StartPanel;
    let config = keeping(StartPanel::Menu(Kind::Media));
    let waiting = Phase::Workflow(WorkflowPhase::MenuSuspended);
    type End = fn(&mut Session<Workflow>);
    let ends: [(&str, End); 4] = [
        ("Close menu", |session| {
            session.action(Action::Select);
            happen(&mut session.technique, Event::Close);
        }),
        ("a click at a chosen point", |session| {
            session.action(Action::OpenPoint);
            session.technique.open(Kind::Actions);
            assert!(session.technique.selected(Item::LeftClick).is_some());
        }),
        ("a point scan left alone", |session| {
            session.action(Action::OpenPoint);
            for _ in 0..4000 {
                session.tick(250, false);
                if session.technique.finished() {
                    break;
                }
            }
        }),
        ("Open Switchify", |session| {
            session.action(Action::Select);
            assert_eq!(
                session.technique.selected(Item::Switchify),
                Some(Request::OpenSwitchify)
            );
        }),
    ];
    for (name, end) in ends {
        let mut session = resting(&config, None);
        end(&mut session);
        // The runtime asks for what is left to run, which ends the session.
        session.take_selection();
        assert!(!session.active(), "{name}");
        assert_eq!(place(&session.technique), Place::Idle, "{name}");
        let next = resting(&config, Some(&session));
        assert!(next.active(), "{name}");
        assert_eq!(place(&next.technique), Place::Menu(Kind::Media), "{name}");
        assert_eq!(next.technique.phase(), waiting, "{name}");
        // A point that was used asks for no point scan by itself.
        assert!(!next.technique.resume, "{name}");
    }
}

#[test]
fn a_setting_changed_in_a_point_scan_leaves_it_one_with_a_panel_kept() {
    use crate::{point_scan::StartPanel, scan_keyboard::CloseTo};
    for panel in [StartPanel::Mouse, StartPanel::Menu(Kind::Media)] {
        let mut config = keeping(panel.clone());
        let mut session = resting(&config, None);
        session.action(Action::OpenPoint);
        // A keyboard opened from a chosen point closes back to point scanning.
        session.technique.open(Kind::Actions);
        session.technique.selected(Item::Keyboard);
        session.technique.execution_succeeded();
        assert_eq!(place(&session.technique), Place::Keyboard, "{panel:?}");
        assert_eq!(
            session.technique.keyboard_close_to(),
            CloseTo::PointScanning,
            "{panel:?}"
        );
        // A setting chosen there, such as Show numbers, is applied to the
        // scan with the settings every scan starts from.
        config.keyboard_number_line = !config.keyboard_number_line;
        session.technique.apply_config(config.point(), false);
        assert_eq!(
            session.technique.control_mode(),
            ControlMode::Point,
            "{panel:?}"
        );
        assert_eq!(
            session.technique.keyboard_close_to(),
            CloseTo::PointScanning,
            "{panel:?}"
        );
        happen(&mut session.technique, Event::KeyboardClosed);
        assert_eq!(place(&session.technique), Place::Point, "{panel:?}");
    }
    // Without a panel kept, the mode saved with the settings is the scan's.
    let mut config = Config::default();
    let mut workflow = scanning(&config);
    assert_eq!(workflow.control_mode(), ControlMode::Point);
    config.control_mode = ControlMode::Mouse;
    workflow.apply_config(config.point(), false);
    assert_eq!(workflow.control_mode(), ControlMode::Mouse);
}

#[test]
fn keeping_a_panel_starts_every_scan_on_it_whatever_was_saved() {
    use crate::point_scan::StartPanel;
    for (mode, start_with) in [
        (ControlMode::Point, StartWith::Home),
        (ControlMode::Point, StartWith::LastMode),
        (ControlMode::Mouse, StartWith::Home),
    ] {
        let mut config = keeping(StartPanel::Menu(Kind::Media));
        config.control_mode = mode;
        config.start_with = start_with;
        assert_eq!(config.point().control_mode, ControlMode::Mouse);
        assert_eq!(config.point().start_with, StartWith::LastMode);
        // What was saved is kept for when the panel is no longer kept on screen.
        assert_eq!((config.control_mode, config.start_with), (mode, start_with));
        // A Select that finds no scan running, as when the panel could not
        // be shown, scans the start panel at once.
        let mut session = Session::new(scanning(&config), true);
        assert_eq!(session.action(Action::Select), None);
        assert_eq!(place(&session.technique), Place::Menu(Kind::Media));
        assert_eq!(
            session.technique.phase(),
            Phase::Workflow(WorkflowPhase::Menu)
        );
        // A keyboard a switch opens with nothing else open closes to Home,
        // not to a point scan.
        let mut session = Session::new(scanning(&config), true);
        assert_eq!(
            session.action(Action::OpenKeyboard),
            Some(Request::OpenKeyboard)
        );
        session.technique.execution_succeeded();
        happen(&mut session.technique, Event::KeyboardClosed);
        assert_eq!(place(&session.technique), Place::Home);
        config.scan_preferences.keep_panel_on_screen = false;
        assert_eq!(config.point().control_mode, mode);
        assert_eq!(config.point().start_with, start_with);
    }
}

#[test]
fn a_phone_joining_or_leaving_starts_no_scan_on_a_resting_panel() {
    use crate::point_scan::StartPanel;
    for (panel, expected) in [
        (StartPanel::Mouse, Place::MousePanel),
        (StartPanel::Keyboard, Place::Keyboard),
        (StartPanel::Menu(Kind::Media), Place::Menu(Kind::Media)),
    ] {
        let mut session = resting(&keeping(panel.clone()), None);
        let waiting = session.technique.phase();
        assert!(session.technique.retain_panel(), "{panel:?}");
        assert_eq!(place(&session.technique), expected, "{panel:?}");
        assert_eq!(session.technique.phase(), waiting, "{panel:?}");
        // A panel that hid while resting stays hidden and still rests.
        session.action(Action::HidePanel);
        assert!(session.technique.retain_panel(), "{panel:?}");
        assert!(session.technique.frame().tiles.is_empty(), "{panel:?}");
        assert_eq!(session.action(Action::Select), None, "{panel:?}");
        assert_eq!(session.technique.phase(), waiting, "{panel:?}");
        // Once a switch has started the scan it is kept as any open panel
        // is, scanning for the next source.
        assert_eq!(session.action(Action::Select), None, "{panel:?}");
        assert_ne!(session.technique.phase(), waiting, "{panel:?}");
        assert!(session.technique.retain_panel(), "{panel:?}");
        assert_eq!(place(&session.technique), expected, "{panel:?}");
        assert_ne!(session.technique.phase(), waiting, "{panel:?}");
    }
}

#[test]
fn a_resting_panel_shrinks_unused_and_comes_back_resting() {
    use crate::point_scan::StartPanel;
    const HIDE_AFTER_MS: u64 = 5000;
    let mut config = keeping(StartPanel::Menu(Kind::Media));
    config.scan_preferences.hide_panels = true;
    config.scan_preferences.hide_panel_after_ms = HIDE_AFTER_MS;
    let waiting = Phase::Workflow(WorkflowPhase::MenuSuspended);
    let mut session = resting(&config, None);
    for _ in 0..HIDE_AFTER_MS / 250 - 1 {
        session.tick(250, false);
    }
    let shown = session.technique.frame().tiles;
    session.tick(250, false);
    assert_eq!(session.technique.frame().tiles.len(), 1);
    // The switch that brings it back starts no scan.
    assert_eq!(session.action(Action::Select), None);
    assert_eq!(session.technique.frame().tiles, shown);
    assert_eq!(session.technique.phase(), waiting);
    assert!(!highlighted_anywhere(&session.technique));
    // Nor does a touch on its icon.
    session.technique.point.config.touch_panels = true;
    for _ in 0..HIDE_AFTER_MS / 250 {
        session.tick(250, false);
    }
    let icon = session.technique.frame().tiles[0].rect;
    assert_eq!(session.touched((icon.x, icon.y)), Some(None));
    assert_eq!(session.technique.frame().tiles, shown);
    assert_eq!(session.technique.phase(), waiting);
    assert!(session.technique.resting);
    // The next one does.
    assert_eq!(session.action(Action::Select), None);
    assert_eq!(
        session.technique.phase(),
        Phase::Workflow(WorkflowPhase::Menu)
    );
}

#[test]
fn a_touch_chooses_from_a_resting_panel() {
    use crate::point_scan::StartPanel;
    let mut config = keeping(StartPanel::Custom("mine".into()));
    let save = || {
        let keys = PanelAction::Key {
            keys: vec!["Ctrl".into(), "S".into()],
            repeat: false,
            hold: false,
        };
        board(
            "mine",
            "Mine",
            vec![vec![("Save", keys), ("Back", PanelAction::Back)]],
        )
    };
    let waiting = Phase::Workflow(WorkflowPhase::MenuSuspended);
    let mut session = resting(&config, None);
    session.technique.set_panels(vec![save()]);
    // Without the setting the resting panel passes touches through.
    assert_eq!(touch_tile(&mut session, "Save"), None);
    assert_eq!(session.technique.phase(), waiting);
    config.scan_preferences.touch_panels = true;
    let mut session = resting(&config, None);
    session.technique.set_panels(vec![save()]);
    assert_eq!(session.technique.phase(), waiting);
    assert_eq!(
        touch_tile(&mut session, "Save"),
        Some(Request::Press(press(&["Ctrl", "S"])))
    );
    // The panel stays open after its action, as it does for a switch.
    assert!(session.active());
    assert_eq!(place(&session.technique), Place::Panel);
    // The scan it started is kept through a change of switch source.
    assert!(session.technique.retain_panel());
    assert_eq!(
        session.technique.phase(),
        Phase::Workflow(WorkflowPhase::Menu)
    );
    // A touch is use even where the panel waits again after it: one that
    // sent a key, and one that opened another page.
    config.scan_preferences.next_scan = crate::scan_preferences::NextScan::Wait;
    let media = PanelAction::OpenPanel {
        panel: crate::panel_actions::BuiltInPanel::Menu(Kind::Media),
    };
    let linked = || {
        let keys = PanelAction::Key {
            keys: vec!["Ctrl".into(), "S".into()],
            repeat: false,
            hold: false,
        };
        let cells = vec![("Save", keys), ("Media", media.clone())];
        board(
            "mine",
            "Mine",
            vec![cells, vec![("Back", PanelAction::Back)]],
        )
    };
    let mut session = resting(&config, None);
    session.technique.set_panels(vec![linked()]);
    assert!(touch_tile(&mut session, "Save").is_some());
    session.technique.execution_succeeded();
    assert_eq!(session.technique.phase(), waiting);
    assert!(!session.technique.resting);
    let mut session = resting(&config, None);
    session.technique.set_panels(vec![linked()]);
    assert_eq!(touch_tile(&mut session, "Media"), None);
    assert_eq!(place(&session.technique), Place::Menu(Kind::Media));
    assert_eq!(session.technique.phase(), waiting);
    assert!(!session.technique.resting);
    // The page it opened is the one a new switch source finds.
    assert!(session.technique.retain_panel());
    assert_eq!(place(&session.technique), Place::Menu(Kind::Media));
    // So is a page of the keyboard, which a touch changes in place.
    let labels = |session: &Session<Workflow>| -> Vec<String> {
        let tiles = session.technique.frame().tiles;
        tiles.into_iter().map(|tile| tile.text).collect()
    };
    config.start_panel = StartPanel::Keyboard;
    let mut session = resting(&config, None);
    let letters = labels(&session);
    assert_eq!(touch_tile(&mut session, "Symbols"), None);
    let symbols = labels(&session);
    assert_ne!(symbols, letters);
    assert_eq!(
        session.technique.phase(),
        Phase::Workflow(WorkflowPhase::KeyboardSuspended)
    );
    assert!(!session.technique.resting);
    assert!(session.technique.retain_panel());
    assert_eq!(labels(&session), symbols);
}

#[test]
fn a_resting_panel_follows_edits_and_a_deleted_one_gives_way_to_home() {
    use crate::point_scan::StartPanel;
    let waiting = Phase::Workflow(WorkflowPhase::MenuSuspended);
    let mut session = resting(&keeping(StartPanel::Custom("mine".into())), None);
    let renamed = board(
        "mine",
        "Mine",
        vec![vec![
            ("Paste", PanelAction::Back),
            ("Back", PanelAction::Back),
        ]],
    );
    session.technique.set_panels(vec![renamed]);
    assert_eq!(place(&session.technique), Place::Panel);
    assert!(session
        .technique
        .frame()
        .tiles
        .iter()
        .any(|tile| tile.text == "Paste"));
    assert_eq!(session.technique.phase(), waiting);
    session.technique.set_panels(vec![]);
    assert_eq!(place(&session.technique), Place::Home);
    assert_eq!(session.technique.phase(), waiting);
    assert!(!highlighted_anywhere(&session.technique));
    // A shrunk one stays an icon, and becomes that of the panel in its place.
    session.technique.hide_unused_panel();
    let icon = |session: &Session<Workflow>| {
        let tiles = session.technique.frame().tiles;
        assert_eq!(tiles.len(), 1);
        tiles[0].style.unwrap().icon
    };
    assert_eq!(icon(&session), Some("House"));
    let mine = board("mine", "Mine", vec![vec![("Back", PanelAction::Back)]]);
    session.technique.set_panels(vec![mine]);
    assert_eq!(icon(&session), Some("PanelsTopLeft"));
    session.technique.set_panels(vec![]);
    assert_eq!(icon(&session), Some("House"));
    session.action(Action::Select);
    assert_eq!(session.technique.phase(), waiting);
    // Still resting, so a phone joining starts no scan on Home either.
    assert!(session.technique.retain_panel());
    assert_eq!(session.technique.phase(), waiting);
    // A panel with no way back to Home gives way to it too, and takes its
    // place again once it has one. A hidden panel stays hidden through both.
    let stuck = || board("mine", "Mine", vec![vec![("Paste", PanelAction::Close)]]);
    let fixed = || board("mine", "Mine", vec![vec![("Back", PanelAction::Back)]]);
    for hidden in [false, true] {
        let mut session = resting(&keeping(StartPanel::Custom("mine".into())), None);
        if hidden {
            session.action(Action::HidePanel);
        }
        for (panel, expected) in [(stuck(), Place::Home), (fixed(), Place::Panel)] {
            session.technique.set_panels(vec![panel]);
            assert_eq!(place(&session.technique), expected, "{hidden}");
            assert_eq!(session.technique.frame().tiles.is_empty(), hidden);
        }
        // Brought back, it is still waiting for Select.
        if hidden {
            assert_eq!(session.action(Action::Select), None);
        }
        assert_eq!(session.technique.phase(), waiting, "{hidden}");
        assert!(!highlighted_anywhere(&session.technique), "{hidden}");
    }
    // Once a switch has started the scan, an edit leaves Home where the
    // user is, as it does for any open page.
    let mut session = resting(&keeping(StartPanel::Custom("mine".into())), None);
    session.technique.set_panels(vec![stuck()]);
    session.action(Action::Select);
    session.technique.set_panels(vec![fixed()]);
    assert_eq!(place(&session.technique), Place::Home);
    assert_eq!(
        session.technique.phase(),
        Phase::Workflow(WorkflowPhase::Menu)
    );
}

/// A phone taking over the switches, as the runtime does it: the panel is
/// kept, then told which phone can be disconnected.
fn phone_joins(workflow: &mut Workflow) {
    assert!(workflow.retain_panel());
    workflow.set_remote_scanning("phone", &[]);
}

#[test]
fn a_phone_taking_over_leaves_a_resting_home_waiting_with_its_disconnect_tile() {
    use crate::point_scan::StartPanel;
    let waiting = Phase::Workflow(WorkflowPhase::MenuSuspended);
    let disconnects = |workflow: &Workflow| {
        workflow
            .frame()
            .tiles
            .iter()
            .any(|tile| tile.text == Item::Disconnect.label())
    };
    // Home is kept on screen when it is chosen, and in place of a panel
    // that is gone or has no way back to it.
    for panel in [
        StartPanel::Menu(Kind::Home),
        StartPanel::Custom("gone".into()),
        StartPanel::Custom("stuck".into()),
    ] {
        let mut session = resting(&keeping(panel.clone()), None);
        assert!(!disconnects(&session.technique), "{panel:?}");
        phone_joins(&mut session.technique);
        let workflow = &mut session.technique;
        assert_eq!(place(workflow), Place::Home, "{panel:?}");
        assert!(disconnects(workflow), "{panel:?}");
        assert_eq!(workflow.phase(), waiting, "{panel:?}");
        assert!(!highlighted_anywhere(workflow), "{panel:?}");
        let shown = workflow.frame().tiles;
        for _ in 0..40 {
            session.tick(250, false);
        }
        assert_eq!(session.technique.frame().tiles, shown, "{panel:?}");
        // The phone leaving takes the tile away and starts no scan either.
        assert!(session.technique.retain_panel(), "{panel:?}");
        assert!(!disconnects(&session.technique), "{panel:?}");
        assert_eq!(session.technique.phase(), waiting, "{panel:?}");
        // Select then scans Home for whichever source presses it.
        phone_joins(&mut session.technique);
        assert_eq!(session.action(Action::Select), None, "{panel:?}");
        assert_eq!(
            session.technique.phase(),
            Phase::Workflow(WorkflowPhase::Menu),
            "{panel:?}"
        );
    }
    // A Home that hid while resting stays hidden and waiting.
    let mut session = resting(&keeping(StartPanel::Menu(Kind::Home)), None);
    session.action(Action::HidePanel);
    phone_joins(&mut session.technique);
    assert!(session.technique.frame().tiles.is_empty());
    assert_eq!(session.action(Action::Select), None);
    assert_eq!(session.technique.phase(), waiting);
    // A Home that a switch is scanning starts again for the phone, as ever.
    let mut session = resting(&keeping(StartPanel::Menu(Kind::Home)), None);
    session.action(Action::Select);
    phone_joins(&mut session.technique);
    assert_eq!(
        session.technique.phase(),
        Phase::Workflow(WorkflowPhase::Menu)
    );
}

#[test]
fn a_switch_a_waiting_panel_ignores_leaves_it_resting() {
    use crate::point_scan::StartPanel;
    for (panel, expected) in [
        (StartPanel::Mouse, Place::MousePanel),
        (StartPanel::Keyboard, Place::Keyboard),
        (StartPanel::Menu(Kind::Home), Place::Home),
        (StartPanel::Menu(Kind::Media), Place::Menu(Kind::Media)),
    ] {
        for ignored in [Action::Next, Action::Back, Action::Reverse] {
            let name = format!("{panel:?} {ignored:?}");
            let mut session = resting(&keeping(panel.clone()), None);
            let waiting = session.technique.phase();
            let shown = session.technique.frame().tiles;
            assert_eq!(session.action(ignored), None, "{name}");
            assert_eq!(session.technique.frame().tiles, shown, "{name}");
            phone_joins(&mut session.technique);
            assert_eq!(place(&session.technique), expected, "{name}");
            assert_eq!(session.technique.phase(), waiting, "{name}");
            assert!(!highlighted_anywhere(&session.technique), "{name}");
        }
    }
    // Scanned by hand, Next moves the highlight, so the panel is in use and
    // is kept as any open panel is.
    let mut config = keeping(StartPanel::Keyboard);
    config.automatic = false;
    let mut session = resting(&config, None);
    assert!(session.technique.resting);
    session.action(Action::Next);
    assert!(!session.technique.resting);
    // Hiding it and bringing it back is not use.
    let mut session = resting(&config, None);
    session.action(Action::HidePanel);
    assert!(session.technique.resting);
    session.action(Action::Select);
    assert!(session.technique.resting);
    assert!(!session.technique.frame().tiles.is_empty());
    // A switch that opens another panel is use, even where that panel
    // waits too: a phone joining leaves it open.
    let mut config = keeping(StartPanel::Mouse);
    config.scan_preferences.next_scan = crate::scan_preferences::NextScan::Wait;
    let mut session = resting(&config, None);
    session.action(Action::OpenMenu(Kind::Home));
    assert_eq!(place(&session.technique), Place::Home);
    assert_eq!(
        session.technique.phase(),
        Phase::Workflow(WorkflowPhase::MenuSuspended)
    );
    assert!(!session.technique.resting);
    phone_joins(&mut session.technique);
    assert_eq!(place(&session.technique), Place::Home);
    // A switch that opens the hidden panel again is use of it.
    let mut config = keeping(StartPanel::Menu(Kind::Media));
    config.automatic = false;
    let mut session = resting(&config, None);
    session.action(Action::HidePanel);
    assert!(session.technique.resting);
    session.action(Action::OpenMenu(Kind::Media));
    assert_eq!(place(&session.technique), Place::Menu(Kind::Media));
    assert!(!session.technique.resting);
}

#[test]
fn a_switch_that_opens_the_hidden_resting_panel_starts_its_scan() {
    use crate::point_scan::StartPanel;
    const HIDE_AFTER_MS: u64 = 5000;
    let scanning = Phase::Workflow(WorkflowPhase::Menu);
    for (kind, expected) in [
        (Kind::Home, Place::Home),
        (Kind::Media, Place::Menu(Kind::Media)),
    ] {
        for by_inactivity in [false, true] {
            let name = format!("{kind:?} inactivity {by_inactivity}");
            let mut config = keeping(StartPanel::Menu(kind));
            config.scan_preferences.hide_panels = true;
            config.scan_preferences.hide_panel_after_ms = HIDE_AFTER_MS;
            let mut session = resting(&config, None);
            if by_inactivity {
                for _ in 0..HIDE_AFTER_MS / 250 {
                    session.tick(250, false);
                }
            } else {
                assert_eq!(session.action(Action::HidePanel), None, "{name}");
            }
            let drawn = session.technique.frame().tiles.len();
            assert_eq!(drawn, usize::from(by_inactivity), "{name}");
            assert!(session.technique.resting, "{name}");
            // The panel's own switch brings it back scanning, as it does
            // when the panel is showing.
            assert_eq!(session.action(Action::OpenMenu(kind)), None, "{name}");
            assert_eq!(place(&session.technique), expected, "{name}");
            assert_eq!(session.technique.phase(), scanning, "{name}");
            assert!(!session.technique.resting, "{name}");
            // So a phone joining leaves it scanning, and so does an edit.
            phone_joins(&mut session.technique);
            assert_eq!(place(&session.technique), expected, "{name}");
            assert_eq!(session.technique.phase(), scanning, "{name}");
            session.technique.set_panels(Vec::new());
            assert_eq!(session.technique.phase(), scanning, "{name}");
        }
    }
}

#[test]
fn a_kept_panel_whose_scan_stopped_again_goes_on_waiting_for_a_phone() {
    use crate::point_scan::StartPanel;
    /// Starts the scan and chooses nothing, so it stops at its pass limit.
    fn scan_to_the_pass_limit(session: &mut Session<Workflow>, waiting: &Phase) {
        assert_eq!(session.action(Action::Select), None);
        assert_ne!(&session.technique.phase(), waiting);
        for _ in 0..4000 {
            session.tick(250, false);
            if &session.technique.phase() == waiting {
                return;
            }
        }
        panic!("the scan never stopped");
    }
    for (panel, expected) in [
        (StartPanel::Mouse, Place::MousePanel),
        (StartPanel::Keyboard, Place::Keyboard),
        (StartPanel::Menu(Kind::Home), Place::Home),
        (StartPanel::Menu(Kind::Media), Place::Menu(Kind::Media)),
    ] {
        let mut session = resting(&keeping(panel.clone()), None);
        let waiting = session.technique.phase();
        scan_to_the_pass_limit(&mut session, &waiting);
        // It has been used, so it is not resting, but it waits all the same.
        assert!(!session.technique.resting, "{panel:?}");
        for _ in 0..2 {
            phone_joins(&mut session.technique);
            assert_eq!(place(&session.technique), expected, "{panel:?}");
            assert_eq!(session.technique.phase(), waiting, "{panel:?}");
            assert!(!highlighted_anywhere(&session.technique), "{panel:?}");
            let shown = session.technique.frame().tiles;
            for _ in 0..40 {
                session.tick(250, false);
            }
            assert_eq!(session.technique.frame().tiles, shown, "{panel:?}");
            // The phone leaving starts no scan either, nor does it joining again.
            assert!(session.technique.retain_panel(), "{panel:?}");
            assert_eq!(session.technique.phase(), waiting, "{panel:?}");
        }
        assert_eq!(session.action(Action::Select), None, "{panel:?}");
        assert_ne!(session.technique.phase(), waiting, "{panel:?}");
    }
    // The kept panel is told by what is on screen, not by how it was
    // reached: left for Home and opened again, it still waits.
    for (panel, reopen, expected) in [
        (StartPanel::Mouse, Action::OpenMouse, Place::MousePanel),
        (StartPanel::Keyboard, Action::OpenKeyboard, Place::Keyboard),
        (
            StartPanel::Menu(Kind::Media),
            Action::OpenMenu(Kind::Media),
            Place::Menu(Kind::Media),
        ),
    ] {
        let mut session = resting(&keeping(panel.clone()), None);
        let waiting = session.technique.phase();
        session.action(Action::OpenMenu(Kind::Home));
        assert_eq!(place(&session.technique), Place::Home, "{panel:?}");
        if session.action(reopen).is_some() {
            session.technique.execution_succeeded();
        }
        assert_eq!(place(&session.technique), expected, "{panel:?}");
        for _ in 0..4000 {
            session.tick(250, false);
            if session.technique.phase() == waiting {
                break;
            }
        }
        phone_joins(&mut session.technique);
        assert_eq!(place(&session.technique), expected, "{panel:?}");
        assert_eq!(session.technique.phase(), waiting, "{panel:?}");
        assert!(!highlighted_anywhere(&session.technique), "{panel:?}");
    }
    // A kept panel deleted while it waits gives way to Home, which is then
    // the kept panel and waits too.
    let mut session = resting(&keeping(StartPanel::Custom("mine".into())), None);
    let waiting = session.technique.phase();
    scan_to_the_pass_limit(&mut session, &waiting);
    session.technique.set_panels(vec![]);
    assert_eq!(place(&session.technique), Place::Home);
    phone_joins(&mut session.technique);
    assert_eq!(place(&session.technique), Place::Home);
    assert_eq!(session.technique.phase(), waiting);
    assert!(!highlighted_anywhere(&session.technique));
    // Another page waiting at its pass limit is not the kept panel. It scans
    // again for the next source, as it does with no panel kept on screen.
    let mut session = resting(&keeping(StartPanel::Menu(Kind::Home)), None);
    session.action(Action::Select);
    session.technique.open(Kind::Media);
    let waiting = Phase::Workflow(WorkflowPhase::MenuSuspended);
    for _ in 0..4000 {
        session.tick(250, false);
        if session.technique.phase() == waiting {
            break;
        }
    }
    assert_eq!(session.technique.phase(), waiting);
    phone_joins(&mut session.technique);
    assert_eq!(place(&session.technique), Place::Menu(Kind::Media));
    assert_eq!(
        session.technique.phase(),
        Phase::Workflow(WorkflowPhase::Menu)
    );
    // So does the start panel itself when it is not kept on screen.
    let mut config = keeping(StartPanel::Menu(Kind::Media));
    config.scan_preferences.keep_panel_on_screen = false;
    config.control_mode = ControlMode::Mouse;
    config.start_with = StartWith::LastMode;
    let mut session = Session::new(scanning(&config), true);
    scan_to_the_pass_limit(&mut session, &waiting);
    assert_eq!(place(&session.technique), Place::Menu(Kind::Media));
    phone_joins(&mut session.technique);
    assert_eq!(
        session.technique.phase(),
        Phase::Workflow(WorkflowPhase::Menu)
    );
}

#[test]
fn a_used_point_says_the_next_select_resumes_the_mode_used_last() {
    use crate::scan_preferences::NextScan;
    // Home is where Select is set to start.
    let mut workflow = scanning_in(ControlMode::Point, StartWith::Home);
    assert!(!workflow.resumes_last_mode(), "nothing done");
    reach(&mut workflow, From::PointActions);
    assert!(!workflow.resumes_last_mode(), "a scan under way");
    happen(&mut workflow, Event::Acts);
    assert_eq!(place(&workflow), Place::Idle);
    assert!(workflow.resumes_last_mode());
    workflow.start();
    assert_eq!(place(&workflow), Place::Point);
    assert!(!workflow.resumes_last_mode(), "scanning again");
    // Closing the scan, with nothing done, starts afresh.
    reach(&mut workflow, From::PointActions);
    happen(&mut workflow, Event::Close);
    assert_eq!(place(&workflow), Place::Idle);
    assert!(!workflow.resumes_last_mode(), "closed");
    workflow.start();
    assert_eq!(place(&workflow), Place::Home);

    // A failure brings a menu back, so no Select is waiting to start a scan,
    // though the scan before it ended with an action.
    let mut workflow = scanning_in(ControlMode::Point, StartWith::Home);
    reach(&mut workflow, From::PointActions);
    happen(&mut workflow, Event::Acts);
    assert!(workflow.resumes_last_mode());
    happen(&mut workflow, Event::Fails);
    assert_ne!(place(&workflow), Place::Idle);
    assert!(!workflow.resumes_last_mode(), "a menu is open");

    // A scan that goes on by itself after an action is not waiting to resume.
    let mut config = Config::default();
    config.scan_preferences.point.next_scan = Some(NextScan::Automatic);
    let mut workflow = scanning(&config);
    reach(&mut workflow, From::PointActions);
    happen(&mut workflow, Event::Acts);
    assert_eq!(place(&workflow), Place::Point);
    assert!(!workflow.resumes_last_mode());
}

#[test]
fn a_kept_panel_that_refuses_a_switch_says_why_and_goes_on_waiting() {
    use crate::point_scan::StartPanel;
    let waiting = Phase::Workflow(WorkflowPhase::MenuSuspended);
    for (panel, place_kept, still_resting) in [
        // Home is where the reason shows, so a kept Home is still the
        // panel that was resting.
        (StartPanel::Menu(Kind::Home), Place::Home, true),
        // Any other kept panel gives way to Home, which is use of it.
        (
            StartPanel::Menu(Kind::Media),
            Place::Menu(Kind::Media),
            false,
        ),
    ] {
        let mut session = resting(&keeping(panel.clone()), None);
        assert_eq!(place(&session.technique), place_kept, "{panel:?}");
        assert_eq!(
            session.action(Action::OpenCustomPanel("gone".into())),
            None,
            "{panel:?}"
        );
        assert_eq!(place(&session.technique), Place::Home, "{panel:?}");
        assert_eq!(session.technique.error.as_deref(), Some(PANEL_GONE));
        assert_eq!(session.technique.phase(), waiting, "{panel:?}");
        assert_eq!(session.technique.resting, still_resting, "{panel:?}");
        // Next is not taken while the reason shows.
        assert_eq!(session.action(Action::Next), None, "{panel:?}");
        assert_eq!(session.technique.error.as_deref(), Some(PANEL_GONE));
        assert_eq!(session.technique.phase(), waiting, "{panel:?}");
        // Select clears it and Home scans: the panel is in use.
        assert_eq!(session.action(Action::Select), None, "{panel:?}");
        assert_eq!(session.technique.error, None, "{panel:?}");
        assert_eq!(
            session.technique.phase(),
            Phase::Workflow(WorkflowPhase::Menu),
            "{panel:?}"
        );
        assert!(!session.technique.resting, "{panel:?}");
        assert!(highlighted_anywhere(&session.technique), "{panel:?}");
    }
}
