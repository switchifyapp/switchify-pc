//! Shared bitmaps for the native panel backgrounds and keys. Labels use platform fonts.
use crate::scanning::FrameTile;
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Stroke, Transform};

pub(crate) const HUD_FONT_SIZE: f64 = 18.0;
pub(crate) const HUD_PADDING: f64 = 12.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct HudStyle {
    pub appearance: crate::panel_theme::Appearance,
    pub color: crate::scanning::ScannerColor,
    pub progress: Option<f64>,
}

fn rgb([r, g, b]: [u8; 3]) -> Color {
    Color::from_rgba8(r, g, b, 255)
}

/// The native text sits over the same card on both platforms. Keep the
/// interval track in the lower padding so it never moves the label.
pub(crate) fn hud_bitmap(
    width: u32,
    height: u32,
    scale: f64,
    style: HudStyle,
) -> Result<Pixmap, String> {
    let mut image = Pixmap::new(width, height).ok_or("Cannot allocate scan prompt")?;
    let (width, height, scale) = (width as f32, height as f32, scale as f32);
    let mut paint = Paint::default();
    let palette = style.appearance.palette();
    let accent = rgb(style.appearance.highlight(style.color));
    let border = (2.0 * scale).min(width.min(height) / 4.0);
    for (inset, color) in [(0.0, accent), (border, rgb(palette.panel))] {
        paint.set_color(color);
        image.fill_path(
            &key_outline(width, height, inset, 14.0 * scale - inset),
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    if let Some(progress) = style.progress {
        let margin = 16.0 * scale;
        for (fraction, color) in [(1.0, rgb(palette.border)), (progress as f32, accent)] {
            if let Some(bar) = tiny_skia::Rect::from_xywh(
                margin,
                height - 10.0 * scale,
                (width - 2.0 * margin) * fraction,
                6.0 * scale,
            ) {
                paint.set_color(color);
                image.fill_rect(bar, &paint, Transform::identity(), None);
            }
        }
    }
    Ok(image)
}

/// The colour of a tile's label, for the platform text painters.
pub fn text_rgb(tile: &FrameTile) -> [u8; 3] {
    tile.appearance.palette().text
}

const ICON_VERTICAL_PADDING: f64 = 8.0;
/// The radius a panel's background is rounded by, before scaling.
pub const PANEL_RADIUS: f64 = 18.0;

/// Centre the icon and measured label together. Return the height above
/// the label to reserve before centring it in the remaining space.
pub(crate) fn draw_icon(bitmap: &mut Pixmap, tile: &FrameTile, label_height: f64) -> f64 {
    let Some(name) = tile.style.and_then(|style| style.icon) else {
        return 0.0;
    };
    let padding = (ICON_VERTICAL_PADDING * tile.scale).ceil();
    let gap = (4.0 * tile.scale).ceil();
    let height = f64::from(bitmap.height());
    let width = tile.rect.width.round();
    let size = (22.0 * tile.scale)
        .min(width - 2.0 * padding)
        .min(height - label_height - 2.0 * padding - gap)
        .floor();
    // Wrapped labels and repeat status take priority over a small icon.
    if size < (12.0 * tile.scale).max(8.0) {
        return 0.0;
    }
    // A row highlight can extend the bitmap beyond either edge of the key.
    let left = tile.rect.x.round() - tile.paint_rect().x.round();
    let x = left + ((width - size) / 2.0).floor();
    let y = ((height - label_height - size - gap) / 2.0).floor();
    crate::action_icons::draw(
        bitmap,
        name,
        x as f32,
        y as f32,
        size as f32,
        rgb(text_rgb(tile)),
    );
    size + gap
}

/// A panel shrunk to its icon: the band's colour, outlined so it shows on any
/// window, with the icon in the middle.
fn shrunk_panel(tile: &FrameTile, fill: [u8; 3]) -> Result<Pixmap, String> {
    let mut bitmap = Pixmap::new(
        tile.rect.width.round().max(1.0) as u32,
        tile.rect.height.round().max(1.0) as u32,
    )
    .ok_or("Cannot allocate shrunk panel")?;
    let (width, height) = (bitmap.width() as f32, bitmap.height() as f32);
    let border = (2.0 * tile.scale) as f32;
    let radius = (PANEL_RADIUS * tile.scale) as f32;
    let mut paint = Paint::default();
    for (inset, color) in [(0.0, text_rgb(tile)), (border, fill)] {
        paint.set_color(rgb(color));
        bitmap.fill_path(
            &key_outline(width, height, inset, radius - inset),
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    if let Some(icon) = tile.style.and_then(|style| style.icon) {
        let size = (width.min(height) / 2.0).floor();
        crate::action_icons::draw(
            &mut bitmap,
            icon,
            ((width - size) / 2.0).floor(),
            ((height - size) / 2.0).floor(),
            size,
            rgb(text_rgb(tile)),
        );
    }
    Ok(bitmap)
}

pub fn bitmap(tile: &FrameTile) -> Result<Pixmap, String> {
    use crate::{panel_theme::TileColor, scanning::TileRole};
    let style = tile.style;
    let palette = tile.appearance.palette();
    // A panel with a colour of its own wears it on the band along its top.
    let band = tile
        .band
        .map_or(palette.band, |color| tile.appearance.tile_fill(color));
    if style.is_some_and(|s| s.role == TileRole::ShrunkPanel) {
        return shrunk_panel(tile, band);
    }
    if tile.is_panel_background() {
        let mut bitmap = Pixmap::new(
            tile.rect.width.round().max(1.0) as u32,
            tile.rect.height.round().max(1.0) as u32,
        )
        .ok_or("Cannot allocate panel background")?;
        let mut paint = Paint::default();
        paint.set_color(rgb(palette.panel));
        let path = key_outline(
            bitmap.width() as f32,
            bitmap.height() as f32,
            0.0,
            (PANEL_RADIUS * tile.scale) as f32,
        );
        bitmap.fill_path(
            &path,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        // The menu bar band along the top, inside the rounded corners.
        let height = (crate::scan_panel::MENU_BAR_HEIGHT * tile.scale) as f32;
        if height < bitmap.height() as f32 {
            paint.set_color(rgb(band));
            let outline = band_outline(bitmap.width() as f32, height, (18.0 * tile.scale) as f32);
            bitmap.fill_path(
                &outline,
                &paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
        return Ok(bitmap);
    }
    let mut bitmap = Pixmap::new(
        tile.paint_rect().width.round().max(1.0) as u32,
        tile.rect.height.round().max(1.0) as u32,
    )
    .ok_or("Cannot allocate keyboard key")?;
    // The title sits flat on the band.
    if style.is_some_and(|s| s.role == TileRole::Title) {
        bitmap.fill(rgb(band));
        return Ok(bitmap);
    }
    // An empty slot: the panel colour with a faint dashed outline where a key
    // would be, so the row still reads as a row of slots.
    if style.is_some_and(|s| s.role == TileRole::Placeholder) {
        bitmap.fill(rgb(palette.panel));
        let width = bitmap.width() as f32;
        let height = bitmap.height() as f32;
        let stroke_width = tile.scale as f32;
        let inset = ((2.0 * tile.scale) as f32).max(stroke_width / 2.0);
        let path = key_outline(
            width,
            height,
            inset.min(width.min(height) / 4.0),
            (8.0 * tile.scale) as f32,
        );
        let mut paint = Paint::default();
        let [r, g, b] = palette.border;
        paint.set_color(Color::from_rgba8(r, g, b, PLACEHOLDER_ALPHA));
        let dash = (4.0 * tile.scale) as f32;
        bitmap.stroke_path(
            &path,
            &paint,
            &Stroke {
                width: stroke_width,
                dash: tiny_skia::StrokeDash::new(vec![dash, dash], 0.0),
                ..Default::default()
            },
            Transform::identity(),
            None,
        );
        return Ok(bitmap);
    }
    let on_band = style.is_some_and(|s| s.role == TileRole::MenuBar);
    let base = match style.map(|s| s.role) {
        Some(TileRole::Character) => palette.character,
        Some(TileRole::Utility) => palette.utility,
        Some(TileRole::MenuBar) => palette.menu_bar,
        Some(TileRole::Tinted(color)) => tile.appearance.tile_fill(color),
        Some(TileRole::CurrentPage) => tile
            .appearance
            .tile_fill(tile.band.unwrap_or(TileColor::Grey)),
        _ => palette.other,
    };
    bitmap.fill(if on_band {
        rgb(band)
    } else {
        rgb(palette.panel)
    });
    // A tile the user coloured keeps its colour while highlighted, so the
    // colour still tells the tiles apart as the scan passes. Its highlight
    // is the full border, in a row too, with a line in the text colour
    // inside it, which shows against any tile colour.
    let tinted = matches!(style.map(|s| s.role), Some(TileRole::Tinted(_)));
    let fill = if tile.selected && !tinted {
        tile.appearance.highlight_fill(tile.color)
    } else {
        base
    };
    let join = style.and_then(|style| style.row_scan).unwrap_or_default();
    let stroke_width = if tile.selected { 3.0 } else { 1.0 }
        * tile.scale as f32
        * if tile.selected {
            tile.thickness.scale() as f32
        } else {
            1.0
        };
    let inset = ((2.0 * tile.scale) as f32).max(stroke_width / 2.0);
    let radius = (if on_band { 6.0 } else { 8.0 } * tile.scale) as f32;
    let width = bitmap.width() as f32;
    let height = bitmap.height() as f32;
    // Where page keys meet, a single line divides them: the right edge of the
    // key on the left. A highlighted one is outlined all round.
    let strip = style.map(|style| style.strip).unwrap_or_default();
    let divider = Side::Square(stroke_width / 2.0);
    let side = |joined: Option<f64>, shared: Option<f64>, meeting| match (joined, shared) {
        (Some(_), _) => Side::Open,
        (None, Some(_)) => meeting,
        (None, None) => Side::Rounded,
    };
    let left = side(
        join.left,
        strip.left,
        if tile.selected { divider } else { Side::Open },
    );
    let right = side(join.right, strip.right, divider);
    let outline = |inset, radius| joined_outline(width, height, inset, radius, left, right);
    let path = outline(inset.min(width.min(height) / 4.0), radius);
    let mut paint = Paint::default();
    paint.set_color(rgb(fill));
    bitmap.fill_path(
        &path,
        &paint,
        FillRule::Winding,
        Transform::identity(),
        None,
    );
    paint.set_color(rgb(if tile.selected {
        tile.appearance.highlight(tile.color)
    } else if on_band {
        palette.band_border
    } else {
        palette.border
    }));
    bitmap.stroke_path(
        &path,
        &paint,
        &Stroke {
            width: stroke_width,
            ..Default::default()
        },
        Transform::identity(),
        None,
    );
    if tile.selected && tinted {
        let line = (tile.scale as f32).max(1.0);
        // Snapped to whole pixels so the line is drawn crisp.
        let inner =
            ((inset + stroke_width / 2.0).round() + line / 2.0).min(width.min(height) / 4.0);
        paint.set_color(rgb(palette.text));
        bitmap.stroke_path(
            &outline(inner, (radius - (inner - inset)).max(0.0)),
            &paint,
            &Stroke {
                width: line,
                ..Default::default()
            },
            Transform::identity(),
            None,
        );
    }
    if style.is_some_and(|s| s.active) {
        paint.set_color(rgb(tile.appearance.highlight(tile.color)));
        if let Some(rect) = tiny_skia::Rect::from_xywh(
            width * 0.35,
            height - 5.0 * tile.scale as f32,
            width * 0.3,
            (2.0 * tile.scale) as f32,
        ) {
            bitmap.fill_rect(rect, &paint, Transform::identity(), None);
        }
    }
    Ok(bitmap)
}

/// The opacity of a placeholder slot's outline over the panel.
const PLACEHOLDER_ALPHA: u8 = 150;

/// The smallest a key label shrinks to keep a long word on one line.
pub const MIN_LABEL_SHRINK: f64 = 0.75;
/// The smallest a key label shrinks when a word has to be split over two
/// lines instead.
const MIN_SPLIT_SHRINK: f64 = 0.6;
/// The mark at the end of a split word's first part.
pub const HYPHEN: &str = "-";

/// How much to scale a key's font so its widest word fits `available` pixels,
/// given that word's width and the hyphen's width at full size. 1.0 when the
/// word already fits. A word that would need less than [`MIN_LABEL_SHRINK`]
/// to stay on one line is split over two lines by [`break_long_words`]
/// instead, so the scale only drops as far as two hyphenated halves need.
pub fn label_shrink(widest_word: f64, hyphen: f64, available: f64) -> f64 {
    if widest_word <= 0.0 || available <= 0.0 || widest_word <= available {
        return 1.0;
    }
    // Platform measurers round widths up to whole pixels, so aim a little
    // inside the key; otherwise a word meant to shrink onto one line measures
    // a pixel too wide at the shrunk size and gets split instead.
    let target = (available - LABEL_TOLERANCE).max(1.0);
    let one_line = target / widest_word;
    if one_line >= MIN_LABEL_SHRINK {
        return one_line;
    }
    (2.0 * target / (widest_word + hyphen.max(0.0))).clamp(MIN_SPLIT_SHRINK, 1.0)
}

/// Pixels of slack between a shrunk label and the key padding, covering the
/// whole-pixel rounding of platform text measurement.
const LABEL_TOLERANCE: f64 = 1.0;

/// Splits any word wider than `available` into hyphenated parts on separate
/// lines, measured with the font that will draw them. Words that fit, spaces
/// and existing line breaks are kept as they are.
pub fn break_long_words(
    text: &str,
    available: f64,
    mut measure: impl FnMut(&str) -> f64,
) -> String {
    let mut lines = Vec::new();
    for line in text.split('\n') {
        let mut words = Vec::new();
        for word in line.split(' ') {
            if word.is_empty() || measure(word) <= available {
                words.push(word.to_owned());
                continue;
            }
            let mut rest = word;
            let mut parts = Vec::new();
            while measure(rest) > available {
                // The longest head that fits with its hyphen, at least one
                // character and never the whole remainder.
                let mut cut = rest.chars().next().map_or(0, char::len_utf8);
                for (index, _) in rest.char_indices().skip(1) {
                    if measure(&format!("{}{HYPHEN}", &rest[..index])) <= available {
                        cut = index;
                    } else {
                        break;
                    }
                }
                if cut >= rest.len() {
                    break;
                }
                parts.push(format!("{}{HYPHEN}", &rest[..cut]));
                rest = &rest[cut..];
            }
            parts.push(rest.to_owned());
            words.push(parts.join("\n"));
        }
        lines.push(words.join(" "));
    }
    lines.join("\n")
}

pub fn keyboard_font_size(tile: &FrameTile) -> f64 {
    match tile.style.map(|s| s.role) {
        Some(crate::scanning::TileRole::Character) if tile.text.chars().count() == 1 => 24.0,
        // Key glyphs such as ⌫ share the letter size. Other single-character
        // utility text, such as a one-letter prediction, keeps the utility size.
        Some(crate::scanning::TileRole::Utility | crate::scanning::TileRole::Tinted(_))
            if crate::scan_keyboard::Keyboard::LARGE_GLYPHS.contains(&tile.text.as_str()) =>
        {
            24.0
        }
        Some(crate::scanning::TileRole::MenuBar | crate::scanning::TileRole::Title) => 14.0,
        _ => 16.0,
    }
}
/// The top `height` of a rounded panel: round top corners, square bottom.
fn band_outline(width: f32, height: f32, radius: f32) -> tiny_skia::Path {
    let r = radius.min(width / 2.0).min(height);
    let mut p = PathBuilder::new();
    p.move_to(r, 0.0);
    p.line_to(width - r, 0.0);
    p.quad_to(width, 0.0, width, r);
    p.line_to(width, height);
    p.line_to(0.0, height);
    p.line_to(0.0, r);
    p.quad_to(0.0, 0.0, r, 0.0);
    p.close();
    p.finish().unwrap()
}
fn key_outline(width: f32, height: f32, inset: f32, radius: f32) -> tiny_skia::Path {
    joined_outline(width, height, inset, radius, Side::Rounded, Side::Rounded)
}

/// How the left or right side of a key is outlined.
#[derive(Clone, Copy)]
enum Side {
    /// Closed with round corners, as a key on its own is.
    Rounded,
    /// Closed with square corners, this far in from the bitmap's edge.
    Square(f32),
    /// Left open, running on into the key beside it.
    Open,
}
impl Side {
    /// How far in the side is, and the radius of its corners.
    fn edge(self, inset: f32, radius: f32) -> (f32, f32) {
        match self {
            Self::Rounded => (inset, radius),
            Self::Square(seam) => (seam, 0.0),
            Self::Open => (-radius - inset, radius),
        }
    }
}

fn joined_outline(
    width: f32,
    height: f32,
    inset: f32,
    radius: f32,
    left: Side,
    right: Side,
) -> tiny_skia::Path {
    let (left, left_radius) = left.edge(inset, radius);
    let (right, right_radius) = right.edge(inset, radius);
    let right = width - right;
    let (top, bottom) = (inset, height - inset);
    let largest = ((right - left) / 2.0).min((bottom - top) / 2.0);
    let (l, r) = (left_radius.min(largest), right_radius.min(largest));
    let mut p = PathBuilder::new();
    p.move_to(left + l, top);
    p.line_to(right - r, top);
    p.quad_to(right, top, right, top + r);
    p.line_to(right, bottom - r);
    p.quad_to(right, bottom, right - r, bottom);
    p.line_to(left + l, bottom);
    p.quad_to(left, bottom, left, bottom - l);
    p.line_to(left, top + l);
    p.quad_to(left, top, left + l, top);
    p.close();
    p.finish().unwrap()
}

#[cfg(test)]
pub(crate) fn test_tile(role: crate::scanning::TileRole, text: &str) -> FrameTile {
    use crate::scanning::{Rect, ScannerColor, TileStyle};
    FrameTile {
        thickness: Default::default(),
        style: Some(TileStyle {
            icon: None,
            role,
            active: false,
            row_scan: None,
            strip: Default::default(),
        }),
        color: ScannerColor::default(),
        text: text.into(),
        rect: Rect {
            x: 0.0,
            y: 0.0,
            width: 64.0,
            height: 56.0,
        },
        scale: 1.0,
        selected: false,
        appearance: Default::default(),
        band: None,
    }
}

#[cfg(test)]
mod tests {
    use super::test_tile as tile;
    use super::*;
    #[test]
    fn a_shrunk_panel_is_an_outlined_square_in_the_panels_colour_with_its_icon() {
        use crate::{
            panel_theme::{Appearance, TileColor},
            scanning::TileRole,
        };
        for appearance in [Appearance::Dark, Appearance::Light] {
            for band in [None, Some(TileColor::Green)] {
                let mut panel = tile(TileRole::ShrunkPanel, "");
                panel.rect.height = panel.rect.width;
                panel.appearance = appearance;
                panel.band = band;
                let blank = bitmap(&panel).unwrap();
                panel.style.as_mut().unwrap().icon = Some("Keyboard");
                let drawn = bitmap(&panel).unwrap();
                let at = |image: &Pixmap, x, y| {
                    let pixel = image.pixel(x, y).unwrap();
                    [pixel.red(), pixel.green(), pixel.blue(), pixel.alpha()]
                };
                let opaque = |[r, g, b]: [u8; 3]| [r, g, b, 255];
                let palette = appearance.palette();
                let fill = band.map_or(palette.band, |color| appearance.tile_fill(color));
                assert_eq!(at(&drawn, 0, 0)[3], 0, "rounded corner");
                assert_eq!(at(&drawn, 32, 0), opaque(palette.text), "outline");
                // No band along the top, unlike an open panel.
                for y in [8, 56] {
                    assert_eq!(at(&drawn, 32, y), opaque(fill), "{y}");
                }
                // Only the middle holds the icon, in the label's colour.
                let mut inked = 0;
                for y in 0..64 {
                    for x in 0..64 {
                        if at(&drawn, x, y) != at(&blank, x, y) {
                            assert!((16..48).contains(&x) && (16..48).contains(&y));
                            inked += 1;
                        }
                    }
                }
                assert!(inked > 50, "{inked}");
            }
        }
    }
    #[test]
    fn hold_track_fills_left_to_right_and_disappears_on_the_last_action() {
        for scale in [1, 2] {
            let draw = |progress| {
                hud_bitmap(
                    360 * scale,
                    100 * scale,
                    f64::from(scale),
                    HudStyle {
                        progress,
                        ..Default::default()
                    },
                )
                .unwrap()
            };
            let plain = draw(None);
            let empty = draw(Some(0.0));
            let half = draw(Some(0.5));
            let at = |image: &Pixmap, x| image.pixel(x * scale, 93 * scale).unwrap();
            assert_ne!(at(&plain, 240), at(&empty, 240));
            assert_eq!(at(&half, 240), at(&empty, 240));
            assert_ne!(at(&half, 100), at(&empty, 100));
            assert_eq!(half.pixel(0, 0).unwrap().alpha(), 0);
        }
    }

    #[test]
    fn hud_uses_the_panel_and_scanner_colours_for_both_themes() {
        use crate::panel_theme::Appearance;
        use crate::scanning::ScannerColor;
        for appearance in [Appearance::Light, Appearance::Dark] {
            for color in [ScannerColor::Red, ScannerColor::White, ScannerColor::Blue] {
                let image = hud_bitmap(
                    360,
                    100,
                    1.0,
                    HudStyle {
                        appearance,
                        color,
                        progress: Some(0.5),
                    },
                )
                .unwrap();
                let pixel = |x, y| {
                    let p = image.pixel(x, y).unwrap();
                    [p.red(), p.green(), p.blue()]
                };
                assert_eq!(pixel(180, 0), appearance.highlight(color));
                assert_eq!(pixel(50, 93), appearance.highlight(color));
                assert_eq!(pixel(300, 93), appearance.palette().border);
                assert_eq!(pixel(180, 50), appearance.palette().panel);
            }
        }
    }

    #[test]
    fn icons_scale_above_the_label_and_yield_to_wrapped_text() {
        use crate::{
            panel_actions::PanelAction,
            panel_theme::Appearance,
            scanning::{RowJoin, TileRole},
        };
        for (scale, appearance) in [(1.0, Appearance::Light), (2.0, Appearance::Dark)] {
            let mut key = tile(TileRole::Utility, "Close");
            key.scale = scale;
            key.rect.width *= scale;
            key.rect.height = 62.0 * scale;
            key.appearance = appearance;
            key.selected = true;
            key.style.as_mut().unwrap().row_scan = Some(RowJoin {
                left: Some(-4.0 * scale),
                right: None,
            });
            let mut image = bitmap(&key).unwrap();
            let plain = image.clone();
            assert_eq!(draw_icon(&mut image, &key, 20.0 * scale), 0.0);
            key.style.as_mut().unwrap().icon = Some(PanelAction::Close.icon());
            assert_eq!(draw_icon(&mut image, &key, 40.0 * scale), 0.0);
            assert_eq!(image.data(), plain.data());

            let reserved = draw_icon(&mut image, &key, 20.0 * scale);
            assert_eq!(reserved, 26.0 * scale);
            assert_ne!(image.data(), plain.data());
            let mut expected = plain;
            crate::action_icons::draw(
                &mut expected,
                PanelAction::Close.icon(),
                25.0 * scale as f32,
                8.0 * scale as f32,
                22.0 * scale as f32,
                rgb(appearance.palette().text),
            );
            assert_eq!(image.data(), expected.data());
        }
    }

    #[test]
    fn single_glyph_utility_keys_use_the_letter_font_size() {
        use crate::scanning::TileRole;
        assert_eq!(
            keyboard_font_size(&tile(TileRole::Utility, "\u{232B}")),
            24.0
        );
        // Arrow keys on the Navigation page are single glyphs too.
        assert_eq!(
            keyboard_font_size(&tile(TileRole::Utility, "\u{2191}")),
            24.0
        );
        assert_eq!(keyboard_font_size(&tile(TileRole::Character, "a")), 24.0);
        assert_eq!(keyboard_font_size(&tile(TileRole::Utility, "Esc")), 16.0);
        // A one-letter prediction is utility text, not a key glyph.
        assert_eq!(keyboard_font_size(&tile(TileRole::Utility, "I")), 16.0);
        // Shift keeps one size whether or not its state text is showing.
        for shift in [
            "\u{2B06}",
            "\u{21E7}",
            "\u{2B06}\nNext key",
            "\u{21E7}\nLocked",
        ] {
            assert_eq!(keyboard_font_size(&tile(TileRole::Utility, shift)), 16.0);
        }
        assert_eq!(keyboard_font_size(&tile(TileRole::Toolbar, "•")), 16.0);
        // Colouring a tile never changes the size of its label.
        let tinted = TileRole::Tinted(crate::panel_theme::TileColor::Blue);
        assert_eq!(keyboard_font_size(&tile(tinted, "\u{2191}")), 24.0);
        assert_eq!(keyboard_font_size(&tile(tinted, "Esc")), 16.0);
    }

    #[test]
    fn long_words_shrink_to_one_line_down_to_a_floor_then_split_over_two() {
        assert_eq!(label_shrink(40.0, 4.0, 52.0), 1.0);
        assert_eq!(label_shrink(52.0, 4.0, 52.0), 1.0);
        // One line, aiming a pixel inside the key so whole-pixel measurement
        // of the shrunk font still fits.
        assert!((label_shrink(65.0, 4.0, 52.0) - 51.0 / 65.0).abs() < 1e-9);
        // Too wide for one readable line: two halves with a hyphen instead.
        let split = label_shrink(115.0, 4.0, 52.0);
        assert!(split > MIN_LABEL_SHRINK && split < 1.0, "{split}");
        assert!((split - 102.0 / 119.0).abs() < 1e-9);
        // A short overflow that would split keeps the full size for its halves.
        assert_eq!(label_shrink(72.0, 4.0, 52.0), 1.0);
        // Absurdly long words stop shrinking and take more lines.
        assert_eq!(label_shrink(400.0, 4.0, 52.0), 0.6);
        // Degenerate measurements never divide by zero or grow the text.
        assert_eq!(label_shrink(0.0, 4.0, 52.0), 1.0);
        assert_eq!(label_shrink(40.0, 4.0, 0.0), 1.0);
    }

    #[test]
    fn words_wider_than_the_key_split_with_hyphens_and_others_stay() {
        // Seven pixels a character, like a bold label.
        let measure = |text: &str| text.chars().count() as f64 * 7.0;
        assert_eq!(break_long_words("water", 52.0, measure), "water");
        assert_eq!(break_long_words("thank you", 52.0, measure), "thank you");
        assert_eq!(
            break_long_words("\u{2B06}\nNext key", 52.0, measure),
            "\u{2B06}\nNext key"
        );
        // Seven characters fit; six plus the hyphen make the first part.
        assert_eq!(
            break_long_words("congratulations", 52.0, measure),
            "congra-\ntulati-\nons"
        );
        assert_eq!(
            break_long_words("misunderstanding everything", 120.0, measure),
            "misunderstanding everything"
        );
        assert_eq!(
            break_long_words("misunderstanding everything", 52.0, measure),
            "misund-\nerstan-\nding everyt-\nhing"
        );
        // A key too narrow for even one character never loops forever.
        assert_eq!(break_long_words("ab", 5.0, measure), "a-\nb");
        assert_eq!(break_long_words("a", 5.0, measure), "a");
        // Multi-byte characters split on character boundaries.
        assert_eq!(break_long_words("ääääääää", 52.0, measure), "ääääää-\nää");
    }

    #[test]
    fn placeholder_slots_draw_a_faint_outline_on_the_panel_and_never_a_key_face() {
        use crate::{
            panel_theme::Appearance,
            scanning::{Rect, ScannerColor, TileRole, TileStyle},
        };
        let tile = |appearance, selected| FrameTile {
            thickness: Default::default(),
            style: Some(TileStyle {
                icon: None,
                role: TileRole::Placeholder,
                active: false,
                row_scan: None,
                strip: Default::default(),
            }),
            color: ScannerColor::Red,
            text: String::new(),
            rect: Rect {
                x: 0.0,
                y: 0.0,
                width: 64.0,
                height: 56.0,
            },
            scale: 1.0,
            selected,
            appearance,
            band: None,
        };
        let at = |image: &Pixmap, x: usize, y: usize| {
            let pixel = (y * 64 + x) * 4;
            [
                image.data()[pixel],
                image.data()[pixel + 1],
                image.data()[pixel + 2],
            ]
        };
        for appearance in [Appearance::Dark, Appearance::Light] {
            let palette = appearance.palette();
            let image = bitmap(&tile(appearance, false)).unwrap();
            // The middle is the bare panel, not a key face.
            assert_eq!(at(&image, 32, 28), palette.panel);
            assert_ne!(at(&image, 32, 28), palette.utility);
            // The outline is drawn, dashed, so some edge pixels differ from
            // the panel and some do not.
            let edge: Vec<_> = (6..58).map(|x| at(&image, x, 2)).collect();
            assert!(edge.iter().any(|&p| p != palette.panel), "{appearance:?}");
            assert!(edge.contains(&palette.panel), "{appearance:?}");
            // The outline is a faint border tint, never the solid border.
            assert!(edge.iter().all(|&p| p != palette.border), "{appearance:?}");
            // Every pixel stays opaque so the layered window composites cleanly.
            assert!(image.data().as_chunks::<4>().0.iter().all(|p| p[3] == 255));
            // A placeholder is never highlighted, whatever the frame says.
            assert_eq!(
                bitmap(&tile(appearance, true)).unwrap().data(),
                image.data()
            );
        }
    }

    #[test]
    fn all_scanner_colours_tint_selected_keys_and_invalidate_frame_equality() {
        use crate::scanning::{Rect, ScannerColor::*, TileRole, TileStyle};
        for color in [Red, Green, Blue, Yellow, White] {
            let mut tile = FrameTile {
                thickness: Default::default(),
                style: Some(TileStyle {
                    icon: None,
                    role: TileRole::Utility,
                    active: false,
                    row_scan: None,
                    strip: Default::default(),
                }),
                color,
                text: "Left click".into(),
                rect: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 176.0,
                    height: 56.0,
                },
                scale: 1.0,
                selected: true,
                appearance: Default::default(),
                band: None,
            };
            let image = bitmap(&tile).unwrap();
            let pixel = ((28 * 176 + 88) * 4) as usize;
            assert_eq!(
                &image.data()[pixel..pixel + 3],
                &crate::panel_theme::Appearance::Dark.highlight_fill(color)
            );
            let previous = tile.clone();
            tile.color = if color == Blue { Red } else { Blue };
            assert_ne!(tile, previous);
            assert_ne!(bitmap(&tile).unwrap().data(), image.data());
            tile.selected = false;
            assert_ne!(
                &bitmap(&tile).unwrap().data()[pixel..pixel + 3],
                &crate::panel_theme::Appearance::Dark.highlight_fill(color)
            );
        }
    }

    #[test]
    fn coloured_tiles_keep_their_colour_and_gain_a_two_line_border_when_highlighted() {
        use crate::{
            panel_theme::{Appearance, TileColor},
            scanning::{Rect, ScannerColor, TileRole, TileStyle},
        };
        let tile = |appearance, role, selected, row_scan: bool| FrameTile {
            thickness: Default::default(),
            style: Some(TileStyle {
                icon: None,
                role,
                active: false,
                row_scan: row_scan.then(crate::scanning::RowJoin::default),
                strip: Default::default(),
            }),
            color: ScannerColor::Red,
            appearance,
            band: None,
            text: "Hello".into(),
            rect: Rect {
                x: 0.0,
                y: 0.0,
                width: 176.0,
                height: 56.0,
            },
            scale: 1.0,
            selected,
        };
        let at = |image: &Pixmap, x: usize, y: usize| {
            let pixel = (y * 176 + x) * 4;
            [
                image.data()[pixel],
                image.data()[pixel + 1],
                image.data()[pixel + 2],
            ]
        };
        let column = |image: &Pixmap| (0..28).map(|y| at(image, 88, y)).collect::<Vec<_>>();
        for appearance in [Appearance::Dark, Appearance::Light] {
            let palette = appearance.palette();
            for color in TileColor::ALL {
                let role = TileRole::Tinted(color);
                let face = appearance.tile_fill(color);
                let plain = bitmap(&tile(appearance, role, false, false)).unwrap();
                assert_eq!(at(&plain, 88, 28), face, "{appearance:?} {color:?}");
                assert!(!column(&plain).contains(&palette.text));
                // Highlighted alone or in a row, the face is unchanged and the
                // border is the highlight with a text-coloured line inside.
                for row_scan in [false, true] {
                    let selected = bitmap(&tile(appearance, role, true, row_scan)).unwrap();
                    assert_eq!(at(&selected, 88, 28), face, "{appearance:?} {color:?}");
                    let edge = column(&selected);
                    let highlight = edge
                        .iter()
                        .filter(|&&p| p == appearance.highlight(ScannerColor::Red))
                        .count();
                    assert!(highlight >= 2, "{appearance:?} {color:?} {row_scan}");
                    assert!(edge.contains(&palette.text), "{appearance:?} {color:?}");
                    assert_ne!(selected.data(), plain.data());
                }
            }
            // An uncoloured tile is highlighted as before: a tinted face, no inner line.
            let selected = bitmap(&tile(appearance, TileRole::Utility, true, false)).unwrap();
            assert_eq!(
                at(&selected, 88, 28),
                appearance.highlight_fill(ScannerColor::Red)
            );
            assert!(!column(&selected).contains(&palette.text));
        }
    }

    #[test]
    fn light_panels_invert_the_palette_and_deepen_the_highlight() {
        use crate::{
            panel_theme::Appearance,
            scanning::{Rect, ScannerColor, TileRole, TileStyle},
        };
        let tile = |appearance, role, selected| FrameTile {
            thickness: Default::default(),
            style: Some(TileStyle {
                icon: None,
                role,
                active: false,
                row_scan: None,
                strip: Default::default(),
            }),
            color: ScannerColor::White,
            appearance,
            band: None,
            text: "a".into(),
            rect: Rect {
                x: 0.0,
                y: 0.0,
                width: 64.0,
                height: 56.0,
            },
            scale: 1.0,
            selected,
        };
        let at = |image: &Pixmap, x: usize, y: usize| {
            let pixel = (y * 64 + x) * 4;
            [
                image.data()[pixel],
                image.data()[pixel + 1],
                image.data()[pixel + 2],
            ]
        };
        let luma =
            |[r, g, b]: [u8; 3]| u32::from(r) * 299 + u32::from(g) * 587 + u32::from(b) * 114;
        // The panel behind the keys, and every key face, flips from dark to light.
        let dark = bitmap(&tile(Appearance::Dark, TileRole::Panel, false)).unwrap();
        let light = bitmap(&tile(Appearance::Light, TileRole::Panel, false)).unwrap();
        assert!(luma(at(&light, 32, 40)) > luma(at(&dark, 32, 40)));
        for role in [TileRole::Character, TileRole::Utility, TileRole::MenuBar] {
            let dark = bitmap(&tile(Appearance::Dark, role, false)).unwrap();
            let light = bitmap(&tile(Appearance::Light, role, false)).unwrap();
            assert!(luma(at(&light, 32, 28)) > luma([200, 200, 200]), "{role:?}");
            assert!(luma(at(&dark, 32, 28)) < luma([80, 80, 80]), "{role:?}");
            // The surround outside the rounded key follows the panel too.
            assert!(luma(at(&light, 0, 0)) > luma(at(&dark, 0, 0)), "{role:?}");
            assert_ne!(dark, light);
        }
        // A white highlight on a light key is a grey tint, never white on white.
        let selected = bitmap(&tile(Appearance::Light, TileRole::Utility, true)).unwrap();
        assert_eq!(
            at(&selected, 32, 28),
            Appearance::Light.highlight_fill(ScannerColor::White)
        );
        assert!(luma(at(&selected, 32, 28)) < luma([255, 255, 255]));
        assert_eq!(
            text_rgb(&tile(Appearance::Light, TileRole::Utility, false)),
            [20, 24, 32]
        );
        assert_eq!(
            text_rgb(&tile(Appearance::Dark, TileRole::Utility, false)),
            [255, 255, 255]
        );
    }
}
