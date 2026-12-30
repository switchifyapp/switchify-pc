//! Switch-owned keyboard state and geometry. No native input or captured text.
use crate::{
    custom_panels::Cell,
    panel_actions::PanelAction,
    panel_extras::PanelExtras,
    point_scan::PredictionPosition,
    scan_items::{ItemScanner, Policy},
    scan_panel::{Pages, Panel, PanelKey, PanelPage, Repeat},
    scanning::{Action, Frame, Rect, TileRole, TileStyle},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Letters,
    Functions,
    Symbols,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Modifier {
    #[default]
    Off,
    Once,
    Locked,
}
impl Modifier {
    fn next(self) -> Self {
        match self {
            Self::Off => Self::Once,
            Self::Once => Self::Locked,
            Self::Locked => Self::Off,
        }
    }
    fn suffix(self) -> &'static str {
        match self {
            Self::Off => "",
            Self::Once => "\nNext key",
            Self::Locked => "\nLocked",
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Prediction(usize),
    MorePredictions,
    Predictions,
    RetryPrediction,
    /// Starts or stops the system's dictation, beside Space on the Letters page.
    Dictation,
    Character(char, char),
    /// The number line's full stop, which types with no space after it.
    DecimalPoint,
    Named(&'static str),
    Modifier(usize),
    Caps,
    Page(Page),
    /// Shows or hides the number line above the letters.
    Numbers,
    Layout,
    Dock,
    Position(crate::scan_panel::Dock),
    Back,
    Close,
    /// A tile the user added below the keys: its row and place in the row.
    Extra(usize, usize),
    /// A tile the user added beside the keys: its column and place in it.
    Column(usize, usize),
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stroke {
    pub key: Key,
    pub modifiers: [bool; 4],
    pub caps: bool,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TypingContext {
    pub foreground: usize,
    pub activity: u64,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Punctuation {
    pub mark: char,
    pub owned_space: Option<TypingContext>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PendingTyped {
    Character(char),
    Punctuation(char),
    Navigation,
    Other,
    Prediction,
    Dictation,
}
impl Stroke {
    pub fn character(self) -> Option<char> {
        let Key::Character(base, shifted) = self.key else {
            return None;
        };
        Some(
            if self.modifiers[0] ^ (self.caps && base.is_ascii_alphabetic()) {
                shifted
            } else {
                base
            },
        )
    }
    pub fn shortcut(self) -> bool {
        self.modifiers[1..].iter().any(|m| *m)
    }
    /// The keys this stroke presses when it does not type its character: a
    /// named key, or a character's key in a shortcut, with the modifiers that
    /// are on. A symbol that shares a key with Shift presses Shift and that key.
    pub fn key_press(self) -> Option<crate::key_press::KeyPress> {
        use crate::key_press::{Key as Pressed, KeyPress};
        let mut modifiers = self.modifiers;
        let key = match self.key {
            Key::Character(symbol, _) => match crate::scan_executor::shifted_symbol_key(symbol) {
                Some(key) => {
                    modifiers[0] = true;
                    Pressed::Character(key)
                }
                None => Pressed::Character(symbol.to_ascii_uppercase()),
            },
            Key::Named(name) => Pressed::Named(name),
            _ => return None,
        };
        Some(KeyPress::with_modifiers(modifiers, key))
    }
}
/// Where Close keyboard returns to, shown on the key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CloseTo {
    Home,
    MousePanel,
    PointScanning,
    /// The menu or panel Panel scanning started on, by its name.
    StartPage(String),
}
/// The most characters of a start page's name on the Close key's second line.
const CLOSE_NAME_ROOM: f64 = 12.0;
impl CloseTo {
    /// Named like the Home tiles, and kept to two short lines: the key is
    /// narrow on most pages, and a taller label would be cut off.
    fn label(&self) -> String {
        match self {
            Self::Home => "Close to\nHome".into(),
            Self::MousePanel => "Close to\nMouse".into(),
            Self::PointScanning => "Close to\nPoint".into(),
            Self::StartPage(name) => format!(
                "Close to\n{}",
                crate::scan_panel::shortened(name, CLOSE_NAME_ROOM)
            ),
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Output {
    Prediction {
        token: u64,
        index: usize,
    },
    RetryPrediction,
    /// The Dictation key was chosen; the workflow runs the Dictation command.
    Dictation,
    Stroke(Stroke),
    Punctuation(Punctuation),
    Layout(crate::point_scan::KeyboardLayout),
    /// Whether the number line should show from now on.
    NumberLine(bool),
    Close,
    /// A tile the user added was chosen; the workflow runs its action.
    Tile(Key),
}

pub fn rows(page: Page, mac: bool) -> Vec<Vec<Key>> {
    use Key::{Character as C, Named as N};
    let chars = |normal: &str, shifted: &str| {
        normal
            .chars()
            .zip(shifted.chars())
            .map(|(a, b)| C(a, b))
            .collect::<Vec<_>>()
    };
    let mut result = match page {
        Page::Letters => {
            let mut top = vec![N("Tab")];
            top.extend(chars("qwertyuiop", "QWERTYUIOP"));
            top.push(N("Backspace"));
            let mut middle = vec![Key::Caps];
            // Punctuation keys type what they show, with or without Shift.
            middle.extend(chars("asdfghjkl'", "ASDFGHJKL'"));
            middle.push(N("Enter"));
            let mut bottom = vec![Key::Modifier(0)];
            bottom.extend(chars("zxcvbnm,.?", "ZXCVBNM,.?"));
            vec![top, middle, bottom]
        }
        Page::Functions => {
            let mut result = vec![
                vec![
                    N("Escape"),
                    N("F1"),
                    N("F2"),
                    N("F3"),
                    N("F4"),
                    N("F5"),
                    N("F6"),
                ],
                vec![N("F7"), N("F8"), N("F9"), N("F10"), N("F11"), N("F12")],
                vec![N("Home"), N("ArrowUp"), N("End"), N("PageUp"), N("Delete")],
                vec![
                    N("ArrowLeft"),
                    N("ArrowDown"),
                    N("ArrowRight"),
                    N("PageDown"),
                    N("Tab"),
                    N("Enter"),
                ],
            ];
            if !mac {
                result.push(vec![
                    N("Insert"),
                    N("PrintScreen"),
                    N("ScrollLock"),
                    N("Pause"),
                ]);
            }
            result
        }
        Page::Symbols => SYMBOL_ROWS
            .iter()
            .enumerate()
            .map(|(index, row)| {
                let mut keys = chars(row, row);
                if index == SYMBOL_ROWS.len() - 1 {
                    keys.extend([N("Enter"), N("Backspace")]);
                }
                keys
            })
            .collect(),
    };
    result.push(if page == Page::Letters {
        vec![
            Key::Modifier(1),
            Key::Modifier(2),
            C(' ', ' '),
            Key::Modifier(3),
            Key::Dictation,
        ]
    } else {
        vec![
            Key::Modifier(0),
            Key::Modifier(1),
            Key::Modifier(2),
            C(' ', ' '),
            Key::Modifier(3),
            Key::Caps,
        ]
    });
    result.push(page_row(page));
    result
}

/// Every symbol has its own key, which types what it shows. Common
/// punctuation comes first, then brackets, maths, and the rarer symbols.
const SYMBOL_ROWS: [&str; 4] = ["@.,?!'\"-_/:;", "()[]{}", "+=*%^<>", "£$&#~\\|`¬"];

impl PanelPage for Page {
    const ORDER: &'static [Self] = &[Self::Letters, Self::Functions, Self::Symbols];

    fn name(self) -> &'static str {
        match self {
            Self::Letters => "Letters",
            Self::Functions => "Navigation",
            Self::Symbols => "Symbols",
        }
    }
}

fn page_row(page: Page) -> Vec<Key> {
    // Numbers is not a page, so it comes after them.
    page.row(Key::Close, Key::Page, [Key::Numbers, Key::Dock])
}

/// The digits in the order they are read, then a full stop for decimals.
fn number_line() -> Vec<Key> {
    "1234567890"
        .chars()
        .map(|digit| Key::Character(digit, digit))
        .chain([Key::DecimalPoint])
        .collect()
}

fn rows_for(page: Page, mac: bool, layout: crate::point_scan::KeyboardLayout) -> Vec<Vec<Key>> {
    use crate::point_scan::KeyboardLayout;
    use Key::{Character as C, Named as N};
    if page != Page::Letters || layout == KeyboardLayout::Qwerty {
        let mut result = rows(page, mac);
        result.last_mut().unwrap().push(Key::Layout);
        return result;
    }
    let letters = |text: &str| {
        text.chars()
            .map(|letter| C(letter, letter.to_ascii_uppercase()))
            .collect::<Vec<_>>()
    };
    if layout == KeyboardLayout::SimpleQwerty {
        let mut top = letters("qwertyuiop");
        top.push(N("Backspace"));
        let mut middle = letters("asdfghjkl");
        middle.push(N("Enter"));
        let mut bottom = vec![Key::Modifier(0)];
        bottom.extend(letters("zxcvbnm"));
        // A full stop that stays one with Shift or Caps on.
        bottom.push(C('.', '.'));
        let modifiers = vec![
            Key::Modifier(1),
            Key::Modifier(2),
            C(' ', ' '),
            Key::Modifier(3),
            Key::Dictation,
        ];
        let mut pages = page_row(page);
        pages.push(Key::Layout);
        return vec![top, middle, bottom, modifiers, pages];
    }
    let mut first = vec![C(' ', ' ')];
    first.extend(letters("etaoi"));
    first.push(N("Backspace"));
    let mut second = letters("nshrdlu");
    second.push(N("Enter"));
    let mut fourth = letters("gkjqxz");
    fourth.extend([N("Tab"), Key::Caps]);
    let mut pages = page_row(page);
    pages.push(Key::Layout);
    vec![
        first,
        second,
        letters("cmfwypvb"),
        fourth,
        vec![C(',', ','), C('.', '.'), C('\'', '\''), C('?', '?')],
        vec![
            Key::Modifier(0),
            Key::Modifier(1),
            Key::Modifier(2),
            Key::Modifier(3),
            Key::Dictation,
        ],
        pages,
    ]
}

/// The width of a key, before scaling. The Position page uses wider keys.
const KEY_WIDTH: f64 = 68.0;
const SIDE_WORDS: usize = 5;
const GRID_COLUMNS: usize = 5;
const MAX_ABOVE: usize = 8;

pub struct Keyboard {
    pub pages: Pages<Page>,
    pub layout: crate::point_scan::KeyboardLayout,
    /// Shows a line of digits above the letters.
    number_line: bool,
    pub modifiers: [Modifier; 4],
    pub caps: bool,
    pub dock: crate::scan_panel::Dock,
    pub error: bool,
    /// Why the last key failed, shown instead of the general message.
    /// Only the Dictation key says why: its reasons are written for people.
    error_reason: Option<String>,
    layout_save_error: bool,
    mac: bool,
    /// The user's tiles, shown on every page: rows above the page row,
    /// columns down the right.
    extras: PanelExtras,
    rows: Vec<Vec<Key>>,
    scan: ItemScanner<Key>,
    activation: Option<u64>,
    prediction_enabled: bool,
    prediction_position: PredictionPosition,
    available_width: f64,
    above_words: usize,
    grid_start: Option<usize>,
    prediction_failed: bool,
    pub(crate) prediction_loading: bool,
    predictions: Option<crate::prediction::worker::Batch>,
    queued_predictions: Option<(usize, crate::prediction::worker::Batch)>,
    prefer_predictions: bool,
    waiting_after_selection: bool,
    owned_space: Option<TypingContext>,
    capitalize_next: bool,
    auto_shift: bool,
    capital_context: Option<TypingContext>,
    pending_typed: Option<PendingTyped>,
    /// Where Close keyboard goes, once the workflow has said.
    close_to: Option<CloseTo>,
}
impl Keyboard {
    pub fn set_close_to(&mut self, close_to: CloseTo) {
        self.close_to = Some(close_to);
    }
    #[cfg(all(test, target_os = "windows"))]
    pub(crate) fn fixture_page(&mut self, key: Key) {
        self.choose(key);
    }

    pub fn set_panel_size(&mut self, size: crate::scan_preferences::PanelSize) {
        self.scan.options.panel_size = size;
    }
    pub fn set_panel_theme(&mut self, theme: crate::scan_preferences::PanelTheme) {
        self.scan.options.panel_theme = theme;
    }
    pub fn set_panel_colors(&mut self, colors: bool) {
        self.scan.options.panel_colors = colors;
    }

    #[cfg(test)]
    pub fn new(mac: bool) -> Self {
        Self::configured(mac, crate::scan_preferences::Resolved::default())
    }
    pub fn configured(mac: bool, options: crate::scan_preferences::Resolved) -> Self {
        let rows = rows_for(
            Page::Letters,
            mac,
            crate::point_scan::KeyboardLayout::Qwerty,
        );
        let scan = ItemScanner::configured_rows(&rows, Policy::KEYBOARD, options);
        Self {
            pages: Pages::Showing(Page::Letters),
            layout: crate::point_scan::KeyboardLayout::Qwerty,
            number_line: false,
            modifiers: [Modifier::Off; 4],
            caps: false,
            dock: Default::default(),
            error: false,
            error_reason: None,
            layout_save_error: false,
            mac,
            extras: PanelExtras::default(),
            rows,
            scan,
            activation: None,
            prediction_enabled: false,
            prediction_position: PredictionPosition::default(),
            available_width: 0.0,
            above_words: SIDE_WORDS,
            grid_start: None,
            prediction_failed: false,
            prediction_loading: false,
            predictions: None,
            queued_predictions: None,
            prefer_predictions: true,
            waiting_after_selection: false,
            owned_space: None,
            capitalize_next: false,
            auto_shift: false,
            capital_context: None,
            pending_typed: None,
            close_to: None,
        }
    }
    #[cfg(test)]
    pub fn with_wait_after_selection(mut self, enabled: bool) -> Self {
        self.scan.options.next_scan = if enabled {
            crate::scan_preferences::NextScan::Wait
        } else {
            crate::scan_preferences::NextScan::Standard
        };
        self
    }
    pub fn with_layout(mut self, layout: crate::point_scan::KeyboardLayout) -> Self {
        self.set_layout(layout);
        self
    }
    pub fn with_number_line(mut self, shown: bool) -> Self {
        self.set_number_line(shown);
        self
    }
    /// Adds the user's tiles around the keys.
    pub fn with_extras(mut self, extras: PanelExtras) -> Self {
        self.extras = extras;
        self.rebuild_rows();
        self
    }
    /// Replaces the user's tiles while the keyboard is open. The page and a
    /// pause stay; scanning starts again from the top.
    pub fn set_extras(&mut self, extras: PanelExtras) {
        self.extras = extras;
        self.rebuild_rows_keeping_pause();
    }
    /// The built-in keys of the QWERTY Letters page, for a picture of the
    /// keyboard.
    pub fn fixed_picture(mac: bool) -> Vec<Vec<PanelKey>> {
        Self::layout_picture(mac, crate::point_scan::KeyboardLayout::Qwerty)
    }
    pub(crate) fn layout_picture(
        mac: bool,
        layout: crate::point_scan::KeyboardLayout,
    ) -> Vec<Vec<PanelKey>> {
        let keyboard = Self::configured(mac, Default::default()).with_layout(layout);
        keyboard
            .rows
            .iter()
            .map(|row| {
                keyboard
                    .drawn_keys(row)
                    .into_iter()
                    .map(|key| keyboard.tile(key, None))
                    .collect()
            })
            .collect()
    }
    /// The tile a key the user added stands for.
    pub fn cell(&self, key: Key) -> Option<&Cell> {
        match key {
            Key::Extra(row, column) => self.extras.rows.get(row)?.get(column),
            Key::Column(column, index) => self.extras.columns.get(column)?.get(index),
            _ => None,
        }
    }
    fn is_prediction_cell(&self, key: Key) -> bool {
        self.cell(key)
            .is_some_and(|cell| cell.action == PanelAction::Prediction)
    }
    // Columns start above the extra rows. Count the finished layout in
    // reading order, keeping the original keys for their widths and spans.
    fn extra_prediction_index(&self, key: Key) -> Option<usize> {
        if !self.is_prediction_cell(key) {
            return None;
        }
        self.rows
            .iter()
            .flatten()
            .filter(|&&candidate| self.is_prediction_cell(candidate))
            .position(|&candidate| candidate == key)
    }
    /// A row with the current page's key, which is drawn but not scanned.
    fn drawn_keys(&self, row: &[Key]) -> Vec<Key> {
        self.pages.current().drawn_row(row, Key::Page)
    }
    /// The widest row of keys, in key widths, with the gaps between them.
    /// The user's tiles are left out: they take their width from the keys.
    /// The suggestion row fits itself to this width, so it is not counted.
    fn widest_keys(&self) -> f64 {
        let gap = crate::scan_panel::KEY_GAP;
        self.rows
            .iter()
            .map(|keys| {
                let fixed: Vec<Key> = self
                    .drawn_keys(keys)
                    .into_iter()
                    .filter(|key| {
                        !matches!(
                            key,
                            Key::Extra(..)
                                | Key::Column(..)
                                | Key::Prediction(_)
                                | Key::MorePredictions
                        )
                    })
                    .collect();
                if fixed.is_empty() {
                    return 0.0;
                }
                fixed.iter().map(|&key| self.weight(key)).sum::<f64>()
                    + fixed.len().saturating_sub(1) as f64 * gap / KEY_WIDTH
            })
            .fold(1.0, f64::max)
    }
    /// The columns drawn on the current page: none while positioning.
    fn drawn_columns(&self) -> usize {
        if self.pages.positioning() || self.grid_start.is_some() {
            0
        } else {
            self.extras.columns.len()
        }
    }
    /// A tile the user added could not act. The scan carries on.
    pub fn cancel_activation(&mut self) {
        self.activation = None;
        self.pending_typed = None;
        self.continue_after_selection();
    }
    pub fn set_layout(&mut self, layout: crate::point_scan::KeyboardLayout) {
        if self.layout != layout {
            self.layout = layout;
            self.rebuild_rows_keeping_pause();
        }
        self.layout_save_error = false;
    }
    pub fn set_number_line(&mut self, shown: bool) {
        if self.number_line != shown {
            self.number_line = shown;
            self.rebuild_rows_keeping_pause();
        }
        self.layout_save_error = false;
    }
    /// The layout or number line chosen on the keyboard could not be saved.
    pub fn layout_change_failed(&mut self) {
        self.layout_save_error = true;
        self.continue_after_selection();
    }
    /// Where the keyboard holds that it typed the space before the caret,
    /// for tests outside this module.
    #[cfg(test)]
    pub(crate) fn owned_space(&self) -> Option<TypingContext> {
        self.owned_space
    }
    #[cfg(test)]
    pub fn enable_predictions(&mut self, enabled: bool) {
        self.configure_predictions(enabled, self.prediction_position);
    }
    // Budget one word-width for More. Keep the scan stable as words change.
    pub(crate) fn fit_predictions(&mut self, logical_width: f64) {
        let width = logical_width / self.scan.options.panel_size.scale();
        if self.available_width != width {
            self.available_width = width;
            if self.shows_predictions()
                && self.prediction_position == PredictionPosition::Above
                && self.grid_start.is_none()
            {
                self.rebuild_rows_keeping_pause();
            }
        }
    }
    pub fn configure_predictions(&mut self, enabled: bool, position: PredictionPosition) {
        if self.prediction_enabled != enabled {
            self.prediction_enabled = enabled;
            self.prediction_loading = enabled;
            self.prediction_failed = false;
        } else if self.prediction_position == position || !enabled {
            return;
        }
        self.grid_start = None;
        self.prediction_position = position;
        self.rebuild_rows_keeping_pause();
    }
    /// Rebuilds the rows without ending a pause or a wait for Select. A key
    /// still being acted on, such as a tile that changes the layout, goes on
    /// holding the scan until its result arrives.
    fn rebuild_rows_keeping_pause(&mut self) {
        let (suspended, waiting) = (self.scan.suspended, self.scan.waiting());
        let acting = self.activation.is_some();
        self.rebuild_rows();
        if acting {
            self.activation = self.scan.begin_activation();
        }
        self.scan.suspended = suspended;
        if waiting {
            self.scan.wait();
        }
    }
    fn rebuild_rows(&mut self) {
        if let Some(start) = self.grid_start {
            let words: Vec<_> = (start..crate::prediction::SLOTS)
                .filter(|&i| self.prediction_word(i).is_some())
                .map(Key::Prediction)
                .collect();
            self.rows = words.chunks(GRID_COLUMNS).map(<[_]>::to_vec).collect();
            self.rows.push(vec![Key::Back]);
        } else {
            self.keyboard_rows();
        }
        self.scan.replace_rows(&self.rows);
        self.scan.restart();
        self.activation = None;
        self.skip_disabled(false);
    }
    fn keyboard_rows(&mut self) {
        self.rows = if self.pages.positioning() {
            crate::scan_panel::position_rows(Key::Position, Key::Back)
        } else {
            rows_for(self.pages.current(), self.mac, self.layout)
        };
        if !self.pages.positioning() {
            self.extras.insert_rows(&mut self.rows, Key::Extra);
        }
        if self.shows_number_line() {
            self.rows.insert(0, number_line());
        }
        if self.prediction_enabled && self.prediction_failed && !self.pages.positioning() {
            if let Some(row) = self.rows.last_mut() {
                row.push(Key::RetryPrediction);
            }
        }
        if self.shows_predictions() && self.prediction_position != PredictionPosition::Tile {
            if !self.left_predictions() {
                self.above_words = self.words_that_fit();
            }
            let suggestions = (0..self.more_start())
                .map(Key::Prediction)
                .chain([Key::MorePredictions]);
            if self.left_predictions() {
                // Reserve row six even when More is empty so typing never moves the keys.
                self.rows
                    .resize_with(self.rows.len().max(SIDE_WORDS + 1), Vec::new);
                for (row, key) in self.rows.iter_mut().zip(suggestions) {
                    row.insert(0, key);
                }
            } else {
                self.rows.insert(0, suggestions.collect());
            }
        }
        if !self.pages.positioning() {
            self.extras.append_columns(&mut self.rows, Key::Column);
        }
        if self.shows_predictions()
            && self.prediction_position == PredictionPosition::Tile
            && !self.rows.iter().flatten().any(|&key| {
                self.cell(key)
                    .is_some_and(|cell| cell.action == PanelAction::Predictions)
            })
        {
            if let Some(row) = self.rows.last_mut() {
                let end = row
                    .iter()
                    .position(|key| matches!(key, Key::Column(..)))
                    .unwrap_or(row.len());
                row.insert(end, Key::Predictions);
            }
        }
    }
    fn words_that_fit(&self) -> usize {
        const WORD_PITCH: f64 = 112.0;
        let gap = crate::scan_panel::KEY_GAP;
        let columns = (0..self.drawn_columns())
            .map(|column| self.extras.column_width(column) * KEY_WIDTH + gap)
            .sum::<f64>();
        let keys = self.widest_keys() * KEY_WIDTH;
        let width = (self.available_width - 32.0) * keys / (keys + columns);
        let cells = ((width.min(keys) + gap) / WORD_PITCH) as usize;
        cells.saturating_sub(1).clamp(SIDE_WORDS, MAX_ABOVE)
    }
    fn shows_number_line(&self) -> bool {
        self.number_line && self.pages == Pages::Showing(Page::Letters)
    }
    fn shows_predictions(&self) -> bool {
        self.prediction_enabled
            && self.pages.current() == Page::Letters
            && !self.pages.positioning()
    }
    pub(crate) fn accepts_predictions(&self) -> bool {
        self.shows_predictions() && self.modifiers[1..].iter().all(|m| *m == Modifier::Off)
    }
    /// Call once on entering a custom panel. Its scanner owns any wait after
    /// selecting a word, so the off-screen keyboard must not wait as well.
    pub(crate) fn prepare_panel_predictions(&mut self, enabled: bool) {
        let mut keyboard = Self::configured(self.mac, Default::default());
        keyboard.dock = self.dock;
        keyboard.layout = self.layout;
        keyboard.configure_predictions(enabled, PredictionPosition::Tile);
        *self = keyboard;
    }
    fn left_predictions(&self) -> bool {
        self.grid_start.is_none()
            && self.shows_predictions()
            && self.prediction_position == PredictionPosition::Left
    }
    fn prediction_row_active(&self) -> bool {
        if !self.shows_predictions() {
            return false;
        }
        let (row, columns) = self.scan.highlight(&self.rows);
        if self.grid_start.is_some() {
            return self.rows[row].first() != Some(&Key::Back);
        }
        let highlighted = self.scan.highlighted(&self.rows);
        if highlighted.iter().any(|&key| {
            self.is_prediction_cell(key) && (highlighted.len() == 1 || !self.unavailable(key))
        }) {
            return true;
        }
        if !self.left_predictions() {
            return self.prediction_position == PredictionPosition::Above && row == 0;
        }
        // A replacement must not become selectable under the highlight.
        // More can occupy a whole row or share one with ordinary keys.
        let first_only = columns.as_ref().is_some_and(|range| range == &(0..1));
        match self.rows[row].first() {
            Some(Key::MorePredictions) => first_only || self.rows[row].len() == 1,
            Some(Key::Prediction(slot)) => {
                first_only
                    || (columns.is_none_or(|range| range.contains(&0))
                        && self.prediction_word(*slot).is_some())
            }
            _ => false,
        }
    }
    pub(crate) fn prediction_word(&self, slot: usize) -> Option<&str> {
        self.predictions.as_ref()?.words.get(slot)?.as_deref()
    }
    pub(crate) fn displayed_prediction(&self) -> Option<u64> {
        self.predictions.as_ref().map(|b| b.token)
    }
    pub fn predictions(&mut self, batch: Option<crate::prediction::worker::Batch>, failed: bool) {
        let leave_grid = self.grid_start.is_some()
            && (failed
                || batch.is_none()
                || self.displayed_prediction() != batch.as_ref().map(|b| b.token));
        if leave_grid {
            self.grid_start = None;
            self.predictions = None;
        }
        let layout_changed = self.prediction_failed != failed || leave_grid;
        self.prediction_failed = failed;
        self.prediction_loading = false;
        if failed {
            self.predictions = None;
            self.queued_predictions = None;
        }
        if layout_changed {
            self.rebuild_rows_keeping_pause();
        }
        if batch.is_none() {
            self.predictions = None;
            self.queued_predictions = None;
            if layout_changed && !self.scan.suspended {
                self.skip_disabled(false);
            }
            return;
        }
        if self.waiting_after_selection {
            self.predictions = batch;
            self.queued_predictions = None;
            return;
        }
        if self.prediction_row_active() {
            if self.displayed_prediction() != batch.as_ref().map(|b| b.token) {
                self.predictions = None;
                self.queued_predictions =
                    batch.map(|batch| (self.scan.position(&self.rows).0, batch));
            }
        } else {
            self.predictions = batch;
            self.queued_predictions = None;
            if self.prefer_predictions
                && self.prediction_position != PredictionPosition::Tile
                && !self.pages.positioning()
                && self.scan.options.direction == crate::scan_preferences::Direction::Forward
                && self
                    .predictions
                    .as_ref()
                    .is_some_and(|b| b.words.iter().any(Option::is_some))
            {
                self.scan.nav.reset();
                self.scan.reset_clock();
                self.prefer_predictions = false;
            }
        }
    }
    fn retry_predictions(&mut self) {
        self.prediction_failed = false;
        self.prediction_loading = true;
        self.predictions = None;
        self.queued_predictions = None;
        self.rebuild_rows();
        self.wait_after_choosing();
    }
    fn more_start(&self) -> usize {
        if self.left_predictions() {
            SIDE_WORDS
        } else {
            self.above_words
        }
    }
    fn has_words_from(&self, start: usize) -> bool {
        (start..crate::prediction::SLOTS).any(|i| self.prediction_word(i).is_some())
    }
    fn unavailable(&self, key: Key) -> bool {
        if let Some(index) = self.extra_prediction_index(key) {
            return !self.accepts_predictions() || self.prediction_word(index).is_none();
        }
        match key {
            Key::Prediction(slot) => self.prediction_word(slot).is_none(),
            Key::MorePredictions => !self.has_words_from(self.more_start()),
            Key::Predictions => !self.has_words_from(0),
            Key::Extra(..) | Key::Column(..)
                if self
                    .cell(key)
                    .is_some_and(|cell| cell.action == PanelAction::Predictions) =>
            {
                !self.accepts_predictions() || !self.has_words_from(0)
            }
            _ => false,
        }
    }
    pub(crate) fn open_predictions(&mut self) {
        self.open_grid(0);
    }
    fn open_grid(&mut self, start: usize) {
        if !self.accepts_predictions() || self.prediction_failed || !self.has_words_from(start) {
            self.cancel_activation();
            return;
        }
        self.grid_start = Some(start);
        self.show_chosen_page();
    }
    fn disabled(&self) -> bool {
        if self.scan.nav.escaping() {
            return false;
        }
        self.scan
            .highlighted(&self.rows)
            .iter()
            .all(|&key| self.unavailable(key))
    }
    fn skip_disabled(&mut self, automatic: bool) {
        for _ in 0..self.rows.iter().map(Vec::len).sum::<usize>() + 1 {
            if let Some((row, batch)) = self.queued_predictions.take() {
                if self.scan.position(&self.rows).0 == row && self.prediction_row_active() {
                    self.queued_predictions = Some((row, batch));
                } else {
                    self.predictions = Some(batch);
                }
            }
            if !self.disabled() {
                break;
            }
            self.scan.skip_disabled(automatic);
        }
    }
    pub fn suspended(&self) -> bool {
        self.scan.suspended
    }
    fn restart(&mut self) {
        self.waiting_after_selection = false;
        self.prefer_predictions = true;
        self.scan.restart();
        self.skip_disabled(false);
    }
    /// Carries on from the key just chosen, where the user chose to stay.
    /// Suggestions then do not pull the highlight to their row.
    /// A suggestion is not stayed at: its row is about to be replaced, and
    /// new suggestions are held back while the highlight is in it.
    fn restart_after_selection(&mut self) {
        if !self.scan.stays_at_selection() || self.prediction_row_active() {
            return self.restart();
        }
        self.waiting_after_selection = false;
        self.prefer_predictions = false;
        self.scan.restart_in_place();
    }
    pub(crate) fn reset_scan_clock(&mut self) {
        self.scan.reset_clock();
    }
    pub fn remaining(&self, period: u64) -> Option<crate::scanning::ScanProgress> {
        self.scan.remaining(period, &self.rows)
    }
    pub fn advance(&mut self, ms: u64, period: u64) {
        if self.scan.advance(ms, period) {
            self.prefer_predictions = false;
            self.skip_disabled(true);
        }
    }
    #[cfg(test)]
    pub fn handle(&mut self, action: Action) -> Option<Output> {
        self.handle_with_context(action, None)
    }
    pub fn handle_with_context(
        &mut self,
        action: Action,
        context: Option<TypingContext>,
    ) -> Option<Output> {
        self.layout_save_error = false;
        self.discard_stale_context(context);
        if self.scan.pending() {
            return None;
        }
        if self.scan.suspended {
            if action == Action::Select {
                if self.scan.resumes_in_place() {
                    self.waiting_after_selection = false;
                    self.scan.restart_interval();
                    self.skip_disabled(false);
                } else if self.waiting_after_selection && !self.error {
                    self.restart_after_selection();
                } else {
                    self.error = false;
                    self.error_reason = None;
                    self.restart();
                }
            }
            return None;
        }
        self.prefer_predictions = false;
        if self.disabled() && action == Action::Select {
            self.scan.restart_interval();
            self.skip_disabled(false);
            return None;
        }
        if let Some(key) = self.scan.handle(action) {
            return self.choose_with_context(key, context);
        }
        self.skip_disabled(false);
        None
    }
    #[cfg(test)]
    pub(crate) fn choose(&mut self, key: Key) -> Option<Output> {
        self.choose_with_context(key, None)
    }
    pub(crate) fn prediction_pending(&self) -> bool {
        self.pending_typed == Some(PendingTyped::Prediction)
    }
    pub(crate) fn choose_prediction(&mut self, index: usize) -> Option<Output> {
        if !self.accepts_predictions() {
            return None;
        }
        self.prediction_word(index)?;
        let token = self.displayed_prediction()?;
        self.activation = Some(self.scan.begin_activation()?);
        self.pending_typed = Some(PendingTyped::Prediction);
        Some(Output::Prediction { token, index })
    }
    fn stroke(&self, key: Key) -> Stroke {
        let mut modifiers = self.modifiers.map(|m| m != Modifier::Off);
        if self.auto_shift
            && (!matches!(key, Key::Character(base, _) if base.is_ascii_alphabetic())
                || modifiers[1..].iter().any(|modifier| *modifier))
        {
            modifiers[0] = false;
        }
        Stroke {
            key,
            modifiers,
            caps: self.caps,
        }
    }
    /// Shift as a suggestion should see it. An automatic Shift after a
    /// sentence end is not reported: the worker capitalises there itself.
    pub fn prediction_shift(&self) -> crate::prediction::worker::Shift {
        use crate::prediction::worker::Shift;
        match self.modifiers[0] {
            Modifier::Off => Shift::Off,
            Modifier::Once if self.auto_shift => Shift::Off,
            Modifier::Once => Shift::Once,
            Modifier::Locked => Shift::Locked,
        }
    }
    /// Whether the next word starts a sentence, as the keyboard knows it: a
    /// sentence mark it typed, not yet followed by a letter or cancelled.
    pub fn prediction_sentence_start(&self) -> bool {
        self.capitalize_next
    }
    fn clear_auto_capital(&mut self) {
        if self.auto_shift {
            self.modifiers[0] = Modifier::Off;
            self.auto_shift = false;
        }
        self.capitalize_next = false;
        self.capital_context = None;
    }
    fn reconcile_auto_shift(&mut self) {
        if self.auto_shift {
            self.modifiers[0] = Modifier::Off;
            self.auto_shift = false;
        }
        if self.capitalize_next && !self.caps && self.modifiers[0] == Modifier::Off {
            self.modifiers[0] = Modifier::Once;
            self.auto_shift = true;
        }
    }
    fn smart_mark(&self, stroke: Stroke) -> Option<char> {
        if stroke.shortcut() {
            return None;
        }
        let mark = stroke.character()?;
        // Colon and semicolon stay literal for times, links and code.
        matches!(mark, '.' | ',' | '!' | '?').then_some(mark)
    }
    fn choose_with_context(&mut self, key: Key, context: Option<TypingContext>) -> Option<Output> {
        self.discard_stale_context(context);
        match key {
            Key::Predictions => {
                self.open_predictions();
                return None;
            }
            Key::MorePredictions => {
                self.open_grid(self.more_start());
                return None;
            }
            Key::Back if self.grid_start.is_some() => {
                self.grid_start = None;
                self.show_chosen_page();
                return None;
            }
            Key::RetryPrediction if self.prediction_failed => {
                self.retry_predictions();
                return Some(Output::RetryPrediction);
            }
            Key::RetryPrediction => return None,
            Key::Dictation => {
                self.activation = self.scan.begin_activation();
                self.activation?;
                // What is dictated outdates the suggestions, as typing does.
                self.predictions = None;
                self.queued_predictions = None;
                self.pending_typed = Some(PendingTyped::Dictation);
                return Some(Output::Dictation);
            }
            Key::Prediction(index) => return self.choose_prediction(index),
            Key::Modifier(i) => {
                if i == 0 && self.capitalize_next {
                    let automatic = self.auto_shift;
                    self.clear_auto_capital();
                    if !automatic {
                        self.modifiers[i] = self.modifiers[i].next();
                    }
                } else {
                    self.modifiers[i] = self.modifiers[i].next();
                }
            }
            Key::Caps => {
                self.caps = !self.caps;
                self.reconcile_auto_shift();
            }
            Key::Page(page) => {
                self.pages = Pages::Showing(page);
                self.show_chosen_page();
                return None;
            }
            Key::Numbers => {
                let shown = self.shows_number_line();
                if self.pages.current() == Page::Letters {
                    self.continue_after_selection();
                } else {
                    self.pages = Pages::Showing(Page::Letters);
                    self.show_chosen_page();
                }
                // From another page the line may already be on, and only
                // needed the Letters page to show.
                if shown || !self.number_line {
                    return Some(Output::NumberLine(!shown));
                }
                return None;
            }
            Key::Layout => {
                self.continue_after_selection();
                return Some(Output::Layout(match self.layout {
                    crate::point_scan::KeyboardLayout::Qwerty => {
                        crate::point_scan::KeyboardLayout::SimpleQwerty
                    }
                    crate::point_scan::KeyboardLayout::SimpleQwerty => {
                        crate::point_scan::KeyboardLayout::CommonLetters
                    }
                    crate::point_scan::KeyboardLayout::CommonLetters => {
                        crate::point_scan::KeyboardLayout::Qwerty
                    }
                }));
            }
            Key::Dock | Key::Back => {
                self.pages.set_positioning(key == Key::Dock);
                self.show_chosen_page();
                return None;
            }
            Key::Position(dock) => {
                self.dock = dock;
                self.pages.set_positioning(false);
                self.show_chosen_page();
                return None;
            }
            Key::Close => return Some(Output::Close),
            Key::Extra(..) | Key::Column(..) => {
                let action = self.cell(key)?.action.clone();
                match action {
                    PanelAction::Prediction => {
                        return self.choose_prediction(self.extra_prediction_index(key)?);
                    }
                    PanelAction::HidePanel => return Some(Output::Tile(key)),
                    PanelAction::Pause => {
                        self.scan.wait();
                        return None;
                    }
                    PanelAction::Reverse => {
                        self.scan.reverse_after_selection();
                        return None;
                    }
                    _ => {}
                }
                if crate::panel_extras::leaves(&action) {
                    return Some(Output::Tile(key));
                }
                // Typed or run like a key: the scan waits for the result.
                self.predictions = None;
                self.queued_predictions = None;
                self.activation = self.scan.begin_activation();
                self.activation?;
                self.pending_typed = Some(PendingTyped::Other);
                return Some(Output::Tile(key));
            }
            Key::Character(..) | Key::DecimalPoint | Key::Named(_) => {
                let decimal_point = key == Key::DecimalPoint;
                let stroke = self.stroke(if decimal_point {
                    Key::Character('.', '.')
                } else {
                    key
                });
                if stroke.character() == Some(' ')
                    && self.owned_space.is_some()
                    && self.owned_space == context
                {
                    self.continue_after_selection();
                    return None;
                }
                self.predictions = None;
                self.queued_predictions = None;
                self.activation = self.scan.begin_activation();
                self.activation?;
                let mark = if decimal_point {
                    None
                } else {
                    self.smart_mark(stroke)
                };
                if let Some(mark) = mark {
                    self.pending_typed = Some(PendingTyped::Punctuation(mark));
                    return Some(Output::Punctuation(Punctuation {
                        mark,
                        owned_space: self.owned_space.filter(|saved| Some(*saved) == context),
                    }));
                }
                self.pending_typed = Some(if matches!(stroke.key, Key::Named(_)) {
                    PendingTyped::Navigation
                } else {
                    stroke
                        .character()
                        .filter(|_| !stroke.shortcut())
                        .map_or(PendingTyped::Other, PendingTyped::Character)
                });
                return Some(Output::Stroke(stroke));
            }
        }
        self.continue_after_selection();
        None
    }
    pub fn succeeded(&mut self) -> bool {
        self.succeeded_with_context(None)
    }
    pub fn succeeded_with_context(&mut self, context: Option<TypingContext>) -> bool {
        let completed = self
            .activation
            .take()
            .is_some_and(|revision| self.scan.complete_activation(revision));
        if completed {
            let typed = self.pending_typed.take();
            let retain_auto_shift = self.auto_shift
                && (matches!(
                    typed,
                    Some(PendingTyped::Character(character)) if !character.is_alphabetic()
                ) || matches!(
                    typed,
                    Some(PendingTyped::Punctuation(_) | PendingTyped::Prediction)
                ));
            for (index, modifier) in self.modifiers.iter_mut().enumerate() {
                if *modifier == Modifier::Once && !(index == 0 && retain_auto_shift) {
                    *modifier = Modifier::Off;
                }
            }
            match typed {
                Some(PendingTyped::Character(character)) => {
                    self.owned_space = if character == ' ' { context } else { None };
                    if character.is_alphabetic() {
                        self.clear_auto_capital();
                    }
                }
                Some(PendingTyped::Punctuation(mark)) => {
                    self.owned_space = context;
                    if matches!(mark, '.' | '!' | '?') {
                        self.capitalize_next = true;
                        self.capital_context = context;
                        self.reconcile_auto_shift();
                    }
                }
                Some(PendingTyped::Navigation) => {
                    self.owned_space = None;
                    self.clear_auto_capital();
                }
                Some(PendingTyped::Other | PendingTyped::Dictation) => {
                    self.owned_space = None;
                    self.clear_auto_capital();
                }
                Some(PendingTyped::Prediction) | None => {}
            }
            self.activation = None;
            self.continue_after_selection();
        }
        completed
    }
    /// Carries on after a selection, as the user chose.
    fn continue_after_selection(&mut self) {
        self.restart_after_selection();
        self.wait_after_choosing();
    }
    /// The page changed by a selection scans from its beginning.
    fn show_chosen_page(&mut self) {
        self.rebuild_rows();
        self.restart();
        self.wait_after_choosing();
    }
    /// Waits for Select where the scan is, if the user chose to wait after a
    /// selection.
    fn wait_after_choosing(&mut self) {
        if self.scan.waits_after_selection() {
            self.waiting_after_selection = true;
            self.prefer_predictions = false;
            self.scan.suspended = true;
        }
    }
    /// The keyboard has opened. It waits for Select first if the user chose
    /// to wait after a selection.
    pub fn opened(&mut self) {
        if self.scan.waits_after_selection() {
            self.scan.wait();
        }
    }
    /// Waits for Select before scanning from the beginning.
    pub fn wait(&mut self) {
        self.scan.wait();
    }
    /// A repeating key was stopped by a switch. Scanning carries on as it
    /// does after typing.
    pub fn repeat_stopped(&mut self) {
        self.continue_after_selection();
    }
    pub(crate) fn resume_typing_from(&mut self, previous: &Self) {
        self.pages = previous.pages;
        self.owned_space = previous.owned_space;
        self.capitalize_next = previous.capitalize_next;
        self.capital_context = previous.capital_context;
        self.reconcile_auto_shift();
        self.rebuild_rows();
    }
    pub fn prediction_inserted(
        &mut self,
        trailing_space: bool,
        contains_letter: bool,
        context: Option<TypingContext>,
    ) {
        self.owned_space = if trailing_space { context } else { None };
        if contains_letter {
            self.clear_auto_capital();
        }
    }
    fn discard_stale_context(&mut self, context: Option<TypingContext>) {
        if self.owned_space.is_some() && self.owned_space != context {
            self.owned_space = None;
        }
        if self.capital_context.is_some() && self.capital_context != context {
            self.clear_auto_capital();
        }
    }
    /// The caret may be somewhere else. The suggestions, the automatic capital
    /// and the automatic space belonged to the text typed before.
    pub fn forget_typed(&mut self) {
        self.owned_space = None;
        self.clear_auto_capital();
        self.predictions(None, self.prediction_failed);
    }
    /// Typing continues in another window. What was typed and suggested
    /// stays behind; the keys latched and the highlight do not change.
    pub fn typing_moved(&mut self) {
        self.forget_typed();
        self.pending_typed = None;
        // A suggestion being typed was abandoned with its window.
        if self.activation.take().is_some() {
            self.restart();
            self.wait_after_choosing();
        }
    }
    #[cfg(test)]
    fn reset_context(&mut self) {
        self.modifiers = [Modifier::Off; 4];
        self.caps = false;
        self.typing_moved();
        self.restart();
    }
    /// The key failed; the Dictation key also says why.
    pub fn failed_because(&mut self, reason: String) {
        let dictation = self.pending_typed == Some(PendingTyped::Dictation);
        self.failed();
        self.error_reason = dictation.then_some(reason);
    }
    /// The key was not sent, for `reason`. Nothing failed, so what is held
    /// stays held; the keyboard says why and waits for Select.
    pub fn refused(&mut self, reason: &str) {
        self.activation = None;
        self.pending_typed = None;
        self.restart();
        self.error_reason = Some(reason.to_owned());
        self.error = true;
        self.scan.suspended = true;
    }
    pub fn failed(&mut self) {
        self.error_reason = None;
        self.modifiers = [Modifier::Off; 4];
        self.caps = false;
        self.activation = None;
        self.owned_space = None;
        self.capitalize_next = false;
        self.auto_shift = false;
        self.capital_context = None;
        self.pending_typed = None;
        self.restart();
        self.error = true;
        self.scan.suspended = true;
    }
    /// Key glyphs drawn at the letter size. Shift is not here: its state text
    /// joins the glyph, and the key must not change size between states.
    pub const LARGE_GLYPHS: [&'static str; 8] = [
        "\u{232B}", "\u{21A9}", "\u{21E5}", "\u{2326}", "↑", "↓", "←", "→",
    ];
    /// The text drawn on a key. Utility keys with a standard symbol show the
    /// glyph; `label` keeps the readable name for the status line.
    fn display(&self, key: Key) -> String {
        match key {
            Key::Named("Backspace") => "\u{232B}".into(),
            Key::Named("Enter") => "\u{21A9}".into(),
            Key::Named("Tab") => "\u{21E5}".into(),
            Key::Named("Delete") => "\u{2326}".into(),
            // The suffix is shared with `label`, so tile and status agree.
            Key::Modifier(0) => format!("{}{}", self.shift_glyph(), self.modifiers[0].suffix()),
            // Mac keyboards and menus mark these keys with symbols. The short
            // word keeps the symbol and its name on one line of the key.
            Key::Modifier(i @ 1..=3) if self.mac => format!(
                "{}{}",
                ["\u{2303} Ctrl", "\u{2325} Opt", "\u{2318} Cmd"][i - 1],
                self.modifiers[i].suffix()
            ),
            _ => self.label(key),
        }
    }
    /// macOS shows the Apple Shift symbol, which the system font draws well.
    /// Segoe UI Symbol draws that symbol thin and small, so Windows uses the
    /// heavy upwards arrow instead.
    fn shift_glyph(&self) -> &'static str {
        if self.mac {
            "\u{21E7}"
        } else {
            "\u{2B06}"
        }
    }
    fn label(&self, key: Key) -> String {
        if let Some(index) = self.extra_prediction_index(key) {
            return if self.accepts_predictions() {
                self.label(Key::Prediction(index))
            } else {
                String::new()
            };
        }
        match key {
            Key::Prediction(i) => self.prediction_word(i).unwrap_or_default().to_owned(),
            Key::MorePredictions | Key::Predictions if self.unavailable(key) => String::new(),
            Key::MorePredictions => "More".into(),
            Key::Predictions => PanelAction::Predictions.label(),
            Key::RetryPrediction => "Retry predictions".into(),
            Key::Dictation => "Dictation".into(),
            Key::Character(' ', _) => "Space".into(),
            Key::Character(..) => self.stroke(key).character().unwrap().to_string(),
            Key::DecimalPoint => ".".into(),
            Key::Named(name) => match name {
                "ArrowUp" => "↑",
                "ArrowDown" => "↓",
                "ArrowLeft" => "←",
                "ArrowRight" => "→",
                "PageUp" => "Page Up",
                "PageDown" => "Page Down",
                "PrintScreen" => "Print Screen",
                "ScrollLock" => "Scroll Lock",
                "Escape" => "Esc",
                _ => name,
            }
            .into(),
            Key::Modifier(i) => format!(
                "{}{}",
                match i {
                    0 => "Shift",
                    1 => "Ctrl",
                    2 =>
                        if self.mac {
                            "Option"
                        } else {
                            "Alt"
                        },
                    _ =>
                        if self.mac {
                            "Command"
                        } else {
                            "Windows"
                        },
                },
                self.modifiers[i].suffix()
            ),
            Key::Caps => if self.caps {
                "Caps lock\nOn"
            } else {
                "Caps lock"
            }
            .into(),
            Key::Page(page) => page.name().into(),
            // Named for what it does, so it does not read as a page.
            Key::Numbers => if self.shows_number_line() {
                "Hide numbers"
            } else {
                "Show numbers"
            }
            .into(),
            Key::Layout => match self.layout {
                crate::point_scan::KeyboardLayout::Qwerty => "Use simple QWERTY",
                crate::point_scan::KeyboardLayout::SimpleQwerty => "Use common letters",
                crate::point_scan::KeyboardLayout::CommonLetters => "Use QWERTY",
            }
            .into(),
            Key::Dock => crate::scan_panel::POSITION_PAGE.into(),
            Key::Position(dock) => crate::scan_panel::position_label(dock, self.dock),
            Key::Back => "Back".into(),
            Key::Close => self
                .close_to
                .as_ref()
                .map_or_else(|| "Close keyboard".into(), CloseTo::label),
            Key::Extra(..) | Key::Column(..) => self
                .cell(key)
                .map(|cell| cell.label.clone())
                .unwrap_or_default(),
        }
    }
    fn weight(&self, key: Key) -> f64 {
        match key {
            Key::Extra(row, column) => {
                self.extras
                    .row_weight(row, column, self.widest_keys(), KEY_WIDTH)
            }
            Key::Column(column, _) => self.extras.column_width(column),
            Key::Character(' ', _) => 4.0,
            Key::Named("Backspace" | "Enter") => 1.9,
            Key::Named("Tab") | Key::Caps | Key::Modifier(_) => 1.6,
            Key::Close
            | Key::Numbers
            | Key::Dock
            | Key::Layout
            | Key::RetryPrediction
            | Key::Dictation => 1.5,
            // Room for "Navigation" on the narrow pages.
            Key::Page(_) => 1.3,
            Key::Predictions => 2.0,
            Key::Prediction(_) | Key::MorePredictions => self.prediction_weight(),
            _ => 1.0,
        }
    }
    /// Without columns every row stretches across the keyboard, so slots
    /// share it equally. With columns, rows keep their natural widths, so
    /// the slots widen to span the widest row of keys instead of leaving a
    /// blank beside them.
    fn prediction_weight(&self) -> f64 {
        if self.drawn_columns() == 0 && !self.left_predictions() {
            return 1.0;
        }
        let slots = if self.left_predictions() {
            SIDE_WORDS
        } else {
            self.above_words + 1
        } as f64;
        let gaps = (slots - 1.0) * crate::scan_panel::KEY_GAP / KEY_WIDTH;
        ((self.widest_keys() - gaps) / slots).max(1.0)
    }
    /// The key's role and whether it is on. The panel sets whether it is
    /// row scanned.
    fn style(&self, key: Key) -> TileStyle {
        TileStyle {
            icon: self.cell(key).map(Cell::icon),
            role: match key {
                Key::Extra(..) | Key::Column(..) => self
                    .cell(key)
                    .map_or(TileRole::Utility, crate::panel_extras::role),
                Key::Character(..) | Key::DecimalPoint => TileRole::Character,
                Key::Page(page) => self.pages.current().role_of(page),
                Key::Numbers
                | Key::Layout
                | Key::Dock
                | Key::Back
                | Key::Close
                | Key::MorePredictions
                | Key::Predictions
                | Key::RetryPrediction => TileRole::Toolbar,
                _ => TileRole::Utility,
            },
            active: match key {
                Key::Modifier(i) => self.modifiers[i] != Modifier::Off,
                Key::Caps => self.caps,
                Key::Page(page) => self.pages == Pages::Showing(page),
                Key::Position(dock) => self.dock == dock,
                _ => false,
            },
            row_scan: None,
            strip: Default::default(),
        }
    }
    pub fn frame(&self, screen: Rect, units: f64) -> Frame {
        self.frame_repeating(screen, units, None)
    }
    /// Marks the repeating key as active and labels it, while hiding the scan
    /// highlight so it cannot suggest that Select will choose another key.
    pub fn frame_repeating(&self, screen: Rect, units: f64, repeating: Option<Key>) -> Frame {
        self.panel(repeating)
            .frame_with_left_column(screen, units, self.left_predictions())
    }
    /// The key drawn at `point` in `frame`, this keyboard's frame, by row and
    /// place in the row, when it is one that can be chosen.
    pub fn cell_at(&self, frame: &Frame, point: (f64, f64)) -> Option<(usize, usize)> {
        self.panel(None).cell_at(frame, point)
    }
    /// Puts the highlight on the key at `row` and `column`, so that Select
    /// chooses it. False when it cannot be chosen now.
    pub fn go_to(&mut self, row: usize, column: usize) -> bool {
        if !self.scan.go_to(&self.rows, row, column) {
            return false;
        }
        // The scan no longer waits, and the highlight stays where it was put.
        self.waiting_after_selection = false;
        self.prefer_predictions = false;
        true
    }
    fn panel(&self, repeating: Option<Key>) -> Panel {
        let message = if self.error {
            Some(match &self.error_reason {
                Some(reason) => format!("{reason} · Select to carry on"),
                None => "Input failed · Select to try again".to_owned(),
            })
        } else if self.layout_save_error {
            Some("Could not save keyboard setting".to_owned())
        } else {
            None
        };
        let panel = Panel::from_scanner(
            &self.scan,
            &self.rows,
            repeating.is_none() && !self.scan.suspended && !self.disabled(),
            if self.grid_start.is_some() {
                crate::panel_actions::PREDICTIONS_LABEL
            } else {
                crate::panel_extras::Target::Keyboard.title()
            },
            crate::builtin_panels::panel_color(crate::panel_actions::BuiltInPanel::Keyboard),
        );
        Panel {
            key_width: if self.grid_start.is_some() {
                190.0
            } else if self.pages.positioning() {
                128.0
            } else {
                KEY_WIDTH
            },
            rows: self
                .rows
                .iter()
                .map(|row| self.drawn_row(row, repeating))
                .collect(),
            message,
            dock: self.dock,
            ..panel
        }
    }
    /// A key as the keyboard draws it, marked when it is `repeating`.
    fn tile(&self, key: Key, repeating: Option<Key>) -> PanelKey {
        let style = self.style(key);
        let tile = PanelKey {
            icon: style.icon,
            text: self.display(key),
            weight: self.weight(key),
            role: style.role,
            active: style.active,
            blank: false,
            // An empty suggestion slot keeps its place so the others do
            // not move under the scan.
            hidden: self.unavailable(key),
        };
        if repeating == Some(key) {
            tile.repeating(Repeat::for_key(self.cell(key).map(|cell| &cell.action)))
        } else {
            tile
        }
    }
    /// One row of keys as the keyboard draws it, with the columns beside it.
    fn drawn_row(&self, row: &[Key], repeating: Option<Key>) -> Vec<PanelKey> {
        let (left, row) = match row.split_first() {
            Some((&key @ (Key::Prediction(_) | Key::MorePredictions), rest))
                if self.left_predictions() =>
            {
                (Some(self.tile(key, repeating)), rest)
            }
            _ => (None, row),
        };
        let keys = self
            .drawn_keys(row)
            .into_iter()
            .filter(|key| !matches!(key, Key::Column(..)))
            .map(|key| self.tile(key, repeating))
            .collect();
        let mut drawn = self.extras.lay_out_row(
            keys,
            self.widest_keys(),
            KEY_WIDTH,
            self.drawn_columns(),
            |column| {
                row.iter()
                    .find(|key| matches!(key, Key::Column(c, _) if *c == column))
                    .map(|&key| self.tile(key, repeating))
            },
        );
        if self.left_predictions() {
            drawn.insert(0, left.unwrap_or_else(PanelKey::blank));
        }
        drawn
    }
}

#[cfg(test)]
mod tests;
