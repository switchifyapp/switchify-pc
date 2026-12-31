pub use crate::panel_theme::PanelTheme;
use crate::scanning::ScannerColor;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Direction {
    #[default]
    Forward,
    Reverse,
}
/// Row groups are saved as a separate `rowGroups` choice, which only applies to
/// `Grouped`, so versions without them still read the pattern.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Pattern {
    #[default]
    Grouped,
    Linear,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Thickness {
    Thin,
    #[default]
    Standard,
    Thick,
}
impl Thickness {
    pub fn scale(self) -> f64 {
        match self {
            Self::Thin => 0.5,
            Self::Standard => 1.0,
            Self::Thick => 2.0,
        }
    }
}
/// Shared visual size for panels; never changes point scanning or pointer markers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PanelSize {
    Small,
    #[default]
    Medium,
    Large,
}
impl PanelSize {
    pub fn scale(self) -> f64 {
        match self {
            Self::Small => 0.8,
            Self::Medium => 1.0,
            Self::Large => 1.2,
        }
    }
}
/// Whether scanning moves on by itself after a selection that performed
/// an action.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NextScan {
    /// What the scanner has always done.
    #[default]
    Standard,
    Automatic,
    Wait,
}
/// Where scanning starts after a selection that performed an action.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StartFrom {
    /// What the scanner has always done.
    #[default]
    Standard,
    Beginning,
    Selection,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Area {
    Point,
    Menu,
    Keyboard,
    Mouse,
}
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Overrides {
    pub automatic: Option<bool>,
    pub interval_ms: Option<u64>,
    pub direction: Option<Direction>,
    pub pass_limit: Option<usize>,
    pub pattern: Option<Pattern>,
    /// Missing beside an area's own pattern means no row groups, as an area's
    /// pattern chosen before row groups existed meant.
    pub row_groups: Option<bool>,
    #[serde(deserialize_with = "deserialize_color_override")]
    pub color: Option<ScannerColor>,
    pub thickness: Option<Thickness>,
    pub next_scan: Option<NextScan>,
    pub start_from: Option<StartFrom>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Preferences {
    pub panel_size: PanelSize,
    /// Shared by every panel, like `panel_size`.
    pub panel_theme: PanelTheme,
    /// Whether built-in panels wear their own colour: on the band along
    /// their top, and on Home's tiles as shipped. Shared by every panel.
    pub panel_colors: bool,
    pub panel_opacity: u8,
    pub direction: Direction,
    pub pass_limit: usize,
    pub pattern: Pattern,
    pub row_groups: bool,
    pub thickness: Thickness,
    pub next_scan: NextScan,
    pub start_from: StartFrom,
    /// Extra time on the first item after scanning starts or enters a group,
    /// shared by menus, the keyboard and the mouse panel. 0 is off.
    pub first_item_ms: u64,
    /// How long each step inside a group takes, as a percentage of the scan
    /// rate. 100 is the same rate.
    pub group_rate_percent: u16,
    /// Plays a short tick each time the scan highlight moves. Shared by
    /// every scanner; missing means off.
    pub scan_sound: bool,
    pub scan_progress: bool,
    /// An open panel shrinks to its icon when no switch is used for
    /// `hide_panel_after_ms`. Named for when it hid instead.
    /// Shared by every panel. Missing beside a time means the settings were
    /// saved before the choice existed; see `split_hide_panel_time`.
    pub hide_panels: bool,
    /// How long an open panel goes without a switch before it shrinks. Kept
    /// while `hide_panels` is off, so turning it on again needs no setting up.
    pub hide_panel_after_ms: u64,
    /// A mouse click or touch on a tile of a menu or the keyboard chooses
    /// it, and the panel no longer passes clicks through. Shared by those
    /// panels; missing means off.
    pub touch_panels: bool,
    /// The panel Panel scanning starts on shows whenever scanning is ready,
    /// waiting for Select, and comes back when a scan ends. Shared by every
    /// panel; missing means off.
    pub keep_panel_on_screen: bool,
    pub point: Overrides,
    pub menu: Overrides,
    pub keyboard: Overrides,
    pub mouse: Overrides,
}
fn valid_group_rate(value: u16) -> bool {
    matches!(value, 100 | 150 | 200)
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            panel_size: PanelSize::Medium,
            panel_theme: PanelTheme::System,
            panel_colors: true,
            panel_opacity: 100,
            direction: Direction::Forward,
            pass_limit: 3,
            pattern: Pattern::Grouped,
            row_groups: false,
            thickness: Thickness::Standard,
            next_scan: NextScan::Standard,
            start_from: StartFrom::Standard,
            first_item_ms: 0,
            group_rate_percent: 100,
            scan_sound: false,
            scan_progress: false,
            hide_panels: false,
            hide_panel_after_ms: DEFAULT_HIDE_PANEL_AFTER_MS,
            touch_panels: false,
            keep_panel_on_screen: false,
            point: Default::default(),
            menu: Default::default(),
            keyboard: Default::default(),
            mouse: Default::default(),
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Resolved {
    pub scan_progress: bool,
    pub panel_size: PanelSize,
    pub panel_theme: PanelTheme,
    pub panel_colors: bool,
    pub automatic: bool,
    pub interval_ms: u64,
    pub direction: Direction,
    pub pass_limit: usize,
    pub pattern: Pattern,
    /// Long rows are split into groups. Only used with `Pattern::Grouped`.
    pub row_groups: bool,
    pub color: ScannerColor,
    pub thickness: Thickness,
    pub next_scan: NextScan,
    pub start_from: StartFrom,
    pub first_item_ms: u64,
    pub group_rate_percent: u16,
}
impl Default for Resolved {
    fn default() -> Self {
        Preferences::default().resolve(Area::Point, true, 1000, ScannerColor::default())
    }
}
impl Resolved {
    pub fn exhausted(self, passes: usize) -> bool {
        self.pass_limit != 0 && passes >= self.pass_limit
    }
}
fn valid_passes(value: usize) -> bool {
    matches!(value, 0 | 1 | 2 | 3 | 5)
}
const DEFAULT_HIDE_PANEL_AFTER_MS: u64 = 30_000;
/// A time to hide a panel after that this version offers, or the default.
fn offered_hide_panel_after_ms(ms: u64) -> u64 {
    if crate::timing::HIDE_PANEL_AFTER.contains_u64(ms) {
        ms
    } else {
        DEFAULT_HIDE_PANEL_AFTER_MS
    }
}
/// Hiding unused panels was once a time alone, where 0 meant off. Gives
/// preferences saved that way the separate choice: on only for a time this
/// version offers. A 0 becomes the default time. Any other time is left for
/// the caller to check.
pub(crate) fn split_hide_panel_time(preferences: &mut serde_json::Map<String, serde_json::Value>) {
    if preferences.contains_key("hidePanels") {
        return;
    }
    let Some(ms) = preferences.get("hidePanelAfterMs").map(|ms| ms.as_u64()) else {
        return;
    };
    let on = ms.is_some_and(|ms| crate::timing::HIDE_PANEL_AFTER.contains_u64(ms));
    preferences.insert("hidePanels".into(), on.into());
    if ms == Some(0) {
        preferences.insert(
            "hidePanelAfterMs".into(),
            DEFAULT_HIDE_PANEL_AFTER_MS.into(),
        );
    }
}
impl Preferences {
    /// How long an open panel goes without a switch before it shrinks to its
    /// icon, or `None` when panels stay until they are used or hidden.
    pub fn unused_panel_hides_after_ms(&self) -> Option<u64> {
        self.hide_panels
            .then(|| offered_hide_panel_after_ms(self.hide_panel_after_ms))
    }
    pub fn resolve(
        &self,
        area: Area,
        automatic: bool,
        interval_ms: u64,
        color: ScannerColor,
    ) -> Resolved {
        let local = match area {
            Area::Point => self.point,
            Area::Menu => self.menu,
            Area::Keyboard => self.keyboard,
            Area::Mouse => self.mouse,
        };
        Resolved {
            scan_progress: self.scan_progress,
            panel_size: self.panel_size,
            panel_theme: self.panel_theme,
            panel_colors: self.panel_colors,
            automatic: local.automatic.unwrap_or(automatic),
            interval_ms: local
                .interval_ms
                .filter(|v| crate::timing::SCAN_RATE.within(*v))
                .unwrap_or(interval_ms),
            direction: local.direction.unwrap_or(self.direction),
            pass_limit: local.pass_limit.filter(|v| valid_passes(*v)).unwrap_or(
                if valid_passes(self.pass_limit) {
                    self.pass_limit
                } else {
                    3
                },
            ),
            pattern: if area == Area::Point {
                Pattern::Grouped
            } else {
                local.pattern.unwrap_or(self.pattern)
            },
            row_groups: area != Area::Point
                && local
                    .row_groups
                    .unwrap_or(local.pattern.is_none() && self.row_groups),
            color: scanning_color(local.color.unwrap_or(color)),
            thickness: local.thickness.unwrap_or(self.thickness),
            next_scan: local.next_scan.unwrap_or(self.next_scan),
            start_from: local.start_from.unwrap_or(self.start_from),
            first_item_ms: if crate::timing::FIRST_ITEM.contains_u64(self.first_item_ms) {
                self.first_item_ms
            } else {
                0
            },
            group_rate_percent: if valid_group_rate(self.group_rate_percent) {
                self.group_rate_percent
            } else {
                100
            },
        }
    }
}
// White remains a valid cursor-overlay colour. Legacy scanning settings use
// blue instead, without discarding the rest of their saved preferences.
fn scanning_color(color: ScannerColor) -> ScannerColor {
    if color == ScannerColor::White {
        ScannerColor::Blue
    } else {
        color
    }
}
pub fn deserialize_scanner_color<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<ScannerColor, D::Error> {
    ScannerColor::deserialize(deserializer).map(scanning_color)
}
fn deserialize_color_override<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<ScannerColor>, D::Error> {
    Option::<ScannerColor>::deserialize(deserializer).map(|color| color.map(scanning_color))
}
pub fn deserialize_preferences<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Preferences, D::Error> {
    let mut value = serde_json::Value::deserialize(deserializer)?;
    // A choice this version does not know must not cost the other settings.
    for area in ["point", "menu", "keyboard", "mouse"] {
        if let Some(local) = value.get_mut(area) {
            let overrides: Overrides = read_field_by_field(local.take());
            *local = serde_json::to_value(overrides).unwrap_or_default();
        }
    }
    if let Some(saved) = value.as_object_mut() {
        split_hide_panel_time(saved);
    }
    let mut preferences: Preferences = read_field_by_field(value);
    if !matches!(preferences.panel_opacity, 50 | 60 | 70 | 80 | 90 | 100) {
        preferences.panel_opacity = Preferences::default().panel_opacity;
    }
    if !valid_passes(preferences.pass_limit) {
        preferences.pass_limit = 3;
    }
    if !crate::timing::FIRST_ITEM.contains_u64(preferences.first_item_ms) {
        preferences.first_item_ms = 0;
    }
    if !valid_group_rate(preferences.group_rate_percent) {
        preferences.group_rate_percent = 100;
    }
    preferences.hide_panel_after_ms = offered_hide_panel_after_ms(preferences.hide_panel_after_ms);
    for local in [
        &mut preferences.point,
        &mut preferences.menu,
        &mut preferences.keyboard,
        &mut preferences.mouse,
    ] {
        local.interval_ms = local
            .interval_ms
            .filter(|v| crate::timing::SCAN_RATE.within(*v));
        local.pass_limit = local.pass_limit.filter(|v| valid_passes(*v));
    }
    Ok(preferences)
}
/// Reads `value` one field at a time when it does not read whole, so a field
/// this version cannot read, such as a choice saved by a newer version, falls
/// back to its default alone. A new field is covered without listing it here.
/// Only a scanner's own choice may be absent, which is saved as null, because
/// only `Overrides` holds `Option`s.
fn read_field_by_field<T: serde::de::DeserializeOwned + Default>(value: serde_json::Value) -> T {
    if let Ok(read) = T::deserialize(&value) {
        return read;
    }
    let serde_json::Value::Object(fields) = value else {
        return T::default();
    };
    let mut kept = serde_json::Value::Object(serde_json::Map::new());
    for (name, choice) in fields {
        if let serde_json::Value::Object(map) = &mut kept {
            map.insert(name.clone(), choice);
        }
        if T::deserialize(&kept).is_err() {
            if let serde_json::Value::Object(map) = &mut kept {
                map.remove(&name);
            }
        }
    }
    T::deserialize(&kept).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn read(value: serde_json::Value) -> Preferences {
        deserialize_preferences(value).unwrap()
    }
    #[test]
    fn invalid_panel_opacity_keeps_the_panel_visible_and_other_choices_intact() {
        for opacity in [0, 49, 55, 101, 300] {
            let prefs = read(serde_json::json!({"panelOpacity":opacity,"direction":"reverse"}));
            assert_eq!(prefs.panel_opacity, 100);
            assert_eq!(prefs.direction, Direction::Reverse);
        }
    }
    #[test]
    fn shared_panel_size_defaults_round_trips_and_ignores_local_overrides() {
        for value in [
            serde_json::json!({}),
            serde_json::json!({"panelSize":"future", "direction":"reverse"}),
        ] {
            let preferences = read(value.clone());
            assert_eq!(preferences.panel_size, PanelSize::Medium);
            if value.get("direction").is_some() {
                assert_eq!(preferences.direction, Direction::Reverse);
            }
        }
        for size in [PanelSize::Small, PanelSize::Medium, PanelSize::Large] {
            let preferences = Preferences {
                panel_size: size,
                ..Default::default()
            };
            let mut value = serde_json::to_value(&preferences).unwrap();
            value["mouse"] = serde_json::json!({"panelSize":"small"});
            let restored = read(value);
            for area in [Area::Menu, Area::Mouse, Area::Keyboard] {
                assert_eq!(
                    restored
                        .resolve(area, false, 1000, ScannerColor::Blue)
                        .panel_size,
                    size
                );
            }
        }
    }

    #[test]
    fn built_in_panel_colours_default_on_and_are_shared_by_every_panel() {
        for value in [
            serde_json::json!({}),
            serde_json::json!({"panelColors":"yes"}),
            serde_json::json!({"panelColors":null}),
        ] {
            assert!(read(value).panel_colors);
        }
        let mut value = serde_json::to_value(Preferences {
            panel_colors: false,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(value["panelColors"], false);
        // An area never has a choice of its own.
        value["menu"] = serde_json::json!({"panelColors":true});
        let restored = read(value);
        for area in [Area::Point, Area::Menu, Area::Mouse, Area::Keyboard] {
            assert!(
                !restored
                    .resolve(area, false, 1000, ScannerColor::Blue)
                    .panel_colors
            );
        }
    }

    #[test]
    fn panel_theme_defaults_to_system_and_is_shared_by_every_panel() {
        for value in [
            serde_json::json!({}),
            serde_json::json!({"panelTheme":"sepia", "direction":"reverse"}),
            serde_json::json!({"panelTheme":null}),
        ] {
            let preferences = read(value.clone());
            assert_eq!(preferences.panel_theme, PanelTheme::System);
            if value.get("direction").is_some() {
                assert_eq!(preferences.direction, Direction::Reverse);
            }
        }
        for theme in [PanelTheme::System, PanelTheme::Light, PanelTheme::Dark] {
            let preferences = Preferences {
                panel_theme: theme,
                ..Default::default()
            };
            let mut value = serde_json::to_value(&preferences).unwrap();
            assert!(value["panelTheme"].is_string());
            // An area never has a theme of its own.
            value["keyboard"] = serde_json::json!({"panelTheme":"light"});
            let restored = read(value);
            for area in [Area::Point, Area::Menu, Area::Mouse, Area::Keyboard] {
                assert_eq!(
                    restored
                        .resolve(area, false, 1000, ScannerColor::Blue)
                        .panel_theme,
                    theme
                );
            }
        }
    }

    #[test]
    fn after_selection_choices_default_to_standard_and_round_trip() {
        let saved = read(serde_json::json!({"direction":"reverse"}));
        assert_eq!(saved.next_scan, NextScan::Standard);
        assert_eq!(saved.start_from, StartFrom::Standard);
        for area in [Area::Point, Area::Menu, Area::Keyboard, Area::Mouse] {
            let resolved = saved.resolve(area, true, 1000, ScannerColor::Blue);
            assert_eq!(resolved.next_scan, NextScan::Standard);
            assert_eq!(resolved.start_from, StartFrom::Standard);
        }
        let mut chosen = Preferences {
            next_scan: NextScan::Wait,
            start_from: StartFrom::Selection,
            ..Default::default()
        };
        chosen.menu.next_scan = Some(NextScan::Automatic);
        chosen.mouse.start_from = Some(StartFrom::Beginning);
        let stored = serde_json::to_value(&chosen).unwrap();
        assert_eq!(stored["nextScan"], "wait");
        assert_eq!(stored["startFrom"], "selection");
        assert_eq!(stored["menu"]["nextScan"], "automatic");
        assert_eq!(stored["mouse"]["startFrom"], "beginning");
        assert_eq!(read(stored), chosen);
        let menu = chosen.resolve(Area::Menu, true, 1000, ScannerColor::Blue);
        assert_eq!(menu.next_scan, NextScan::Automatic);
        assert_eq!(menu.start_from, StartFrom::Selection);
        let mouse = chosen.resolve(Area::Mouse, true, 1000, ScannerColor::Blue);
        assert_eq!(mouse.next_scan, NextScan::Wait);
        assert_eq!(mouse.start_from, StartFrom::Beginning);
    }
    #[test]
    fn an_unknown_choice_falls_back_alone() {
        let saved = read(serde_json::json!({
            "direction": "reverse",
            "passLimit": 5,
            "nextScan": null,
            "startFrom": 7,
            "keyboard": {"intervalMs": 250, "nextScan": "later", "startFrom": "selection"},
            "menu": {"nextScan": "wait", "startFrom": null},
        }));
        assert_eq!(saved.direction, Direction::Reverse);
        assert_eq!(saved.pass_limit, 5);
        assert_eq!(saved.next_scan, NextScan::Standard);
        assert_eq!(saved.start_from, StartFrom::Standard);
        assert_eq!(saved.keyboard.interval_ms, Some(250));
        assert_eq!(saved.keyboard.next_scan, None);
        assert_eq!(saved.keyboard.start_from, Some(StartFrom::Selection));
        assert_eq!(saved.menu.next_scan, Some(NextScan::Wait));
        assert_eq!(saved.menu.start_from, None);
        let saved = read(serde_json::json!({"passLimit": 5, "nextScan": "sometimes"}));
        assert_eq!(saved.pass_limit, 5);
        assert_eq!(saved.next_scan, NextScan::Standard);
    }
    #[test]
    fn any_field_this_version_cannot_read_falls_back_alone() {
        // Every choice differs from its default, so a reset shows.
        let override_all = Overrides {
            automatic: Some(false),
            interval_ms: Some(2500),
            direction: Some(Direction::Reverse),
            pass_limit: Some(5),
            pattern: Some(Pattern::Linear),
            row_groups: Some(true),
            color: Some(ScannerColor::Red),
            thickness: Some(Thickness::Thick),
            next_scan: Some(NextScan::Wait),
            start_from: Some(StartFrom::Selection),
        };
        let chosen = Preferences {
            panel_size: PanelSize::Large,
            panel_theme: PanelTheme::Dark,
            panel_opacity: 70,
            panel_colors: false,
            direction: Direction::Reverse,
            pass_limit: 5,
            pattern: Pattern::Linear,
            row_groups: true,
            thickness: Thickness::Thick,
            next_scan: NextScan::Automatic,
            start_from: StartFrom::Beginning,
            first_item_ms: 1500,
            group_rate_percent: 200,
            scan_sound: true,
            scan_progress: true,
            hide_panels: true,
            hide_panel_after_ms: 45_000,
            touch_panels: true,
            keep_panel_on_screen: true,
            point: override_all,
            menu: override_all,
            keyboard: override_all,
            mouse: override_all,
        };
        let stored = serde_json::to_value(&chosen).unwrap();
        let defaults = serde_json::to_value(Preferences::default()).unwrap();
        assert_eq!(read(stored.clone()), chosen);
        let names = |value: &serde_json::Value| {
            value
                .as_object()
                .unwrap()
                .keys()
                .cloned()
                .collect::<Vec<_>>()
        };
        for name in names(&stored) {
            if stored[&name].is_object() {
                for local in names(&stored[&name]) {
                    let mut saved = stored.clone();
                    saved[&name][&local] = serde_json::json!("from a newer version");
                    let mut expected = stored.clone();
                    expected[&name][&local] = serde_json::Value::Null;
                    assert_eq!(
                        serde_json::to_value(read(saved)).unwrap(),
                        expected,
                        "{name}.{local}"
                    );
                }
            }
            let mut saved = stored.clone();
            saved[&name] = serde_json::json!("from a newer version");
            let mut expected = stored.clone();
            expected[&name] = defaults[&name].clone();
            assert_eq!(
                serde_json::to_value(read(saved)).unwrap(),
                expected,
                "{name}"
            );
        }
        // Something other than an object keeps nothing.
        assert_eq!(read(serde_json::json!("bad")), Preferences::default());
    }
    #[test]
    fn row_groups_are_saved_beside_the_pattern_older_versions_read() {
        // Saved before row groups existed.
        let saved =
            read(serde_json::json!({"pattern": "grouped", "keyboard": {"pattern": "grouped"}}));
        assert!(!saved.row_groups);
        for area in [Area::Menu, Area::Keyboard, Area::Mouse] {
            assert!(
                !saved
                    .resolve(area, true, 1000, ScannerColor::Blue)
                    .row_groups
            );
        }
        let mut chosen = Preferences {
            row_groups: true,
            ..Default::default()
        };
        chosen.menu.pattern = Some(Pattern::Linear);
        chosen.mouse.pattern = Some(Pattern::Grouped);
        let stored = serde_json::to_value(&chosen).unwrap();
        // The pattern stays one that versions without row groups know.
        assert_eq!(stored["pattern"], "grouped");
        assert_eq!(stored["rowGroups"], true);
        assert_eq!(read(stored), chosen);
        let resolve =
            |chosen: &Preferences, area| chosen.resolve(area, true, 1000, ScannerColor::Blue);
        // The keyboard inherits row groups with the shared pattern.
        assert!(resolve(&chosen, Area::Keyboard).row_groups);
        assert_eq!(resolve(&chosen, Area::Menu).pattern, Pattern::Linear);
        // An area's own pattern, saved without row groups, has none.
        assert!(!resolve(&chosen, Area::Mouse).row_groups);
        chosen.mouse.row_groups = Some(true);
        assert!(resolve(&chosen, Area::Mouse).row_groups);
        chosen.row_groups = false;
        assert!(resolve(&chosen, Area::Mouse).row_groups);
        assert!(!resolve(&chosen, Area::Keyboard).row_groups);
        // Point scanning has no rows of items.
        chosen.point.row_groups = Some(true);
        assert!(!resolve(&chosen, Area::Point).row_groups);
        // A value this version does not know is dropped alone.
        let saved = read(serde_json::json!({
            "passLimit": 5,
            "pattern": "spiral",
            "rowGroups": "yes",
            "keyboard": {"pattern": "spiral", "rowGroups": 1, "intervalMs": 250},
        }));
        assert_eq!(saved.pass_limit, 5);
        assert_eq!(saved.pattern, Pattern::Grouped);
        assert!(!saved.row_groups);
        assert_eq!(saved.keyboard.pattern, None);
        assert_eq!(saved.keyboard.row_groups, None);
        assert_eq!(saved.keyboard.interval_ms, Some(250));
    }
    #[test]
    fn first_item_and_group_timing_default_off_round_trip_and_are_shared() {
        let saved = read(serde_json::json!({"direction": "reverse"}));
        assert_eq!(saved.first_item_ms, 0);
        assert_eq!(saved.group_rate_percent, 100);
        let chosen = Preferences {
            first_item_ms: 1500,
            group_rate_percent: 200,
            ..Default::default()
        };
        let mut stored = serde_json::to_value(&chosen).unwrap();
        assert_eq!(stored["firstItemMs"], 1500);
        assert_eq!(stored["groupRatePercent"], 200);
        // An area never has timing of its own.
        stored["menu"] = serde_json::json!({"firstItemMs": 100, "groupRatePercent": 150});
        let restored = read(stored);
        assert_eq!(restored, chosen);
        for area in [Area::Menu, Area::Keyboard, Area::Mouse] {
            let resolved = restored.resolve(area, true, 1000, ScannerColor::Blue);
            assert_eq!(resolved.first_item_ms, 1500);
            assert_eq!(resolved.group_rate_percent, 200);
        }
        // Values this version does not know fall back alone.
        for (first, rate) in [
            (serde_json::json!(9000), serde_json::json!(175)),
            (serde_json::json!(750), serde_json::json!(120)),
            (serde_json::json!("slow"), serde_json::json!(-1)),
            (serde_json::json!(null), serde_json::json!(1e9)),
        ] {
            let saved = read(serde_json::json!({
                "passLimit": 5, "firstItemMs": first, "groupRatePercent": rate,
            }));
            assert_eq!(saved.pass_limit, 5);
            assert_eq!(saved.first_item_ms, 0);
            assert_eq!(saved.group_rate_percent, 100);
        }
        // Any tenth of a second up to 3 seconds is kept.
        for first in [100, 300, 2500, 3000] {
            let saved = read(serde_json::json!({ "firstItemMs": first }));
            assert_eq!(saved.first_item_ms, first);
            let resolved = Preferences {
                first_item_ms: first,
                ..Default::default()
            }
            .resolve(Area::Menu, true, 1000, ScannerColor::Blue);
            assert_eq!(resolved.first_item_ms, first);
        }
        for first in [50, 3100] {
            let saved = read(serde_json::json!({ "firstItemMs": first }));
            assert_eq!(saved.first_item_ms, 0, "{first}");
        }
    }
    #[test]
    fn hiding_an_unused_panel_defaults_off_round_trips_and_is_shared() {
        let saved = read(serde_json::json!({"direction": "reverse"}));
        assert!(!saved.hide_panels);
        assert_eq!(saved.hide_panel_after_ms, 30_000);
        assert_eq!(saved.unused_panel_hides_after_ms(), None);
        let chosen = Preferences {
            hide_panels: true,
            hide_panel_after_ms: 45_000,
            ..Default::default()
        };
        assert_eq!(chosen.unused_panel_hides_after_ms(), Some(45_000));
        // Turned off, it keeps the time for when it is on again.
        let off = Preferences {
            hide_panels: false,
            ..chosen.clone()
        };
        assert_eq!(off.unused_panel_hides_after_ms(), None);
        assert_eq!(read(serde_json::to_value(&off).unwrap()), off);
        let mut stored = serde_json::to_value(&chosen).unwrap();
        assert_eq!(stored["hidePanels"], true);
        assert_eq!(stored["hidePanelAfterMs"], 45_000);
        // An area never has a time of its own.
        stored["menu"] = serde_json::json!({"hidePanelAfterMs": 5000});
        assert_eq!(read(stored), chosen);
        // Any 5 seconds up to 5 minutes is kept.
        for ms in [5000, 10_000, 65_000, 300_000] {
            let saved = read(serde_json::json!({ "hidePanels": true, "hidePanelAfterMs": ms }));
            assert_eq!(saved.unused_panel_hides_after_ms(), Some(ms), "{ms}");
        }
        // A time this version does not offer falls back to the default
        // alone, read from a file or set without one.
        for ms in [
            serde_json::json!(0),
            serde_json::json!(1),
            serde_json::json!(4999),
            serde_json::json!(7500),
            serde_json::json!(305_000),
            serde_json::json!(u64::MAX),
            serde_json::json!(-5000),
            serde_json::json!("soon"),
            serde_json::json!(null),
        ] {
            let saved = read(
                serde_json::json!({ "passLimit": 5, "hidePanels": true, "hidePanelAfterMs": ms }),
            );
            assert_eq!(saved.pass_limit, 5);
            assert!(saved.hide_panels, "{ms}");
            assert_eq!(saved.hide_panel_after_ms, 30_000, "{ms}");
            // Saved before the on/off choice, it meant off.
            let earlier = read(serde_json::json!({ "passLimit": 5, "hidePanelAfterMs": ms }));
            assert_eq!(earlier.pass_limit, 5);
            assert!(!earlier.hide_panels, "{ms}");
            assert_eq!(earlier.hide_panel_after_ms, 30_000, "{ms}");
            if let Some(ms) = ms.as_u64() {
                let unread = Preferences {
                    hide_panels: true,
                    hide_panel_after_ms: ms,
                    ..Default::default()
                };
                assert_eq!(unread.unused_panel_hides_after_ms(), Some(30_000), "{ms}");
            }
        }
    }
    #[test]
    fn a_time_to_hide_saved_before_the_on_off_choice_still_hides_panels() {
        for ms in [5000, 45_000, 300_000] {
            let saved = read(serde_json::json!({ "hidePanelAfterMs": ms }));
            assert!(saved.hide_panels, "{ms}");
            assert_eq!(saved.unused_panel_hides_after_ms(), Some(ms), "{ms}");
        }
        // A saved choice of off is not mistaken for an older file.
        let off = read(serde_json::json!({ "hidePanels": false, "hidePanelAfterMs": 45_000 }));
        assert!(!off.hide_panels);
        assert_eq!(off.hide_panel_after_ms, 45_000);
    }
    #[test]
    fn areas_inherit_and_override_independently() {
        let mut settings = Preferences::default();
        settings.keyboard.automatic = Some(false);
        settings.keyboard.interval_ms = Some(250);
        settings.keyboard.pass_limit = Some(0);
        settings.keyboard.color = Some(ScannerColor::Red);
        let keyboard = settings.resolve(Area::Keyboard, true, 1500, ScannerColor::Green);
        assert!(!keyboard.automatic);
        assert_eq!(keyboard.interval_ms, 250);
        assert!(!keyboard.exhausted(10000));
        assert_eq!(keyboard.color, ScannerColor::Red);
        for area in [Area::Point, Area::Menu] {
            let inherited = settings.resolve(area, true, 1500, ScannerColor::Green);
            assert!(inherited.automatic);
            assert_eq!(inherited.interval_ms, 1500);
            assert_eq!(inherited.color, ScannerColor::Green);
        }
    }
    #[test]
    fn invalid_numeric_values_use_validated_defaults() {
        let settings = Preferences {
            pass_limit: 99,
            menu: Overrides {
                interval_ms: Some(0),
                pass_limit: Some(9),
                ..Default::default()
            },
            ..Default::default()
        };
        let resolved = settings.resolve(Area::Menu, true, 1000, ScannerColor::Blue);
        assert_eq!(resolved.interval_ms, 1000);
        assert_eq!(resolved.pass_limit, 3);
    }
}
