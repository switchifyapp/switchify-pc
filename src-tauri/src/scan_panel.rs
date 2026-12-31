//! Shared layout for switch-scanned panels: a docked background, a slim menu
//! bar and weighted rows of keys. Panels supply content; geometry lives here.
use crate::{
    panel_theme::Appearance,
    scan_items::ItemScanner,
    scan_preferences::{PanelSize, Thickness},
    scanning::{
        Frame, FrameLabel, FrameTile, HudPresentation, Rect, RowJoin, ScannerColor, TileRole,
        TileStyle,
    },
};

/// One scale for the complete panel, including its text.
pub fn fit_scale(screen: Rect, units: f64, size: PanelSize, width: f64, height: f64) -> f64 {
    (units * size.scale())
        .min(screen.width.max(1.0) / width)
        .min(screen.height.max(1.0) / height)
}

/// The space between keys in a row, before scaling.
pub const KEY_GAP: f64 = 8.0;

/// Give the whole row room for its icons so adjacent scan highlights line up.
fn key_height(row: &[PanelKey]) -> f64 {
    if row
        .iter()
        .any(|key| !key.blank && !key.hidden && key.icon.is_some())
    {
        62.0
    } else {
        56.0
    }
}

pub struct PanelKey {
    pub icon: Option<&'static str>,
    pub text: String,
    pub weight: f64,
    pub role: TileRole,
    pub active: bool,
    /// Reserves a cell without drawing it or counting it as a scanner column.
    pub blank: bool,
    /// Keeps its cell and scanner column but draws only a faint placeholder
    /// outline, such as an empty suggestion slot the scan skips.
    pub hidden: bool,
}

impl PanelKey {
    pub fn blank() -> Self {
        Self {
            icon: None,
            text: String::new(),
            weight: 1.0,
            role: TileRole::Utility,
            active: false,
            blank: true,
            hidden: false,
        }
    }
    /// A key that turns the panel to a page, or stands for the page it shows.
    fn is_page(&self) -> bool {
        matches!(self.role, TileRole::Page | TileRole::CurrentPage)
    }
    /// The key while it keeps acting until a switch stops it: marked active,
    /// with what it is doing written under its label.
    pub fn repeating(mut self, mark: Repeat) -> Self {
        self.text = format!("{}\n{}", self.text, mark.label());
        self.active = true;
        self
    }
}

/// What a key that keeps acting says it is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Repeat {
    /// A keyboard key typing again and again.
    Typing,
    Holding,
    /// A mouse arrow moving the pointer.
    Moving,
    /// A mouse scroll key scrolling.
    Scrolling,
}

impl Repeat {
    pub(crate) fn for_key(action: Option<&crate::panel_actions::PanelAction>) -> Self {
        match action {
            Some(crate::panel_actions::PanelAction::Key { hold: true, .. }) => Self::Holding,
            _ => Self::Typing,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Typing => "Repeating",
            Self::Holding => "Holding",
            Self::Moving => "Moving",
            Self::Scrolling => "Scrolling",
        }
    }
}

/// One of nine screen positions. `column` and `row` are 0 (start), 1 (middle) or 2 (end).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Dock {
    pub column: u8,
    pub row: u8,
}

impl Default for Dock {
    fn default() -> Self {
        Self { column: 1, row: 2 }
    }
}

impl Dock {
    pub fn label(self) -> &'static str {
        const LABELS: [[&str; 3]; 3] = [
            ["Top left", "Top", "Top right"],
            ["Left", "Middle", "Right"],
            ["Bottom left", "Bottom", "Bottom right"],
        ];
        LABELS[usize::from(self.row.min(2))][usize::from(self.column.min(2))]
    }
    /// Start of a `size` span placed at `slot` within `length` from `start`.
    fn place(slot: u8, start: f64, length: f64, size: f64) -> f64 {
        start + (length - size) * f64::from(slot.min(2)) / 2.0
    }
    /// Outer rectangle of a panel docked here.
    pub fn rect(self, screen: Rect, (width, height): (f64, f64)) -> Rect {
        Rect {
            x: Self::place(self.column, screen.x, screen.width, width),
            y: Self::place(self.row, screen.y, screen.height, height),
            width,
            height,
        }
    }
    /// Where to draw a panel docked here while the pointer may be over it. The panel moves to
    /// an end of the screen the pointer is not over, until the pointer leaves this dock. A
    /// middle panel keeps its previous end (`moved`) while that end stays clear of the pointer.
    /// On short screens both ends can cover the pointer; the panel then stays put.
    ///
    /// `menu_bar` is the panel's menu bar, in screen coordinates, when the panel is at this
    /// dock. The pointer over a menu bar never moves its panel, wherever the panel is drawn, so
    /// the bar can be clicked.
    pub fn avoiding(
        self,
        pointer: (f64, f64),
        screen: Rect,
        size: (f64, f64),
        moved: Option<Dock>,
        menu_bar: Option<Rect>,
    ) -> Option<Dock> {
        let within = |rect: Rect| rect.contains(pointer);
        let covers = |dock: Dock| within(dock.rect(screen, size));
        let home = self.rect(screen, size);
        let menu_bar_at = |dock: Dock| {
            let rect = dock.rect(screen, size);
            menu_bar.map(|bar| {
                rendered_bounds(Rect {
                    x: bar.x - home.x + rect.x,
                    y: bar.y - home.y + rect.y,
                    ..bar
                })
            })
        };
        if let Some(moved) = moved.filter(|&moved| menu_bar_at(moved).is_some_and(within)) {
            return Some(moved);
        }
        if !covers(self) {
            return None;
        }
        // A panel at home stays under a pointer on its bar. One already moved
        // away does not come back under a pointer crossing its home bar.
        if moved.is_none() && menu_bar_at(self).is_some_and(within) {
            return None;
        }
        let rect = self.rect(screen, size);
        let away = if pointer.1 < rect.y + rect.height / 2.0 {
            2
        } else {
            0
        };
        let rows = match (self.row, moved) {
            (0, _) => [2, 2],
            (2, _) => [0, 0],
            (_, Some(moved)) if moved.column == self.column && moved.row != 1 => {
                [moved.row, 2 - moved.row]
            }
            _ => [away, 2 - away],
        };
        rows.into_iter()
            .map(|row| Dock { row, ..self })
            .find(|&dock| !covers(dock))
    }
}

/// Height in panel units of the menu bar along the top of every panel.
pub const MENU_BAR_HEIGHT: f64 = 28.0;
/// The name the band once showed on every panel; tests stand it in for one.
#[cfg(test)]
pub const MENU_BAR_TITLE: &str = "Switchify PC";
/// The one menu bar item, on the right: it opens the Switchify PC window on Settings.
pub const SETTINGS_ITEM: &str = "Settings";
/// Width in panel units of the Settings item.
const SETTINGS_ITEM_WIDTH: f64 = 96.0;
/// The narrowest the title is, in panel units. The platforms centre a label in
/// its tile, so a short name in a box this size sits at the left.
const TITLE_WIDTH: f64 = 150.0;
/// What the platforms keep clear each side of a label, in panel units.
const LABEL_PADDING: f64 = 8.0;
/// A character of the bold band font at its widest, capitals included, in
/// panel units. Generous, so a name sized with it stays on one line.
const TITLE_CHAR_WIDTH: f64 = 10.0;

/// Wide scripts and emoji take about two characters' room.
fn title_units(text: &str) -> f64 {
    text.chars()
        .map(|c| if u32::from(c) >= 0x2E80 { 2.0 } else { 1.0 })
        .sum()
}

/// The panel's name as the band shows it, and the width of its tile, in panel
/// units: on one line within `available`, shortened with an ellipsis when it
/// would not fit. The band is shorter than two lines of text, so a name that
/// wrapped would be cut off. The tile is only as wide as the name needs, so
/// the name stays at the left of the band.
pub fn band_title(name: &str, available: f64) -> (String, f64) {
    let text = shortened(name, (available - 2.0 * LABEL_PADDING) / TITLE_CHAR_WIDTH);
    let width = (title_units(&text) * TITLE_CHAR_WIDTH + 2.0 * LABEL_PADDING)
        .max(TITLE_WIDTH)
        .min(available);
    (text, width)
}

/// `name` within `room` characters, wide scripts counting twice, shortened
/// with an ellipsis, never after a space, when it would not fit.
pub fn shortened(name: &str, room: f64) -> String {
    if title_units(name) <= room {
        return name.to_owned();
    }
    // The ellipsis takes one character's room.
    let mut kept = String::new();
    for c in name.chars() {
        kept.push(c);
        if title_units(&kept) + 1.0 > room {
            kept.pop();
            break;
        }
    }
    format!("{}\u{2026}", kept.trim_end())
}

/// The whole pixels a tile covers once drawn. Windows places a tile window at
/// its rounded origin with a rounded size; macOS snaps each edge. This covers
/// both, so a pointer on any drawn pixel of a menu bar counts as over it.
pub fn rendered_bounds(rect: Rect) -> Rect {
    let left = rect.x.min(rect.x.round());
    let top = rect.y.min(rect.y.round());
    let right = (rect.x + rect.width)
        .max(rect.x.round() + rect.width.round())
        .max((rect.x + rect.width).round());
    let bottom = (rect.y + rect.height)
        .max(rect.y.round() + rect.height.round())
        .max((rect.y + rect.height).round());
    Rect {
        x: left,
        y: top,
        width: right - left,
        height: bottom - top,
    }
}

/// The menu bar of a panel frame, in the frame's coordinates: the band along
/// the top of the panel background, which holds the title and the Settings item.
/// A shrunk panel has none.
pub fn menu_bar(frame: &Frame) -> Option<Rect> {
    frame
        .tiles
        .iter()
        .find(|tile| {
            tile.style
                .is_some_and(|style| style.role == TileRole::Panel)
        })
        .map(|background| Rect {
            height: (MENU_BAR_HEIGHT * background.scale).min(background.rect.height),
            ..background.rect
        })
}

/// The part of a panel frame that takes mouse clicks, in the frame's
/// coordinates: its menu bar, or the whole panel while it takes touches.
pub fn click_area(frame: &Frame) -> Option<Rect> {
    match frame.clicks {
        crate::scanning::ClickArea::MenuBar => menu_bar(frame),
        crate::scanning::ClickArea::Panel | crate::scanning::ClickArea::Absorb => {
            frame.clicks.rect(&frame.tiles)
        }
    }
}

/// Width and height in panel units of a panel shrunk to its icon.
const SHRUNK_SIZE: f64 = 64.0;

/// `panel` shrunk to `icon`: one tile at `dock`, in the panel's size, theme
/// and colour.
pub fn shrunk(panel: &Frame, icon: &'static str, dock: Dock, screen: Rect) -> Option<Frame> {
    let mut tile = panel
        .tiles
        .iter()
        .find(|tile| tile.is_panel_background())?
        .clone();
    let side = SHRUNK_SIZE * tile.scale;
    tile.rect = dock.rect(screen, (side, side));
    let style = tile.style.as_mut()?;
    style.role = TileRole::ShrunkPanel;
    style.icon = Some(icon);
    Some(Frame {
        tiles: vec![tile],
        ..Frame::default()
    })
}

/// Shifts a panel frame drawn at `from` so it is drawn at `to` instead.
pub fn move_frame(frame: &mut Frame, to: Dock, screen: Rect) {
    let Some(background) = frame.tiles.iter().find(|tile| tile.is_panel_background()) else {
        return;
    };
    let from = background.rect;
    let to = to.rect(screen, (from.width, from.height));
    let shift = to.x - from.x;
    for tile in &mut frame.tiles {
        tile.rect.x += shift;
        tile.rect.y += to.y - from.y;
        if let Some(style) = &mut tile.style {
            for join in style.row_scan.iter_mut().chain([&mut style.strip]) {
                for edge in join.left.iter_mut().chain(&mut join.right) {
                    *edge += shift;
                }
            }
        }
    }
    // A message floats beside the panel, so it moves with it.
    if let Some(label) = &mut frame.label {
        label.rect.x += shift;
        label.rect.y += to.y - from.y;
    }
}

/// A panel supplies the scan order and names of its page keys.
pub trait PanelPage: Copy + Eq + 'static {
    const ORDER: &'static [Self];
    fn name(self) -> &'static str;

    /// The scanned row of page keys while this page shows. Its own key is left
    /// out, since choosing it would change nothing.
    fn row<K>(
        self,
        first: K,
        key: impl Fn(Self) -> K,
        last: impl IntoIterator<Item = K>,
    ) -> Vec<K> {
        let others = Self::ORDER.iter().copied().filter(|&page| page != self);
        std::iter::once(first)
            .chain(others.map(key))
            .chain(last)
            .collect()
    }

    /// A scanned row as it is drawn: this page's key back in its place among
    /// the other page keys. Rows without page keys are unchanged.
    fn drawn_row<K: Copy + PartialEq>(self, row: &[K], key: impl Fn(Self) -> K) -> Vec<K> {
        let mut drawn = row.to_vec();
        let first = row
            .iter()
            .position(|&k| Self::ORDER.iter().any(|&page| key(page) == k));
        let place = Self::ORDER.iter().position(|&page| page == self);
        if let (Some(first), Some(place)) = (first, place) {
            drawn.insert(first + place, key(self));
        }
        drawn
    }

    /// How the key for `page` is drawn while this page shows.
    fn role_of(self, page: Self) -> TileRole {
        if page == self {
            TileRole::CurrentPage
        } else {
            TileRole::Page
        }
    }
}

/// Position temporarily replaces a panel's keys. Back and choosing a dock
/// both restore the page that opened it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pages<P> {
    Showing(P),
    Position(P),
}

impl<P: PanelPage> Pages<P> {
    pub fn current(self) -> P {
        match self {
            Self::Showing(page) | Self::Position(page) => page,
        }
    }

    pub fn positioning(self) -> bool {
        matches!(self, Self::Position(_))
    }

    pub fn set_positioning(&mut self, open: bool) {
        *self = if open {
            Self::Position(self.current())
        } else {
            Self::Showing(self.current())
        };
    }
}

/// Position page shared by panels: the nine docks as a 3×3 grid, then a back key.
pub const POSITION_PAGE: &str = "Position";
pub fn position_rows<K>(position: impl Fn(Dock) -> K, back: K) -> Vec<Vec<K>> {
    let mut rows: Vec<Vec<K>> = (0..3)
        .map(|row| {
            (0..3)
                .map(|column| position(Dock { column, row }))
                .collect()
        })
        .collect();
    rows.push(vec![back]);
    rows
}
pub fn position_label(dock: Dock, current: Dock) -> String {
    let mark = if dock == current { " •" } else { "" };
    format!("{}{mark}", dock.label())
}

pub struct Panel {
    pub key_width: f64,
    pub size: PanelSize,
    pub rows: Vec<Vec<PanelKey>>,
    /// A failure the user must know about, such as an action that could not
    /// be done. It floats beside the panel while it applies. `None` otherwise:
    /// the highlight, or its absence, shows the state, so nothing is written
    /// out while scanning, waiting, pausing, going back or repeating.
    pub message: Option<String>,
    pub dock: Dock,
    /// Row and keys to highlight, all of the row when `None`, or `None` when no
    /// key may be chosen.
    pub selected: Option<(usize, Option<std::ops::Range<usize>>)>,
    pub row_scan: bool,
    pub thickness: Thickness,
    pub appearance: Appearance,
    /// The panel's name, written on the left of its band.
    pub title: String,
    /// The panel's own colour, which tints its band. None for a plain band.
    pub accent: Option<crate::panel_theme::TileColor>,
    /// The scan highlight's colour.
    pub color: ScannerColor,
}

impl Panel {
    /// A panel drawn as `scan` scans `scanned`, with the scanner's settings:
    /// its size, theme, highlight colour and thickness, whether it highlights
    /// rows, and `accent` on its band when panel colours are on. Nothing is
    /// highlighted unless the panel is `selectable`.
    ///
    /// The panel's own layout is left to the caller: it has no keys, no
    /// message, the default dock and a key width of 128 until those are set.
    pub fn from_scanner<T: Clone>(
        scan: &ItemScanner<T>,
        scanned: &[Vec<T>],
        selectable: bool,
        title: impl Into<String>,
        accent: Option<crate::panel_theme::TileColor>,
    ) -> Self {
        let options = scan.options;
        Self {
            key_width: 128.0,
            size: options.panel_size,
            rows: Vec::new(),
            message: None,
            dock: Dock::default(),
            selected: selectable.then(|| scan.highlight(scanned)),
            row_scan: scan.row_scan() || scan.group_scan() || scan.nav.escaping(),
            thickness: options.thickness,
            appearance: options.panel_theme.appearance(),
            title: title.into(),
            accent: accent.filter(|_| options.panel_colors),
            color: options.color,
        }
    }

    pub fn frame(&self, screen: Rect, units: f64) -> Frame {
        self.frame_with_left_column(screen, units, false)
    }

    /// The key drawn at `point` in `frame`, a frame of this panel, as the
    /// scanner knows it: its row, and its column among the keys the scanner
    /// counts. `None` between keys, on the band, and on a key that cannot be
    /// chosen: an empty slot or the current page.
    pub fn cell_at(&self, frame: &Frame, point: (f64, f64)) -> Option<(usize, usize)> {
        // The frame draws its keys in this order, after the background and
        // the two tiles on the band, leaving out blank cells.
        let mut tiles = frame.tiles.iter().filter(|tile| {
            !matches!(
                tile.style.map(|style| style.role),
                Some(TileRole::Panel | TileRole::Title | TileRole::MenuBar)
            )
        });
        for (row, keys) in self.rows.iter().enumerate() {
            let mut column = 0;
            for key in keys.iter().filter(|key| !key.blank) {
                let tile = tiles.next()?;
                let scanned = key.role != TileRole::CurrentPage;
                if tile.rect.contains(point) {
                    return (scanned && !key.hidden).then_some((row, column));
                }
                if scanned {
                    column += 1;
                }
            }
        }
        None
    }

    /// Keep the first column aligned while the remaining keys stretch to fill each row.
    pub(crate) fn frame_with_left_column(
        &self,
        screen: Rect,
        units: f64,
        left_column: bool,
    ) -> Frame {
        let color = self.color;
        let fixed = usize::from(left_column);
        let column_width = self
            .rows
            .first()
            .and_then(|row| row.first())
            .filter(|_| left_column)
            .map_or(0.0, |key| key.weight * self.key_width + KEY_GAP);
        let row_count = self.rows.len();
        let preferred_width = self
            .rows
            .iter()
            .map(|row| {
                let row = &row[fixed..];
                row.iter().map(|key| key.weight).sum::<f64>() * self.key_width
                    + row.len().saturating_sub(1) as f64 * KEY_GAP
            })
            .fold(0.0, f64::max)
            + column_width
            + 32.0;
        let preferred_height = 32.0
            + MENU_BAR_HEIGHT
            + self.rows.iter().map(|row| key_height(row)).sum::<f64>()
            + row_count.saturating_sub(1) as f64 * KEY_GAP;
        let scale = fit_scale(screen, units, self.size, preferred_width, preferred_height);
        let Rect {
            x,
            y,
            width,
            height,
        } = self
            .dock
            .rect(screen, (preferred_width * scale, preferred_height * scale));
        let padding = 16.0 * scale;
        let content_width = width - padding * 2.0;
        let gap = KEY_GAP * scale;
        let menu_bar_height = MENU_BAR_HEIGHT * scale;
        let mut frame = Frame::default();
        let mut background = FrameTile::panel_background(
            Rect {
                x,
                y,
                width,
                height,
            },
            scale,
            color,
            self.appearance,
        );
        background.band = self.accent;
        frame.tiles.push(background);
        let x = x + padding;
        let width = content_width;
        // The menu bar is a band flush with the panel's top: the name on the
        // left, which is passive, and the Settings item on the right, which
        // is clicked with the mouse. Neither is ever scanned.
        let item_width = (SETTINGS_ITEM_WIDTH * scale).min(width / 2.0);
        let item_inset = 4.0 * scale;
        // The name may take the band up to the Settings item.
        let (title, title_width) =
            band_title(&self.title, (width - item_width - gap).max(1.0) / scale);
        frame.tiles.push(FrameTile {
            thickness: self.thickness,
            color,
            appearance: self.appearance,
            band: self.accent,
            text: title,
            style: Some(TileStyle {
                icon: None,
                role: TileRole::Title,
                active: false,
                row_scan: None,
                strip: Default::default(),
            }),
            rect: Rect {
                x,
                y,
                width: title_width * scale,
                height: menu_bar_height,
            },
            scale,
            selected: false,
        });
        frame.tiles.push(FrameTile {
            thickness: self.thickness,
            color,
            appearance: self.appearance,
            band: self.accent,
            text: SETTINGS_ITEM.into(),
            style: Some(TileStyle {
                icon: None,
                role: TileRole::MenuBar,
                active: false,
                row_scan: None,
                strip: Default::default(),
            }),
            rect: Rect {
                x: x + width - item_width,
                y: y + item_inset,
                width: item_width,
                height: (menu_bar_height - item_inset * 2.0).max(1.0),
            },
            scale,
            selected: false,
        });
        let mut row_y = y + menu_bar_height + padding;
        let column_width = column_width * scale;
        for (r, row) in self.rows.iter().enumerate() {
            let height = key_height(row) * scale;
            let flexible = &row[fixed..];
            let total_weight: f64 = flexible.iter().map(|key| key.weight).sum();
            let cell_unit = (width - column_width - gap * flexible.len().saturating_sub(1) as f64)
                .max(1.0)
                / total_weight.max(f64::EPSILON);
            let mut left = x;
            let mut c = 0;
            let is_selected = |key: &PanelKey, column| {
                !key.blank
                    && !key.hidden
                    && key.role != TileRole::CurrentPage
                    && self.selected.as_ref().is_some_and(|(active_row, columns)| {
                        r == *active_row
                            && columns.as_ref().is_none_or(|keys| keys.contains(&column))
                    })
            };
            let mut shared_edge = None;
            let mut strip_edge = None;
            for (index, key) in row.iter().enumerate() {
                let key_width = if index < fixed {
                    column_width - gap
                } else {
                    cell_unit * key.weight
                };
                if key.blank {
                    shared_edge = None;
                    strip_edge = None;
                    left += key_width + gap;
                    continue;
                }
                let selected = is_selected(key, c);
                let next = row.get(index + 1);
                let middle_of_gap = left + key_width + gap / 2.0;
                let row_scan = (self.row_scan && selected).then(|| RowJoin {
                    left: shared_edge,
                    right: next
                        .filter(|next| is_selected(next, c + 1))
                        .map(|_| middle_of_gap),
                });
                shared_edge = row_scan.and_then(|join| join.right);
                let strip = RowJoin {
                    left: strip_edge,
                    right: next
                        .filter(|next| key.is_page() && next.is_page())
                        .map(|_| middle_of_gap),
                };
                strip_edge = strip.right;
                // A hidden key is still a slot: it draws a faint placeholder
                // outline in its cell and keeps its scanner column, but the
                // highlight never lands on it.
                frame.tiles.push(FrameTile {
                    thickness: self.thickness,
                    color,
                    appearance: self.appearance,
                    band: self.accent.filter(|_| key.role == TileRole::CurrentPage),
                    text: if key.hidden {
                        String::new()
                    } else {
                        key.text.clone()
                    },
                    style: Some(TileStyle {
                        icon: if key.hidden { None } else { key.icon },
                        role: if key.hidden {
                            TileRole::Placeholder
                        } else {
                            key.role
                        },
                        active: key.active && !key.hidden,
                        row_scan,
                        strip,
                    }),
                    rect: Rect {
                        x: left,
                        y: row_y,
                        width: key_width,
                        height: height.max(1.0),
                    },
                    scale,
                    selected,
                });
                left += key_width + gap;
                // The current page is not a column the scanner knows.
                if key.role != TileRole::CurrentPage {
                    c += 1;
                }
            }
            row_y += height + gap;
        }
        if let Some(message) = &self.message {
            frame.label = Some(message_label(message, frame.tiles[0].rect, screen, scale));
        }
        frame
    }
}

/// A message floats just above the panel, or below it when the panel is
/// docked at the top, as wide as the panel, and is drawn on the HUD so it
/// never takes a scan position.
fn message_label(text: &str, panel: Rect, screen: Rect, scale: f64) -> FrameLabel {
    let height = (MESSAGE_HEIGHT * scale).min(screen.height);
    let margin = MESSAGE_MARGIN * scale;
    let above = panel.y - height - margin;
    let y = if above >= screen.y {
        above
    } else {
        (panel.y + panel.height + margin).min(screen.y + screen.height - height)
    };
    FrameLabel {
        text: text.to_owned(),
        rect: Rect {
            x: panel.x,
            y,
            width: panel.width,
            height,
        },
        scale,
        hud: Some(HudPresentation { screen, scale }),
    }
}
/// One line of HUD text, the height the overlay hosts draw a prompt at.
pub const MESSAGE_HEIGHT: f64 = 64.0;
pub const MESSAGE_MARGIN: f64 = 8.0;

#[cfg(test)]
mod tests {
    use super::*;
    const FAILED: &str = "Mouse action failed · Select to resume";

    fn key(text: &str, weight: f64) -> PanelKey {
        PanelKey {
            icon: None,
            text: text.into(),
            weight,
            role: TileRole::Utility,
            active: false,
            blank: false,
            hidden: false,
        }
    }

    fn hidden_key() -> PanelKey {
        let mut hidden = key("", 1.0);
        hidden.hidden = true;
        hidden
    }

    #[test]
    fn a_long_name_is_shortened_to_one_line_on_the_band() {
        // A short name keeps the narrow title box, so it sits at the left.
        assert_eq!(band_title("Home", 440.0), ("Home".to_string(), TITLE_WIDTH));
        // A longer one widens the box to fit it, never past what is there.
        let (apps, width) = band_title("Apps and windows", 440.0);
        assert_eq!(apps, "Apps and windows");
        assert_eq!(width, 16.0 * TITLE_CHAR_WIDTH + 2.0 * LABEL_PADDING);
        // Too long: shortened with an ellipsis, never after a space, and
        // sized so even capitals fit inside the padding.
        for name in [
            "Greetings and phrases for the clinic",
            "EMERGENCY PHRASES FOR THE CLINIC",
        ] {
            let (text, width) = band_title(name, 300.0);
            assert!(text.ends_with('\u{2026}'), "{text}");
            assert!(!text.contains(" \u{2026}"), "{text}");
            assert!(width <= 300.0);
            assert!(title_units(&text) * TITLE_CHAR_WIDTH <= width - 2.0 * LABEL_PADDING);
        }
        // Wide scripts take twice the room.
        let (text, _) = band_title("\u{8868}\u{60C5}\u{8868}\u{60C5}\u{8868}\u{60C5}", 100.0);
        assert!(text.ends_with('\u{2026}'), "{text}");
        assert!(title_units(&text) * TITLE_CHAR_WIDTH <= 100.0 - 2.0 * LABEL_PADDING);
        // No room at all still leaves a mark rather than nothing.
        assert_eq!(band_title("Greetings", 1.0).0, "\u{2026}");
    }

    #[test]
    fn the_band_names_the_panel_and_wears_its_colour() {
        use crate::panel_theme::TileColor;
        let screen = Rect {
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
        };
        let panel = |accent| Panel {
            key_width: 380.0,
            size: PanelSize::Medium,
            rows: vec![vec![key("a", 1.0)]],
            message: None,
            dock: Dock::default(),
            selected: None,
            row_scan: false,
            thickness: Thickness::Thick,
            appearance: Appearance::Dark,
            title: "Editing".into(),
            accent,
            color: ScannerColor::default(),
        };
        let frame = panel(Some(TileColor::Orange)).frame(screen, 1.0);
        let [background, title, settings, a] = frame.tiles.as_slice() else {
            panic!("expected background, title, Settings and one key");
        };
        assert_eq!(title.text, "Editing");
        assert_eq!(title.style.unwrap().role, TileRole::Title);
        for tile in [background, title, settings] {
            assert_eq!(tile.band, Some(TileColor::Orange));
        }
        assert_eq!(a.band, None);
        // The band itself is drawn in the colour, as a tile of that colour is.
        let image = crate::scan_tile::bitmap(background).unwrap();
        let pixel = ((10 * image.width() + image.width() / 2) * 4) as usize;
        assert_eq!(
            image.data()[pixel..pixel + 3],
            Appearance::Dark.tile_fill(TileColor::Orange)
        );
        // Without a colour the band is plain, and the name stays.
        let plain = panel(None).frame(screen, 1.0);
        assert!(plain.tiles.iter().all(|tile| tile.band.is_none()));
        assert_eq!(plain.tiles[1].text, "Editing");
        let image = crate::scan_tile::bitmap(&plain.tiles[0]).unwrap();
        assert_eq!(
            image.data()[pixel..pixel + 3],
            Appearance::Dark.palette().band
        );
    }

    #[test]
    fn hidden_keys_keep_their_cell_and_scanner_column() {
        let hidden = hidden_key();
        let frame = Panel {
            key_width: 380.0,
            size: PanelSize::Medium,
            rows: vec![vec![key("a", 1.0), hidden, key("c", 1.0)]],
            message: None,
            dock: Dock::default(),
            selected: Some((0, Some(2..3))),
            row_scan: false,
            thickness: Thickness::Thick,
            appearance: Appearance::Dark,
            title: MENU_BAR_TITLE.into(),
            accent: None,
            color: ScannerColor::default(),
        }
        .frame(
            Rect {
                x: 0.0,
                y: 0.0,
                width: 1920.0,
                height: 1080.0,
            },
            1.0,
        );
        let a = frame.tiles.iter().find(|t| t.text == "a").unwrap();
        let c = frame.tiles.iter().find(|t| t.text == "c").unwrap();
        // The background, the title, Settings, the two drawn keys and the
        // placeholder in the empty cell; nothing else.
        assert_eq!(frame.tiles.len(), 6);
        assert!(frame.label.is_none());
        assert!(c.selected && !a.selected);
        assert!(c.rect.x - a.rect.x > 2.0 * a.rect.width);
        let placeholder = frame
            .tiles
            .iter()
            .find(|t| t.style.is_some_and(|s| s.role == TileRole::Placeholder))
            .unwrap();
        assert!(placeholder.text.is_empty());
        assert!(placeholder.rect.x > a.rect.x && placeholder.rect.x < c.rect.x);
        assert_eq!(placeholder.rect.width, a.rect.width);
        // Highlighting the whole row never lights the placeholder.
        let row = Panel {
            key_width: 380.0,
            size: PanelSize::Medium,
            rows: vec![vec![key("a", 1.0), hidden_key(), key("c", 1.0)]],
            message: None,
            dock: Dock::default(),
            selected: Some((0, None)),
            row_scan: true,
            thickness: Thickness::Thick,
            appearance: Appearance::Dark,
            title: MENU_BAR_TITLE.into(),
            accent: None,
            color: ScannerColor::default(),
        }
        .frame(
            Rect {
                x: 0.0,
                y: 0.0,
                width: 1920.0,
                height: 1080.0,
            },
            1.0,
        );
        for tile in &row.tiles {
            let placeholder = tile.style.is_some_and(|s| s.role == TileRole::Placeholder);
            let key = tile.text == "a" || tile.text == "c";
            assert_eq!(tile.selected, key && !placeholder, "{:?}", tile.text);
        }
    }

    #[test]
    fn only_neighbouring_selected_keys_share_a_continuous_outline() {
        let panel = Panel {
            key_width: 72.0,
            size: PanelSize::Medium,
            rows: vec![vec![
                key("a", 1.0),
                key("b", 1.5),
                key("c", 1.0),
                hidden_key(),
                key("d", 1.0),
                PanelKey::blank(),
                key("e", 1.0),
            ]],
            message: None,
            dock: Dock::default(),
            selected: Some((0, Some(1..6))),
            row_scan: true,
            thickness: Thickness::Thick,
            appearance: Appearance::Dark,
            title: MENU_BAR_TITLE.into(),
            accent: None,
            color: ScannerColor::default(),
        };
        let screen = Rect {
            x: -1920.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
        };
        for scale in [1.0, 1.17, 1.5] {
            let frame = panel.frame(screen, scale);
            let [_, _, _, first, left, right, empty, fourth, last] = frame.tiles.as_slice() else {
                panic!("expected six slots")
            };
            assert!(!first.selected && !empty.selected);
            assert!(fourth.selected && last.selected);
            for tile in [first, empty, fourth, last] {
                assert_eq!(tile.paint_rect().x.round(), tile.rect.x.round());
                assert!((tile.paint_rect().width - tile.rect.width).abs() < 1.0);
            }
            let start = crate::scan_tile::bitmap(left).unwrap();
            let end = crate::scan_tile::bitmap(right).unwrap();
            assert_eq!(
                left.paint_rect().x + f64::from(start.width()),
                right.paint_rect().x
            );
            let seam = |image: &tiny_skia::Pixmap, column| {
                (0..image.height())
                    .map(|row| image.pixel(column, row).unwrap())
                    .collect::<Vec<_>>()
            };
            let edge = seam(&start, start.width() - 1);
            assert_eq!(edge, seam(&end, 0));
            assert_eq!(edge, seam(&start, start.width() / 2));
            assert_ne!(edge, seam(&end, end.width() - 1));
        }
        let centred = Panel {
            key_width: 128.0,
            size: PanelSize::Small,
            rows: vec![vec![
                key("a", 1.0),
                key("b", 1.0),
                key("c", 1.0),
                key("d", 1.0),
            ]],
            selected: Some((0, None)),
            ..panel
        };
        let screen = Rect {
            x: 0.0,
            width: 1365.0,
            ..screen
        };
        let mut frame = centred.frame(screen, 1.5);
        let check_edges = |frame: &Frame| {
            for pair in frame.tiles[3..].windows(2) {
                let left = pair[0].paint_rect();
                let right = pair[1].paint_rect();
                assert_eq!(left.x + left.width, right.x);
                assert!(left.width >= pair[0].rect.width);
            }
        };
        check_edges(&frame);
        move_frame(&mut frame, Dock { column: 0, row: 0 }, screen);
        check_edges(&frame);
    }

    #[test]
    fn page_keys_join_into_a_strip_the_highlight_passes_over_the_current_page_in() {
        use crate::panel_theme::TileColor;
        let page = |text: &str, role| PanelKey {
            role,
            ..key(text, 1.0)
        };
        let panel = |accent, columns| Panel {
            key_width: 128.0,
            size: PanelSize::Medium,
            rows: vec![vec![
                key("Close", 1.0),
                page("One", TileRole::Page),
                page("Two", TileRole::CurrentPage),
                page("Three", TileRole::Page),
                key("Position", 1.0),
            ]],
            message: None,
            dock: Dock::default(),
            selected: Some((0, columns)),
            row_scan: true,
            thickness: Thickness::Thick,
            appearance: Appearance::Dark,
            title: MENU_BAR_TITLE.into(),
            accent,
            color: ScannerColor::default(),
        };
        let screen = Rect {
            x: -1920.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
        };
        let selected = |frame: &Frame| -> Vec<String> {
            let tiles = frame.tiles.iter().filter(|tile| tile.selected);
            tiles.map(|tile| tile.text.clone()).collect()
        };
        // The scanner knows four columns: the third is the key after the
        // current page.
        let third = panel(None, Some(2..3)).frame(screen, 1.0);
        assert_eq!(selected(&third), ["Three"]);
        for scale in [1.0, 1.17, 1.5] {
            let mut frame = panel(Some(TileColor::Blue), None).frame(screen, scale);
            assert_eq!(selected(&frame), ["Close", "One", "Three", "Position"]);
            for docked in [false, true] {
                if docked {
                    move_frame(&mut frame, Dock { column: 0, row: 0 }, screen);
                }
                let [_, _, _, close, one, two, three, position] = frame.tiles.as_slice() else {
                    panic!("expected five keys");
                };
                // The page keys meet, and the outer edges stay as they were.
                for (left, right) in [(one, two), (two, three)] {
                    let (left, right) = (left.paint_rect(), right.paint_rect());
                    assert_eq!(left.x + left.width, right.x, "{scale} {docked}");
                }
                for tile in [close, one, two, three, position] {
                    let image = crate::scan_tile::bitmap(tile).unwrap();
                    assert_eq!(f64::from(image.width()), tile.paint_rect().width.round());
                }
                assert_eq!(close.style.unwrap().strip, RowJoin::default());
                assert_eq!(position.style.unwrap().strip, RowJoin::default());
                assert_eq!(two.band, Some(TileColor::Blue));
                assert!([close, one, three, position]
                    .iter()
                    .all(|t| t.band.is_none()));
            }
        }
        // Filled with the panel's colour, or grey when it has none.
        for (accent, fill) in [
            (Some(TileColor::Blue), TileColor::Blue),
            (None, TileColor::Grey),
        ] {
            let frame = panel(accent, None).frame(screen, 1.0);
            let image = crate::scan_tile::bitmap(&frame.tiles[5]).unwrap();
            let at = |x: u32, y: u32| {
                let pixel = image.pixel(x, y).unwrap();
                [pixel.red(), pixel.green(), pixel.blue()]
            };
            let fill = Appearance::Dark.tile_fill(fill);
            assert_eq!(at(image.width() / 2, 28), fill);
            // It runs up to the key before it, with a line before the next.
            assert_eq!(at(0, 28), fill);
            assert_eq!(at(image.width() - 1, 28), Appearance::Dark.palette().border);
        }
    }

    #[test]
    fn a_point_finds_the_key_the_scanner_knows_and_nothing_else() {
        let page = |text: &str, role| PanelKey {
            role,
            ..key(text, 1.0)
        };
        let panel = Panel {
            key_width: 100.0,
            size: PanelSize::Medium,
            rows: vec![
                // The scanner counts a, the empty slot and d: the blank cell
                // and the current page are not columns.
                vec![
                    key("left", 1.0),
                    key("a", 1.0),
                    PanelKey::blank(),
                    hidden_key(),
                    page("here", TileRole::CurrentPage),
                    page("there", TileRole::Page),
                ],
                vec![PanelKey::blank(), key("e", 2.0), key("f", 1.0)],
            ],
            message: None,
            dock: Dock::default(),
            selected: None,
            row_scan: false,
            thickness: Thickness::Standard,
            appearance: Appearance::Dark,
            title: MENU_BAR_TITLE.into(),
            accent: None,
            color: ScannerColor::default(),
        };
        let screen = Rect {
            x: -1920.0,
            y: -200.0,
            width: 1920.0,
            height: 1080.0,
        };
        for left_column in [false, true] {
            let mut frame = panel.frame_with_left_column(screen, 1.0, left_column);
            for moved in [false, true] {
                if moved {
                    move_frame(&mut frame, Dock { column: 0, row: 0 }, screen);
                }
                let rect = |text: &str| {
                    frame
                        .tiles
                        .iter()
                        .find(|tile| tile.text == text)
                        .unwrap_or_else(|| panic!("no tile {text}"))
                        .rect
                };
                let centre = |rect: Rect| (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);
                let at = |text: &str| panel.cell_at(&frame, centre(rect(text)));
                assert_eq!(at("left"), Some((0, 0)));
                assert_eq!(at("a"), Some((0, 1)));
                assert_eq!(at("there"), Some((0, 3)), "after the empty slot");
                assert_eq!(at("e"), Some((1, 0)), "after a blank cell");
                assert_eq!(at("f"), Some((1, 1)));
                assert_eq!(at("here"), None, "the current page");
                let slot = frame
                    .tiles
                    .iter()
                    .find(|tile| tile.style.is_some_and(|s| s.role == TileRole::Placeholder))
                    .unwrap()
                    .rect;
                assert_eq!(panel.cell_at(&frame, centre(slot)), None, "an empty slot");
                // Edges: a key holds its left and top edge, not its right or bottom.
                let a = rect("a");
                assert_eq!(panel.cell_at(&frame, (a.x, a.y)), Some((0, 1)));
                assert_eq!(panel.cell_at(&frame, (a.x + a.width, a.y)), None);
                assert_eq!(panel.cell_at(&frame, (a.x, a.y + a.height)), None);
                assert_eq!(panel.cell_at(&frame, (a.x - 0.5, a.y)), None, "the gap");
                // The band, the background and anywhere off the panel.
                for tile in &frame.tiles[..3] {
                    assert_eq!(
                        panel.cell_at(&frame, (tile.rect.x + 1.0, tile.rect.y + 1.0)),
                        None
                    );
                }
                let background = frame.tiles[0].rect;
                assert_eq!(
                    panel.cell_at(
                        &frame,
                        (background.x + 1.0, background.y + background.height - 1.0)
                    ),
                    None
                );
                assert_eq!(
                    panel.cell_at(&frame, (background.x - 5.0, background.y)),
                    None
                );
            }
        }
        // A panel of one key.
        let small = Panel {
            rows: vec![vec![key("x", 1.0)]],
            ..panel
        };
        let frame = small.frame(screen, 1.0);
        let x = frame.tiles[3].rect;
        assert_eq!(small.cell_at(&frame, (x.x + 1.0, x.y + 1.0)), Some((0, 0)));
    }
    #[test]
    fn rows_fill_the_padded_width_with_even_gaps_below_the_menu_bar() {
        let panel = Panel {
            key_width: 380.0,
            size: PanelSize::Medium,
            rows: vec![
                vec![
                    PanelKey {
                        icon: Some(crate::panel_actions::PanelAction::Close.icon()),
                        ..key("Close", 1.0)
                    },
                    key("b", 2.0),
                ],
                vec![key("c", 1.0)],
            ],
            message: None,
            dock: Dock::default(),
            selected: Some((1, None)),
            row_scan: true,
            thickness: Thickness::Thick,
            appearance: Appearance::Dark,
            title: MENU_BAR_TITLE.into(),
            accent: None,
            color: ScannerColor::default(),
        };
        let screen = Rect {
            x: -1920.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
        };
        let frame = panel.frame(screen, 1.0);
        let [background, title, menu_bar, a, b, c] = frame.tiles.as_slice() else {
            panic!("expected background, title, Settings and three keys");
        };
        assert!(background.is_panel_background());
        assert_eq!(background.rect.width, 1180.0);
        assert_eq!(background.rect.y + background.rect.height, 1080.0);
        let (left, right) = (background.rect.x + 16.0, background.rect.x + 1180.0 - 16.0);
        // The menu bar band is flush with the panel's top: the name on the
        // left and the Settings item on the right. Neither is scanned.
        let band = super::menu_bar(&frame).unwrap();
        assert_eq!(
            band,
            Rect {
                height: MENU_BAR_HEIGHT,
                ..background.rect
            }
        );
        assert_eq!(title.style.unwrap().role, TileRole::Title);
        assert_eq!(title.text, MENU_BAR_TITLE);
        assert_eq!((title.rect.x, title.rect.y), (left, background.rect.y));
        assert_eq!(title.rect.height, MENU_BAR_HEIGHT);
        assert!(menu_bar.is_menu_bar());
        assert_eq!(menu_bar.text, SETTINGS_ITEM);
        assert!(!title.selected && !menu_bar.selected);
        assert!((menu_bar.rect.x + menu_bar.rect.width - right).abs() < 1e-9);
        assert!(menu_bar.rect.x > title.rect.x + title.rect.width);
        assert!(menu_bar.rect.y > band.y);
        assert!(menu_bar.rect.y + menu_bar.rect.height < band.y + band.height);
        assert_eq!(a.style.unwrap().icon, panel.rows[0][0].icon);
        assert_eq!(b.style.unwrap().icon, None);
        assert_eq!(a.rect.height, 62.0);
        assert_eq!(b.rect.height, a.rect.height);
        assert_eq!(c.rect.height, 56.0);
        assert_eq!(c.rect.y, a.rect.y + a.rect.height + KEY_GAP);
        assert_eq!(
            c.rect.y + c.rect.height + 16.0,
            background.rect.y + background.rect.height
        );
        assert_eq!(a.rect.x, left);
        assert!((b.rect.x + b.rect.width - right).abs() < 1e-9);
        assert!((c.rect.x + c.rect.width - right).abs() < 1e-9);
        assert!((b.rect.width - 2.0 * a.rect.width).abs() < 1e-9);
        assert!((b.rect.x - (a.rect.x + a.rect.width) - 8.0).abs() < 1e-9);
        // The first row sits straight under the menu bar; no status line between.
        assert_eq!(a.rect.y, background.rect.y + MENU_BAR_HEIGHT + 16.0);
        assert!(menu_bar.rect.y + menu_bar.rect.height < a.rect.y);
        assert!(
            frame.label.is_none(),
            "nothing to say while scanning normally"
        );
        assert_eq!(
            frame.tiles.iter().filter(|tile| tile.selected).count(),
            1,
            "row scan highlights only row 1"
        );
        assert!(c.selected && c.thickness == Thickness::Thick);
    }

    #[test]
    fn docking_and_row_escape_selection() {
        let panel = Panel {
            key_width: 380.0,
            size: PanelSize::Medium,
            rows: vec![vec![key("a", 1.0)]],
            message: Some(FAILED.into()),
            dock: Dock { column: 1, row: 0 },
            selected: Some((0, None)),
            row_scan: true,
            thickness: Thickness::default(),
            appearance: Appearance::Dark,
            title: MENU_BAR_TITLE.into(),
            accent: None,
            color: ScannerColor::default(),
        };
        let screen = Rect {
            x: 0.0,
            y: 50.0,
            width: 800.0,
            height: 400.0,
        };
        let frame = panel.frame(screen, 1.0);
        assert_eq!(frame.tiles[0].rect.y, 50.0);
        assert!(frame.tiles[0].rect.x >= 0.0 && frame.tiles[0].rect.width <= 800.0);
        assert!(!frame.tiles[1].selected, "title");
        assert!(frame.tiles[2].is_menu_bar() && !frame.tiles[2].selected);
        assert!(frame.tiles[3].selected);
        assert_eq!(frame.tiles.len(), 4);
        // The message floats below a panel docked at the top, as wide as the
        // panel, on the HUD, and never among the tiles.
        let label = frame.label.unwrap();
        assert_eq!(label.text, FAILED);
        let panel = frame.tiles[0].rect;
        assert_eq!((label.rect.x, label.rect.width), (panel.x, panel.width));
        assert_eq!(label.rect.y, panel.y + panel.height + MESSAGE_MARGIN);
        assert_eq!(label.rect.height, MESSAGE_HEIGHT);
        assert_eq!(label.hud, Some(HudPresentation { screen, scale: 1.0 }));
    }

    #[test]
    fn a_message_floats_above_a_panel_that_has_room_and_moves_with_it() {
        let screen = Rect {
            x: -1920.0,
            y: 40.0,
            width: 1920.0,
            height: 1040.0,
        };
        let mut frame = Panel {
            key_width: 380.0,
            size: PanelSize::Medium,
            rows: vec![vec![key("a", 1.0)]],
            message: Some(FAILED.into()),
            dock: Dock::default(),
            selected: None,
            row_scan: false,
            thickness: Thickness::default(),
            appearance: Appearance::Dark,
            title: MENU_BAR_TITLE.into(),
            accent: None,
            color: ScannerColor::default(),
        }
        .frame(screen, 1.0);
        let panel = frame.tiles[0].rect;
        let label = frame.label.clone().unwrap();
        assert_eq!(label.text, FAILED);
        assert_eq!(label.rect.y + label.rect.height + MESSAGE_MARGIN, panel.y);
        assert_eq!((label.rect.x, label.rect.width), (panel.x, panel.width));
        move_frame(&mut frame, Dock { column: 0, row: 1 }, screen);
        let moved = frame.tiles[0].rect;
        let label = frame.label.unwrap();
        assert_eq!(label.rect.x, moved.x);
        assert_eq!(label.rect.y + label.rect.height + MESSAGE_MARGIN, moved.y);
    }

    #[test]
    fn avoiding_the_pointer_moves_to_the_other_end_until_it_leaves_the_dock() {
        let screen = Rect {
            x: -1920.0,
            y: 40.0,
            width: 1920.0,
            height: 1040.0,
        };
        let dock = |column, row| Dock { column, row };
        for column in 0..3 {
            let bottom = dock(column, 2).rect(screen, (1180.0, 460.0));
            let inside = (bottom.x + 1.0, bottom.y + bottom.height - 1.0);
            let outside = (bottom.x + 1.0, bottom.y - 1.0);
            assert_eq!(
                dock(column, 2).avoiding(inside, screen, (1180.0, 460.0), None, None),
                Some(dock(column, 0))
            );
            assert_eq!(
                dock(column, 2).avoiding(outside, screen, (1180.0, 460.0), None, None),
                None
            );
            let top = dock(column, 0).rect(screen, (1180.0, 460.0));
            assert_eq!(
                dock(column, 0).avoiding((top.x, top.y), screen, (1180.0, 460.0), None, None),
                Some(dock(column, 2))
            );
        }
        let middle = dock(1, 1).rect(screen, (1180.0, 460.0));
        let upper = (middle.x + 10.0, middle.y + 10.0);
        let lower = (middle.x + 10.0, middle.y + middle.height - 10.0);
        assert_eq!(
            dock(1, 1).avoiding(upper, screen, (1180.0, 460.0), None, None),
            Some(dock(1, 2))
        );
        assert_eq!(
            dock(1, 1).avoiding(lower, screen, (1180.0, 460.0), None, None),
            Some(dock(1, 0))
        );
        let centre = (middle.x + 10.0, middle.y + middle.height / 2.0 + 1.0);
        assert_eq!(
            dock(1, 1).avoiding(centre, screen, (1180.0, 460.0), Some(dock(1, 2)), None),
            Some(dock(1, 2)),
            "a moved middle panel stays put while its end is clear of the pointer"
        );
        assert_eq!(
            dock(1, 1).avoiding(lower, screen, (1180.0, 460.0), Some(dock(1, 2)), None),
            Some(dock(1, 0)),
            "a moved middle panel leaves an end the pointer reaches"
        );

        // On a short work area the ends overlap; covering the pointer at both ends stays put.
        let short = Rect {
            x: 0.0,
            y: 0.0,
            width: 1280.0,
            height: 700.0,
        };
        let overlap = (640.0, 350.0);
        assert_eq!(
            dock(1, 0).avoiding(overlap, short, (1180.0, 460.0), None, None),
            None
        );
        assert_eq!(
            dock(1, 2).avoiding(overlap, short, (1180.0, 460.0), None, None),
            None
        );
        assert_eq!(
            dock(1, 2).avoiding((640.0, 690.0), short, (1180.0, 460.0), None, None),
            Some(dock(1, 0))
        );

        // The menu bar is clicked, so the pointer over it moves nothing: not a
        // panel at home, and not one already moved out of the way.
        let bottom = dock(1, 2).rect(screen, (1180.0, 460.0));
        let bar = Rect {
            x: bottom.x + 16.0,
            y: bottom.y + 16.0,
            width: 1180.0 - 32.0,
            height: 28.0,
        };
        let on_bar = (bar.x + 1.0, bar.y + 1.0);
        let below_bar = (bar.x + 1.0, bar.y + bar.height + 1.0);
        assert_eq!(
            dock(1, 2).avoiding(on_bar, screen, (1180.0, 460.0), None, Some(bar)),
            None
        );
        assert_eq!(
            dock(1, 2).avoiding(below_bar, screen, (1180.0, 460.0), None, Some(bar)),
            Some(dock(1, 0))
        );
        let top = dock(1, 0).rect(screen, (1180.0, 460.0));
        let moved_bar = (bar.x + 1.0, bar.y - bottom.y + top.y + 1.0);
        assert_eq!(
            dock(1, 2).avoiding(
                moved_bar,
                screen,
                (1180.0, 460.0),
                Some(dock(1, 0)),
                Some(bar)
            ),
            Some(dock(1, 0)),
            "a moved panel stays while the pointer is on its bar"
        );
        assert_eq!(
            dock(1, 2).avoiding(moved_bar, screen, (1180.0, 460.0), None, Some(bar)),
            None,
            "but an unmoved panel is not moved under the pointer"
        );
        assert_eq!(
            dock(1, 2).avoiding(on_bar, screen, (1180.0, 460.0), Some(dock(1, 0)), Some(bar)),
            Some(dock(1, 0)),
            "a moved panel does not come back under a pointer crossing its home bar"
        );

        // The drawn bar is the rounded window; its edge pixels count as the bar.
        let fractional = Rect {
            x: bottom.x + 16.4,
            y: bottom.y + 15.6,
            width: 1148.2,
            height: 27.6,
        };
        let drawn = rendered_bounds(fractional);
        assert!(drawn.x <= fractional.x && drawn.x <= fractional.x.round());
        assert!(drawn.y <= fractional.y && drawn.y <= fractional.y.round());
        assert!(drawn.x + drawn.width >= fractional.x.round() + fractional.width.round());
        assert!(drawn.y + drawn.height >= (fractional.y + fractional.height).round());
        let left_edge = (fractional.x.round(), fractional.y.round() + 10.0);
        assert_eq!(
            dock(1, 2).avoiding(left_edge, screen, (1180.0, 460.0), None, Some(fractional)),
            None,
            "the drawn left edge of the bar is the bar"
        );

        let mut frame = Panel {
            key_width: 380.0,
            size: PanelSize::Medium,
            rows: vec![vec![key("a", 1.0)]],
            message: None,
            dock: Dock::default(),
            selected: None,
            row_scan: false,
            thickness: Thickness::default(),
            appearance: Appearance::Dark,
            title: MENU_BAR_TITLE.into(),
            accent: None,
            color: ScannerColor::default(),
        }
        .frame(screen, 1.0);
        let key_offset = frame.tiles[1].rect.y - frame.tiles[0].rect.y;
        let size = (frame.tiles[0].rect.width, frame.tiles[0].rect.height);
        move_frame(&mut frame, dock(1, 0), screen);
        assert_eq!(frame.tiles[0].rect, dock(1, 0).rect(screen, size));
        assert_eq!(frame.tiles[1].rect.y - frame.tiles[0].rect.y, key_offset);
    }

    #[test]
    fn every_dock_anchors_the_panel_to_its_screen_position() {
        let screen = Rect {
            x: -1920.0,
            y: 40.0,
            width: 1920.0,
            height: 1040.0,
        };
        let rows = position_rows(|dock| dock, Dock::default());
        assert_eq!(rows.iter().map(Vec::len).collect::<Vec<_>>(), [3, 3, 3, 1]);
        let mut labels = std::collections::HashSet::new();
        for dock in rows[..3].iter().flatten().copied() {
            assert!(labels.insert(dock.label()));
            let panel = Panel {
                key_width: 380.0,
                size: PanelSize::Medium,
                rows: vec![vec![key("a", 1.0)]],
                message: None,
                dock,
                selected: None,
                row_scan: false,
                thickness: Thickness::default(),
                appearance: Appearance::Dark,
                title: MENU_BAR_TITLE.into(),
                accent: None,
                color: ScannerColor::default(),
            };
            let rect = panel.frame(screen, 1.0).tiles[0].rect;
            let left = rect.x - screen.x;
            let right = screen.x + screen.width - (rect.x + rect.width);
            let above = rect.y - screen.y;
            let below = screen.y + screen.height - (rect.y + rect.height);
            let expect = |slot: u8, before: f64, after: f64| match slot {
                0 => assert_eq!(before, 0.0),
                1 => assert!((before - after).abs() < 1e-9 && before > 0.0),
                _ => assert!(after.abs() < 1e-9),
            };
            expect(dock.column, left, right);
            expect(dock.row, above, below);
        }
        assert_eq!(position_label(Dock::default(), Dock::default()), "Bottom •");
        assert_eq!(
            position_label(Dock { column: 0, row: 0 }, Dock::default()),
            "Top left"
        );
    }

    #[test]
    fn a_panel_takes_its_settings_from_its_scanner() {
        use crate::{
            panel_theme::{PanelTheme, TileColor},
            scan_items::{ItemScanner, Policy},
            scan_preferences::{Pattern, Resolved},
        };
        let rows = vec![vec![1, 2], vec![3]];
        let options = Resolved {
            panel_size: PanelSize::Large,
            panel_theme: PanelTheme::Dark,
            panel_colors: true,
            pattern: Pattern::Grouped,
            color: ScannerColor::Red,
            thickness: Thickness::Thick,
            ..Default::default()
        };
        let scan = ItemScanner::configured_rows(&rows, Policy::KEYBOARD, options);
        let panel = Panel::from_scanner(&scan, &rows, true, "Editing", Some(TileColor::Orange));
        assert_eq!(panel.size, PanelSize::Large);
        assert_eq!(panel.appearance, Appearance::Dark);
        assert_eq!(panel.color, ScannerColor::Red);
        assert_eq!(panel.thickness, Thickness::Thick);
        assert_eq!(panel.title, "Editing");
        assert_eq!(panel.accent, Some(TileColor::Orange));
        assert_eq!(panel.selected, Some(scan.highlight(&rows)));
        assert!(panel.row_scan, "grouped scanning starts on rows");
        // Nothing is highlighted on a panel that cannot be chosen from.
        assert_eq!(
            Panel::from_scanner(&scan, &rows, false, "Editing", None).selected,
            None
        );
        // Without panel colours the band is plain, and a linear scan
        // highlights keys rather than rows.
        let plain = Resolved {
            panel_colors: false,
            pattern: Pattern::Linear,
            ..options
        };
        let scan = ItemScanner::configured_rows(&rows, Policy::KEYBOARD, plain);
        let panel = Panel::from_scanner(&scan, &rows, true, "Editing", Some(TileColor::Orange));
        assert_eq!(panel.accent, None);
        assert!(!panel.row_scan);
    }

    #[test]
    fn keyboard_mouse_and_menu_panels_draw_with_their_scanners_settings() {
        use crate::{
            panel_actions::BuiltInPanel,
            panel_theme::PanelTheme,
            scan_menu::{Kind, Menu},
            scan_preferences::Resolved,
        };
        let screen = Rect {
            x: 0.0,
            y: 0.0,
            width: 4000.0,
            height: 3000.0,
        };
        for (thickness, color, panel_colors) in [
            (Thickness::Thick, ScannerColor::Red, true),
            (Thickness::Thin, ScannerColor::Yellow, false),
        ] {
            let options = Resolved {
                panel_size: PanelSize::Large,
                panel_theme: PanelTheme::Dark,
                panel_colors,
                color,
                thickness,
                ..Default::default()
            };
            let frames = [
                (
                    "keyboard",
                    crate::scan_keyboard::Keyboard::configured(false, options).frame(screen, 1.0),
                    crate::builtin_panels::panel_color(BuiltInPanel::Keyboard),
                ),
                (
                    "mouse",
                    crate::scan_mouse::MousePanel::new(options, 1, 100).frame(screen, 1.0, false),
                    crate::builtin_panels::panel_color(BuiltInPanel::Mouse),
                ),
                (
                    "menu",
                    Menu::configured(Kind::Editing, options).frame(
                        screen,
                        1.0,
                        Dock::default(),
                        false,
                    ),
                    crate::builtin_panels::menu_color(Kind::Editing),
                ),
            ];
            for (name, frame, accent) in frames {
                for tile in &frame.tiles {
                    assert_eq!(tile.color, color, "{name} {:?}", tile.text);
                    assert_eq!(tile.appearance, Appearance::Dark, "{name}");
                }
                // The keyboard once drew its keys at the standard thickness
                // whatever was set. The background is never highlighted.
                for tile in &frame.tiles[1..] {
                    assert_eq!(tile.thickness, thickness, "{name} {:?}", tile.text);
                }
                let background = &frame.tiles[0];
                assert!(background.is_panel_background(), "{name}");
                assert_eq!(background.scale, PanelSize::Large.scale(), "{name}");
                assert!(accent.is_some(), "{name} has a colour of its own");
                assert_eq!(background.band, accent.filter(|_| panel_colors), "{name}");
            }
        }
    }

    #[test]
    fn a_repeating_key_says_what_it_is_doing_on_every_panel() {
        use crate::{scan_mouse::Key as MouseKey, scan_preferences::Resolved};
        assert_eq!(Repeat::Typing.label(), "Repeating");
        let marked = key("Backspace", 1.0).repeating(Repeat::Typing);
        assert_eq!(marked.text, "Backspace\nRepeating");
        assert!(marked.active);

        let screen = Rect {
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
        };
        let active_texts = |frame: Frame| -> Vec<String> {
            frame
                .tiles
                .into_iter()
                .filter(|tile| tile.style.is_some_and(|style| style.active))
                .map(|tile| tile.text)
                .collect()
        };
        let keyboard = crate::scan_keyboard::Keyboard::new(false);
        let enter = crate::scan_keyboard::Key::Named("Enter");
        let mut repeating = active_texts(keyboard.frame_repeating(screen, 1.0, Some(enter)));
        // The page key stays on; the repeating key joins it.
        repeating.retain(|text| text.contains('\n'));
        assert_eq!(repeating.len(), 1, "{repeating:?}");
        assert!(repeating[0].ends_with("\nRepeating"), "{repeating:?}");

        let mut mouse = crate::scan_mouse::MousePanel::new(Resolved::default(), 1, 100);
        for (key, text) in [
            (MouseKey::Move(0, -1), "↑\nMoving"),
            (MouseKey::Scroll(1), "Scroll up\nScrolling"),
        ] {
            mouse.choose(key);
            assert_eq!(
                active_texts(mouse.frame(screen, 1.0, true)),
                [text, "Movement"]
            );
            assert_eq!(active_texts(mouse.frame(screen, 1.0, false)), ["Movement"]);
        }
        // Only a move or scroll repeats.
        mouse.choose(MouseKey::Click);
        assert_eq!(active_texts(mouse.frame(screen, 1.0, true)), ["Movement"]);
    }
}
