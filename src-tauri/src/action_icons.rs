//! One Lucide name per action, independent of the tile's editable label.
use crate::{
    panel_actions::{BuiltInPanel, MouseButton, PanelAction, ScrollDirection},
    scan_menu::{Item, Kind, Setting},
};
use std::sync::LazyLock;
use tiny_skia::{BlendMode, Color, FilterQuality, IntRect, Paint, Pixmap, PixmapPaint, Transform};

impl PanelAction {
    pub fn icon(&self) -> &'static str {
        match self {
            Self::Sequence { .. } => "ListOrdered",
            Self::Key { keys, .. } => match keys.as_slice() {
                [key] => key_icon(key),
                _ => "Keyboard",
            },
            Self::Text { .. } | Self::Prediction | Self::Predictions => "TextCursorInput",
            Self::Command { command } => command.icon(),
            Self::Setting { setting } => match setting {
                Setting::FasterScan | Setting::FasterLine => "FastForward",
                Setting::SlowerScan | Setting::SlowerLine => "Rewind",
                Setting::LineMode => "Minus",
                Setting::GridMode => "Grid3x3",
                Setting::KeyboardLayout(_) | Setting::KeyboardNumberLine(_) => "Keyboard",
            },
            Self::Click { button, count } => match (button, count) {
                (MouseButton::Left, 1) => "MousePointer2",
                (MouseButton::Right, _) => "Mouse",
                _ => "MousePointerClick",
            },
            Self::Scroll { direction } => match direction {
                ScrollDirection::Up => "ChevronsUp",
                ScrollDirection::Down => "ChevronsDown",
                ScrollDirection::Left => "ChevronsLeft",
                ScrollDirection::Right => "ChevronsRight",
            },
            Self::OpenPanel { panel } => panel.icon(),
            Self::OpenCustomPanel { .. } => menu_icon(Kind::Custom),
            Self::MyPanels => "LayoutGrid",
            Self::Pause => "Pause",
            Self::HidePanel => "Minimize2",
            Self::Reverse => "ArrowLeftRight",
            Self::Display { next: true } => "ArrowRightFromLine",
            Self::Display { next: false } => "ArrowLeftFromLine",
            Self::Back => "ArrowLeft",
            Self::Close => "X",
        }
    }
}

impl BuiltInPanel {
    pub fn icon(self) -> &'static str {
        match self {
            Self::Keyboard => "Keyboard",
            Self::Mouse => "Mouse",
            Self::Point => "Crosshair",
            Self::Switchify => "AppWindow",
            Self::Menu(kind) => menu_icon(kind),
        }
    }
}

fn key_icon(key: &str) -> &'static str {
    match key {
        "Enter" => "CornerDownLeft",
        "Space" => "Space",
        "Backspace" => "Delete",
        "Delete" => "Eraser",
        "Tab" => "ArrowRightToLine",
        "Escape" => "LogOut",
        "ArrowUp" => "ArrowUp",
        "ArrowDown" => "ArrowDown",
        "ArrowLeft" => "ArrowLeft",
        "ArrowRight" => "ArrowRight",
        "Home" => "ArrowLeftToLine",
        "End" => "ArrowRightToLine",
        "PageUp" => "ChevronsUp",
        "PageDown" => "ChevronsDown",
        _ => "Keyboard",
    }
}

fn menu_icon(kind: Kind) -> &'static str {
    match kind {
        Kind::Home | Kind::More => "House",
        Kind::Mouse | Kind::Actions => "MousePointerClick",
        Kind::Editing => "Pencil",
        Kind::Windows => "AppWindow",
        Kind::Browser => "Globe",
        Kind::Tabs => "PanelsTopLeft",
        Kind::Zoom => "ZoomIn",
        Kind::Media => "Music",
        Kind::Displays => "Monitor",
        Kind::Scanning => "ScanLine",
        Kind::Navigation => "Move",
        Kind::MoveWindow => "MoveDiagonal",
        Kind::Scroll => "ArrowUpDown",
        Kind::ConfirmDrag => "Grip",
        Kind::ShutDown | Kind::Power => "Power",
        Kind::Restart => "RotateCw",
        Kind::Panels => "LayoutGrid",
        Kind::Custom => "PanelsTopLeft",
    }
}

impl crate::custom_panels::Cell {
    pub fn icon(&self) -> &'static str {
        self.action.icon()
    }
}

/// Context menus have a few actions that can't be placed in a saved panel.
pub fn item_icon(item: Item) -> Option<&'static str> {
    Some(match item {
        Item::Disconnect => "Unplug",
        Item::OpenCustom(_) => "PanelsTopLeft",
        Item::LeftClick => "MousePointer2",
        Item::RightClick => "Mouse",
        Item::DoubleClick => "MousePointerClick",
        Item::Scroll => "ArrowUpDown",
        Item::Drag | Item::DragHere => "Grip",
        Item::NewPoint | Item::DestinationAgain => "Crosshair",
        Item::CancelDrag => "Ban",
        Item::Up => "ChevronsUp",
        Item::Down => "ChevronsDown",
        Item::Left => "ChevronsLeft",
        Item::Right => "ChevronsRight",
        _ => crate::builtin_panels::action(item)?.icon(),
    })
}

// The native overlays don't host a browser. Decode the Lucide strip once,
// then tint only the requested square with the label colour.
const NAMES: &str = include_str!("action_icons/names.txt");
static ARTWORK: LazyLock<Option<Pixmap>> =
    LazyLock::new(|| Pixmap::decode_png(include_bytes!("action_icons/icons.png")).ok());

fn glyph(name: &str) -> Option<Pixmap> {
    let source = ARTWORK.as_ref()?;
    let size = source.width();
    let index = NAMES.lines().position(|candidate| candidate == name)?;
    let top = i32::try_from(index).ok()?.checked_mul(size as i32)?;
    source.clone_rect(IntRect::from_xywh(0, top, size, size)?)
}

pub fn draw(pixmap: &mut Pixmap, name: &str, x: f32, y: f32, size: f32, color: Color) {
    let Some(mut icon) = glyph(name) else { return };
    let mut tint = Paint {
        blend_mode: BlendMode::SourceIn,
        ..Default::default()
    };
    tint.set_color(color);
    let Some(bounds) =
        tiny_skia::Rect::from_xywh(0.0, 0.0, icon.width() as f32, icon.height() as f32)
    else {
        return;
    };
    icon.fill_rect(bounds, &tint, Transform::identity(), None);
    let scale = size / icon.width() as f32;
    let paint = PixmapPaint {
        quality: FilterQuality::Bilinear,
        ..Default::default()
    };
    pixmap.draw_pixmap(
        0,
        0,
        icon.as_ref(),
        &paint,
        Transform::from_row(scale, 0.0, 0.0, scale, x, y),
        None,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panel_actions::{catalogue, openable_panels};

    #[test]
    fn catalogue_and_panel_choices_have_native_artwork() {
        let artwork = ARTWORK.as_ref().unwrap();
        assert_eq!(
            artwork.height(),
            artwork.width() * NAMES.lines().count() as u32
        );
        for name in NAMES.lines() {
            assert!(
                glyph(name)
                    .unwrap()
                    .pixels()
                    .iter()
                    .any(|pixel| pixel.alpha() > 0),
                "{name}"
            );
        }
        for entry in catalogue() {
            assert_eq!(entry.icon, entry.action.icon());
            assert!(glyph(&entry.icon).is_some(), "{}", entry.id);
        }
        for choice in openable_panels() {
            assert_eq!(choice.icon, choice.action.icon());
            assert!(glyph(&choice.icon).is_some(), "{}", choice.id);
        }
        for kind in crate::scan_menu::ALL_MENU_KINDS {
            for item in kind.rows().into_iter().flatten() {
                assert!(item_icon(item).and_then(glyph).is_some(), "{item:?}");
            }
        }
    }
}
