//! Mouse clicks and touches on a scanned panel. A panel takes them on the
//! Settings item of its menu bar and, when tiles are chosen by touch, on the
//! whole panel or the icon it has shrunk to. The native panel hosts report
//! where a press and its release happened, in the scan engine's screen coordinates, and the scan tick,
//! which runs on the main thread with the app handle, acts on the click.
//! A press is kept with a sum of the tile it was made on, never the tile's
//! text, and is dropped when that tile is replaced, moves or goes away, so
//! it never chooses a tile that took another's place.
use crate::scanning::{ClickArea, FrameTile, Rect, TileRole};
use std::hash::{Hash, Hasher};
use std::sync::Mutex;

type Point = (f64, f64);

/// A press and the release that ended it, both on a part of a panel that
/// takes clicks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Click {
    pub pressed: Point,
    pub released: Point,
}

/// What a click on a panel chose.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Target {
    /// The Settings item on the menu bar.
    Settings,
    /// A tile of a panel that takes touches, touched at this point.
    Tile(Point),
}

/// What a click can land on: where a tile is and a sum of what it is. Only
/// the sum is kept, never the tile's text.
type Offer = (Rect, u64);

#[derive(Default)]
struct State {
    /// A press, and the tile under it when it was made.
    pressed: Option<(Point, Option<Offer>)>,
    /// A click, and the tile under its press when that was made.
    click: Option<(Click, Option<Offer>)>,
    /// The window of the panel on screen that takes touches on its tiles, if
    /// one does, and how far in from each corner it may be see-through.
    touch_area: Option<(Rect, f64)>,
    /// The tiles of the panel on screen, in the order they are drawn.
    offered: Vec<Offer>,
}

static STATE: Mutex<State> = Mutex::new(State {
    pressed: None,
    click: None,
    touch_area: None,
    offered: Vec::new(),
});

/// Sums up what a tile offers to a click on a panel that takes clicks on
/// `area`: what it says, what kind it is and its icon. The scan highlight
/// is left out, so a press lasts while the highlight moves.
fn offer(tile: &FrameTile, area: ClickArea, panel: u64) -> Offer {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    panel.hash(&mut hasher);
    std::mem::discriminant(&area).hash(&mut hasher);
    tile.text.hash(&mut hasher);
    let style = tile
        .style
        .map(|style| (std::mem::discriminant(&style.role), style.icon));
    style.hash(&mut hasher);
    (tile.rect, hasher.finish())
}

/// Sums up which panel `tiles` draw: its background, its name and which of
/// its pages is open. Two
/// panels can hold tiles that look alike in the same place and do different
/// things, so a tile is told apart by the panel it is on as well.
fn panel_of(tiles: &[FrameTile]) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for tile in tiles {
        let role = tile.style.map(|style| style.role);
        if matches!(
            role,
            Some(TileRole::Panel | TileRole::Title | TileRole::CurrentPage)
        ) {
            role.map(|role| std::mem::discriminant(&role))
                .hash(&mut hasher);
            for edge in [tile.rect.x, tile.rect.y, tile.rect.width, tile.rect.height] {
                edge.to_bits().hash(&mut hasher);
            }
            tile.text.hash(&mut hasher);
        }
    }
    hasher.finish()
}

/// The topmost of `offered` under `at`. Later tiles are drawn over earlier
/// ones.
fn under(offered: &[Offer], at: Point) -> Option<Offer> {
    offered
        .iter()
        .rev()
        .find(|(rect, _)| rect.contains(at))
        .copied()
}

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// A native host saw the mouse pressed at `at`, over a part of a panel that
/// takes clicks.
pub fn pressed(at: Point) {
    let mut state = state();
    state.pressed = Some((at, under(&state.offered, at)));
}

/// A native host saw the mouse released at `at`. Only a release that follows
/// a press is a click; a drag that ends over the panel is not.
pub fn released(at: Point) {
    let mut state = state();
    if let Some((pressed, tile)) = state.pressed.take() {
        state.click = Some((
            Click {
                pressed,
                released: at,
            },
            tile,
        ));
    }
}

/// The press ended somewhere that takes no clicks, or the panel went away,
/// so it is not a click.
pub fn cancelled() {
    state().pressed = None;
}

/// Drops a press or click not yet acted on. A switch was used, or the
/// user's panels were saved again: either can put tiles under a held press
/// that look just like the ones it was made on and do something else.
pub fn forget() {
    let mut state = state();
    state.pressed = None;
    state.click = None;
}

/// The click made since the last call, if there was one.
pub fn take_click() -> Option<Click> {
    state().click.take().map(|(click, _)| click)
}

/// What `click` chose on the panel drawn as `tiles`, which takes clicks on
/// `area`. A click chooses the topmost tile under the press, and only when
/// the release is on that tile too: a press dragged to another tile chooses
/// neither. Tiles are only chosen on a panel that takes touches, and the
/// background and the panel's name are never chosen.
pub fn target(tiles: &[FrameTile], area: ClickArea, click: Click) -> Option<Target> {
    if area == ClickArea::Absorb {
        return None;
    }
    // Later tiles are drawn over earlier ones.
    let tile = tiles
        .iter()
        .rev()
        .find(|tile| tile.rect.contains(click.pressed))?;
    if !tile.rect.contains(click.released) {
        return None;
    }
    match tile.style.map(|style| style.role) {
        Some(TileRole::MenuBar) => Some(Target::Settings),
        Some(TileRole::Panel | TileRole::Title) => None,
        _ => (area == ClickArea::Panel).then_some(Target::Tile(click.released)),
    }
}

/// Records the panel now on screen as `tiles`, so that a press is tied to
/// the tile it was made on and input observers can tell a touch on the panel
/// from input to another application. `None` once no panel is on screen.
pub fn shown(tiles: Option<(&[FrameTile], ClickArea)>) {
    let mut state = state();
    state.offered = tiles.map_or_else(Vec::new, |(tiles, area)| {
        let panel = panel_of(tiles);
        tiles.iter().map(|tile| offer(tile, area, panel)).collect()
    });
    // A press lasts only while the tile it was made on is still the one
    // there. Other tiles may change under it, as suggestions do.
    if let Some((at, tile)) = state.pressed {
        if tile.is_none() || under(&state.offered, at) != tile {
            state.pressed = None;
        }
    }
    if let Some((click, tile)) = state.click {
        if tile.is_none() || under(&state.offered, click.pressed) != tile {
            state.click = None;
        }
    }
    state.touch_area = tiles
        .filter(|(_, area)| *area != ClickArea::MenuBar)
        .and_then(|(tiles, area)| Some((area.rect(tiles)?.pixels(), CORNER * tiles[0].scale)));
}

/// Whether a mouse press or scroll at `at` lands on a panel that takes
/// touches. Such input reaches Switchify alone, never the application
/// being controlled.
pub fn touches_panel(at: Point) -> bool {
    state().touch_area.is_some_and(|(area, corner)| {
        let from_edge = |at: f64, start: f64, length: f64| (at - start).min(start + length - at);
        area.contains(at)
            && (from_edge(at.0, area.x, area.width) >= corner
                || from_edge(at.1, area.y, area.height) >= corner)
    })
}

/// A press in a corner the panel is rounded off by may reach the window
/// behind, so it is not counted as a touch on the panel.
const CORNER: f64 = crate::scan_tile::PANEL_RADIUS;

/// Where the menu bar sends the user: the Settings page of the main window.
pub const DESTINATION: &str = "settings";

/// Tests that drive the shared click state take this so they do not see each
/// other's presses.
#[cfg(test)]
pub(crate) static TEST_LOCK: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scanning::TileStyle;

    const BAR: Point = (290.0, 10.0);
    const KEY: Point = (20.0, 60.0);
    const OTHER_KEY: Point = (120.0, 60.0);
    const GAP: Point = (105.0, 60.0);

    fn tile(role: TileRole, rect: Rect) -> FrameTile {
        FrameTile {
            thickness: Default::default(),
            color: Default::default(),
            appearance: Default::default(),
            band: None,
            text: String::new(),
            rect,
            scale: 1.0,
            style: Some(TileStyle {
                icon: None,
                role,
                active: false,
                row_scan: None,
                strip: Default::default(),
            }),
            selected: false,
        }
    }
    fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }
    /// A panel at a negative origin has the same layout shifted, so the
    /// points above are given relative to it.
    fn panel(origin: Point) -> Vec<FrameTile> {
        let at = |x, y, width, height| rect(origin.0 + x, origin.1 + y, width, height);
        vec![
            tile(TileRole::Panel, at(0.0, 0.0, 320.0, 120.0)),
            tile(TileRole::Title, at(10.0, 0.0, 100.0, 28.0)),
            tile(TileRole::MenuBar, at(240.0, 4.0, 70.0, 20.0)),
            tile(TileRole::Utility, at(10.0, 40.0, 90.0, 40.0)),
            tile(TileRole::Character, at(110.0, 40.0, 90.0, 40.0)),
            tile(TileRole::Placeholder, at(210.0, 40.0, 90.0, 40.0)),
        ]
    }
    fn click(pressed: Point, released: Point) -> Click {
        Click { pressed, released }
    }

    #[test]
    fn a_release_after_a_press_is_one_click_with_both_points() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let _ = take_click();
        cancelled();
        assert_eq!(take_click(), None);
        released(BAR);
        assert_eq!(take_click(), None, "a drag released over the bar");
        pressed(KEY);
        released(OTHER_KEY);
        released(BAR);
        assert_eq!(
            take_click(),
            Some(click(KEY, OTHER_KEY)),
            "two releases in one tick are one click"
        );
        assert_eq!(take_click(), None);
        pressed(BAR);
        pressed(KEY);
        released(GAP);
        assert_eq!(take_click(), Some(click(KEY, GAP)), "the last press counts");
        pressed(BAR);
        cancelled();
        released(BAR);
        assert_eq!(take_click(), None, "a press dragged off the panel");
    }

    #[test]
    fn settings_is_clicked_on_any_panel_and_tiles_only_on_one_that_takes_touches() {
        for origin in [(0.0, 0.0), (-1920.0, -300.0)] {
            let tiles = panel(origin);
            let at = |(x, y): Point| (origin.0 + x, origin.1 + y);
            for area in [ClickArea::MenuBar, ClickArea::Panel] {
                assert_eq!(
                    target(&tiles, area, click(at(BAR), at(BAR))),
                    Some(Target::Settings)
                );
            }
            // Without touch a tile is never chosen, even if a click on it
            // is somehow reported.
            assert_eq!(
                target(&tiles, ClickArea::MenuBar, click(at(KEY), at(KEY))),
                None
            );
            let released = at((KEY.0 + 5.0, KEY.1 + 3.0));
            assert_eq!(
                target(&tiles, ClickArea::Panel, click(at(KEY), released)),
                Some(Target::Tile(released)),
                "the tile is found again where the touch was released"
            );
            // An empty slot is a tile here; the technique decides it
            // cannot be chosen.
            let slot = at((220.0, 60.0));
            assert_eq!(
                target(&tiles, ClickArea::Panel, click(slot, slot)),
                Some(Target::Tile(slot))
            );
        }
    }

    #[test]
    fn the_icon_of_a_shrunk_panel_is_clicked_only_when_it_takes_touches() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let icon = [tile(TileRole::ShrunkPanel, rect(-64.0, 0.0, 64.0, 64.0))];
        let at = (-32.0, 32.0);
        assert_eq!(
            target(&icon, ClickArea::Panel, click(at, at)),
            Some(Target::Tile(at))
        );
        assert_eq!(target(&icon, ClickArea::MenuBar, click(at, at)), None);
        assert_eq!(ClickArea::MenuBar.rect(&icon), None);
        shown(Some((&icon, ClickArea::Panel)));
        assert!(touches_panel(at));
        // A press held while the panel shrinks is not one on its icon.
        shown(Some((&panel((-64.0, 0.0)), ClickArea::Panel)));
        let _ = take_click();
        pressed(at);
        shown(Some((&icon, ClickArea::Panel)));
        released(at);
        assert_eq!(take_click(), None);
        shown(None);
    }

    #[test]
    fn a_panel_that_absorbs_clicks_takes_them_and_chooses_nothing() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let tiles = panel((0.0, 0.0));
        let _ = take_click();
        assert_eq!(ClickArea::Absorb.rect(&tiles), Some(tiles[0].rect));
        for after in [ClickArea::Panel, ClickArea::MenuBar] {
            for at in [BAR, KEY] {
                assert_eq!(target(&tiles, ClickArea::Absorb, click(at, at)), None);
                shown(Some((&tiles, ClickArea::Absorb)));
                assert!(touches_panel((160.0, 60.0)));
                // Pressed while it absorbs, however late the release.
                pressed(at);
                shown(Some((&tiles, after)));
                released(at);
                assert_eq!(take_click(), None, "{after:?}");
                pressed(at);
                released(at);
                assert_eq!(take_click(), Some(click(at, at)), "{after:?}");
            }
        }
        shown(None);
    }

    #[test]
    fn a_press_dragged_to_another_tile_or_off_a_tile_chooses_nothing() {
        let tiles = panel((0.0, 0.0));
        let touch = |pressed, released| target(&tiles, ClickArea::Panel, click(pressed, released));
        assert_eq!(touch(KEY, OTHER_KEY), None);
        assert_eq!(touch(KEY, GAP), None);
        assert_eq!(touch(GAP, KEY), None, "pressed on the background");
        assert_eq!(touch(GAP, GAP), None);
        assert_eq!(touch(KEY, BAR), None);
        assert_eq!(touch(BAR, KEY), None, "pressed on Settings");
        // The panel's name is passive.
        assert_eq!(touch((20.0, 10.0), (20.0, 10.0)), None);
        // Outside the panel altogether.
        assert_eq!(touch((500.0, 500.0), (500.0, 500.0)), None);
        // The right and bottom edges belong to no tile; the left and top do.
        assert_eq!(touch((100.0, 60.0), (100.0, 60.0)), None);
        assert_eq!(touch((20.0, 80.0), (20.0, 80.0)), None);
        assert_eq!(
            touch((10.0, 40.0), (10.0, 40.0)),
            Some(Target::Tile((10.0, 40.0)))
        );
    }

    #[test]
    fn a_press_or_click_does_not_outlast_the_panel_it_was_made_on() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let tiles = panel((0.0, 0.0));
        shown(Some((&tiles, ClickArea::Panel)));
        let _ = take_click();
        // The highlight moving redraws the same panel, and the press lasts.
        let mut highlighted = tiles.clone();
        highlighted[3].selected = true;
        highlighted[3].style.as_mut().unwrap().active = true;
        pressed(KEY);
        shown(Some((&highlighted, ClickArea::Panel)));
        released(KEY);
        assert_eq!(take_click(), Some(click(KEY, KEY)));
        // Another tile changing, as a suggestion does, leaves the press on
        // this one alone, on a key and on Settings alike.
        let mut refreshed = tiles.clone();
        refreshed[4].text = "suggestion".into();
        for (at, area) in [(KEY, ClickArea::Panel), (BAR, ClickArea::MenuBar)] {
            shown(Some((&tiles, area)));
            pressed(at);
            shown(Some((&refreshed, area)));
            released(at);
            shown(Some((&tiles, area)));
            assert_eq!(take_click(), Some(click(at, at)), "{area:?}");
        }
        shown(Some((&tiles, ClickArea::Panel)));
        // The same words under another icon are another tile.
        let mut drawn = tiles.clone();
        drawn[3].style.as_mut().unwrap().icon = Some("other");
        pressed(KEY);
        shown(Some((&drawn, ClickArea::Panel)));
        released(KEY);
        assert_eq!(take_click(), None, "the icon changed");
        shown(Some((&tiles, ClickArea::Panel)));
        // A tile that looks the same on a panel with another name is
        // another tile: it may do something else.
        let mut linked = tiles.clone();
        linked[1].text = "Second".into();
        pressed(KEY);
        shown(Some((&linked, ClickArea::Panel)));
        released(KEY);
        assert_eq!(take_click(), None, "the panel changed under the press");
        // A switch used while a press is held ends it, whatever the panel
        // then shows: two panels can look alike and do different things.
        pressed(KEY);
        forget();
        released(KEY);
        assert_eq!(take_click(), None, "a switch was used under the press");
        pressed(KEY);
        released(KEY);
        forget();
        assert_eq!(take_click(), None, "a switch was used before the click");
        pressed(KEY);
        released(KEY);
        assert_eq!(take_click(), Some(click(KEY, KEY)), "the next click counts");
        // So is one on another page of the same panel.
        let mut paged = tiles.clone();
        paged[5].style.as_mut().unwrap().role = TileRole::CurrentPage;
        pressed(KEY);
        shown(Some((&paged, ClickArea::Panel)));
        released(KEY);
        assert_eq!(take_click(), None, "the page changed under the press");
        shown(Some((&tiles, ClickArea::Panel)));
        // A tile that now says something else is another tile.
        let mut replaced = tiles.clone();
        replaced[3].text = "other".into();
        pressed(KEY);
        shown(Some((&replaced, ClickArea::Panel)));
        released(KEY);
        assert_eq!(take_click(), None, "pressed on the tile that was replaced");
        pressed(KEY);
        released(KEY);
        shown(Some((&tiles, ClickArea::Panel)));
        assert_eq!(
            take_click(),
            None,
            "clicked, then replaced before it was read"
        );
        // A panel that moved, stopped taking touches or went away.
        for next in [
            Some((panel((0.0, 1.0)), ClickArea::Panel)),
            Some((tiles.clone(), ClickArea::MenuBar)),
            None,
        ] {
            shown(Some((&tiles, ClickArea::Panel)));
            pressed(KEY);
            released(KEY);
            shown(next.as_ref().map(|(tiles, area)| (tiles.as_slice(), *area)));
            assert_eq!(take_click(), None, "{:?}", next.map(|(_, area)| area));
            pressed(KEY);
            shown(Some((&tiles, ClickArea::Panel)));
            released(KEY);
            assert_eq!(take_click(), None);
        }
        shown(None);
    }

    #[test]
    fn only_a_shown_panel_that_takes_touches_counts_as_touched() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let tiles = panel((-400.0, 50.0));
        let inside = (-380.0, 70.0);
        shown(Some((&tiles, ClickArea::MenuBar)));
        assert!(!touches_panel(inside), "the panel passes clicks through");
        shown(Some((&tiles, ClickArea::Panel)));
        assert!(touches_panel(inside));
        // The whole panel takes the touch, its gaps and its bar included.
        assert!(touches_panel((-400.0, 110.0)), "the first pixel");
        assert!(touches_panel((-81.0, 110.0)), "the last pixel");
        assert!(touches_panel((-240.0, 50.0)));
        assert!(touches_panel((-240.0, 169.0)));
        // A press one pixel outside went to the window behind.
        assert!(!touches_panel((-401.0, 110.0)));
        assert!(!touches_panel((-80.0, 110.0)), "past the right edge");
        assert!(!touches_panel((-240.0, 170.0)), "past the bottom edge");
        assert!(!touches_panel((-240.0, 49.0)));
        // So may one in a corner the host rounds off.
        for corner in [
            (-400.0, 50.0),
            (-81.0, 50.0),
            (-400.0, 169.0),
            (-81.0, 169.0),
        ] {
            assert!(!touches_panel(corner), "{corner:?}");
        }
        let radius = crate::scan_tile::PANEL_RADIUS;
        assert!(
            touches_panel((-400.0 + radius, 50.0 + radius)),
            "clear of the corner"
        );
        assert!(!touches_panel((-401.0 + radius, 49.0 + radius)));
        shown(Some((&[], ClickArea::Panel)));
        assert!(!touches_panel(inside), "nothing is drawn");
        shown(Some((&tiles, ClickArea::Panel)));
        shown(None);
        assert!(!touches_panel(inside), "the panel hid");
    }
}
