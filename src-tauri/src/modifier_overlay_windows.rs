use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use tauri::AppHandle;
use tiny_skia::{Color, Paint, PathBuilder, Pixmap, Rect, Transform};
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, DrawTextW, SetBkMode, SetTextColor, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET,
    DEFAULT_QUALITY, DT_CALCRECT, DT_CENTER, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK,
    FF_DONTCARE, FW_BOLD, HGDIOBJ, OUT_DEFAULT_PRECIS, TRANSPARENT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, ShowWindow, CS_HREDRAW, CS_VREDRAW, SW_HIDE, WNDCLASS_STYLES,
};

use crate::layered_window::{
    copy_premultiplied_rgba_to_bgra, default_window_proc, display_at, pointer_position,
    pump_messages, validate_pixel_buffer, GdiObject, LayeredClass, SelectedObject, Surface,
};
use crate::state::{emit_state, set_activity, ActivityKind, SharedModel};

const PANEL_HEIGHT: f64 = 70.0;
const PADDING: f64 = 16.0;
const CHIP_HEIGHT: f64 = 38.0;
const CHIP_GAP: f64 = 10.0;
const CHIP_RADIUS: f64 = 8.0;
const MARGIN: f64 = 16.0;
const FONT_SIZE: f64 = 13.0;
const PANEL_COLOR: [u8; 3] = [0x1f, 0x1f, 0x23];
// The app's `--brand` red (src/ui/app.css), matching the macOS webview overlay.
const CHIP_COLOR: [u8; 3] = [0xc6, 0x28, 0x28];

static CLASS: LayeredClass = LayeredClass::new(
    w!("SwitchifyModifierOverlayNative"),
    WNDCLASS_STYLES(CS_HREDRAW.0 | CS_VREDRAW.0),
    Some(default_window_proc),
);

enum Command {
    SetSnapshot { revision: u64, labels: Vec<String> },
    Shutdown,
}

pub(super) struct WindowsModifierOverlay {
    sender: Option<Sender<Command>>,
}

impl WindowsModifierOverlay {
    pub(super) fn spawn(app: AppHandle, shared: SharedModel) -> Self {
        let (sender, receiver) = mpsc::channel();
        let (ready_sender, ready_receiver) = mpsc::sync_channel(1);
        let failure_app = app.clone();
        let failure_shared = shared.clone();
        let thread = thread::Builder::new()
            .name("Switchify modifier overlay".into())
            .spawn(move || {
                let host = NativeHost::new();
                match host {
                    Ok(mut host) => {
                        let _ = ready_sender.send(Ok(()));
                        run_loop(&mut host, receiver, |error| {
                            report_failure(&app, &shared, error);
                        });
                    }
                    Err(error) => {
                        report_failure(&app, &shared, &error);
                        let _ = ready_sender.send(Err(error));
                    }
                }
            });
        if let Err(error) = thread {
            report_failure(&failure_app, &failure_shared, &error.to_string());
            return Self { sender: None };
        }
        match ready_receiver.recv() {
            Ok(Ok(())) => Self {
                sender: Some(sender),
            },
            Ok(Err(_)) => Self { sender: None },
            Err(_) => {
                report_failure(
                    &failure_app,
                    &failure_shared,
                    "the native modifier overlay thread stopped during startup",
                );
                Self { sender: None }
            }
        }
    }

    pub(super) fn set_snapshot(&self, revision: u64, labels: Vec<String>) -> Result<(), String> {
        self.send(Command::SetSnapshot { revision, labels })
    }

    fn send(&self, command: Command) -> Result<(), String> {
        let Some(sender) = &self.sender else {
            return Ok(());
        };
        sender
            .send(command)
            .map_err(|_| "the native modifier overlay stopped after it initialized".to_string())
    }
}

impl Drop for WindowsModifierOverlay {
    fn drop(&mut self) {
        if let Some(sender) = &self.sender {
            let _ = sender.send(Command::Shutdown);
        }
    }
}

fn report_failure(app: &AppHandle, shared: &SharedModel, error: &str) {
    set_activity(
        shared,
        ActivityKind::Error,
        format!("Modifier overlay was disabled: {error}"),
    );
    emit_state(app, shared);
}

trait OverlayHost {
    fn render(&mut self, labels: &[String]) -> Result<(), String>;
    fn hide(&mut self);
    fn pump_messages(&mut self) -> bool;
}

fn run_loop<H: OverlayHost>(
    host: &mut H,
    receiver: Receiver<Command>,
    mut report: impl FnMut(&str),
) {
    let mut latest_revision = 0;
    loop {
        if !host.pump_messages() {
            host.hide();
            return;
        }
        match receiver.recv_timeout(Duration::from_millis(16)) {
            Ok(Command::SetSnapshot { revision, labels }) => {
                if revision < latest_revision {
                    continue;
                }
                latest_revision = revision;
                let result = if labels.is_empty() {
                    host.hide();
                    Ok(())
                } else {
                    host.render(&labels)
                };
                if let Err(error) = result {
                    host.hide();
                    report(&error);
                }
            }
            Ok(Command::Shutdown) | Err(RecvTimeoutError::Disconnected) => {
                host.hide();
                return;
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}

struct NativeHost {
    window: HWND,
}

/// The bold Segoe UI label font at `size` pixels, owned by the caller. The
/// app font is bundled only inside the webview, so this native overlay keeps
/// the system face.
fn bold_font(size: f64) -> Result<GdiObject, String> {
    let font_height = -(size.round() as i32).max(1);
    // SAFETY: CreateFontW takes only values and a static `w!` face name; the
    // result is checked for failure below and then owned by `GdiObject`.
    let font = unsafe {
        CreateFontW(
            font_height,
            0,
            0,
            0,
            FW_BOLD.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            DEFAULT_QUALITY,
            FF_DONTCARE.0 as u32,
            w!("Segoe UI"),
        )
    };
    if font.is_invalid() {
        return Err("the modifier overlay font could not be created".into());
    }
    Ok(GdiObject(HGDIOBJ(font.0)))
}

impl NativeHost {
    fn new() -> Result<Self, String> {
        Ok(Self {
            window: CLASS.create_window()?,
        })
    }
}

impl OverlayHost for NativeHost {
    fn render(&mut self, labels: &[String]) -> Result<(), String> {
        // The held keys go on the pointer's display. While a UAC prompt or
        // the lock screen has the screen the pointer cannot be read, so they
        // go on the main display and are there when the desktop returns.
        let display = display_at(pointer_position().unwrap_or_default())?;
        let layout = layout(labels, valid_scale(display.scale), display.work_area)?;
        present(self.window, labels, &layout)
    }

    fn hide(&mut self) {
        // SAFETY: `self.window` is the overlay window this host created; ShowWindow only
        // takes the handle and a show flag.
        unsafe {
            let _ = ShowWindow(self.window, SW_HIDE);
        }
    }

    fn pump_messages(&mut self) -> bool {
        pump_messages()
    }
}

impl Drop for NativeHost {
    fn drop(&mut self) {
        // SAFETY: `self.window` was created by this host on this thread and is destroyed
        // once, here.
        unsafe {
            let _ = DestroyWindow(self.window);
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Layout {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    scale: f64,
    chips: Vec<RECT>,
}

fn valid_scale(scale: f64) -> f64 {
    if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    }
}

fn logical_chip_width(label: &str) -> f64 {
    match label {
        "Ctrl" => 68.0,
        "Alt" => 60.0,
        "Shift" | "Start" => 74.0,
        _ => 68.0,
    }
}

fn layout(labels: &[String], scale: f64, work_area: RECT) -> Result<Layout, String> {
    if labels.is_empty() {
        return Err("modifier labels are required".into());
    }
    let scale = valid_scale(scale);
    let px = |value: f64| (value * scale).round() as i32;
    let padding = px(PADDING);
    let gap = px(CHIP_GAP);
    let height = px(PANEL_HEIGHT);
    let mut x = padding;
    let mut chips = Vec::with_capacity(labels.len());
    for label in labels {
        let width = px(logical_chip_width(label));
        chips.push(RECT {
            left: x,
            top: padding,
            right: x + width,
            bottom: padding + px(CHIP_HEIGHT),
        });
        x += width + gap;
    }
    let width = x - gap + padding;
    let margin = px(MARGIN);
    Ok(Layout {
        x: work_area.right - width - margin,
        y: work_area.top + margin,
        width,
        height,
        scale,
        chips,
    })
}

fn present(window: HWND, labels: &[String], layout: &Layout) -> Result<(), String> {
    let mut pixmap = Pixmap::new(layout.width as u32, layout.height as u32)
        .ok_or_else(|| "the modifier overlay bitmap could not be created".to_string())?;
    pixmap.fill(Color::from_rgba8(
        PANEL_COLOR[0],
        PANEL_COLOR[1],
        PANEL_COLOR[2],
        255,
    ));
    let mut paint = Paint::default();
    paint.set_color_rgba8(CHIP_COLOR[0], CHIP_COLOR[1], CHIP_COLOR[2], 255);
    for chip in &layout.chips {
        let rect = Rect::from_ltrb(
            chip.left as f32,
            chip.top as f32,
            chip.right as f32,
            chip.bottom as f32,
        )
        .ok_or_else(|| "the modifier overlay chip geometry is invalid".to_string())?;
        let radius = (CHIP_RADIUS * layout.scale) as f32;
        let path = rounded_rect(rect, radius)?;
        pixmap.fill_path(
            &path,
            &paint,
            tiny_skia::FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    surface_with_text(
        labels,
        layout,
        pixmap,
        None,
        labels.iter().any(|label| label.contains('\n')),
        false,
        [255, 255, 255],
    )?
    .0
    .present(window, layout.x, layout.y)
}

fn rounded_rect(rect: Rect, radius: f32) -> Result<tiny_skia::Path, String> {
    let radius = radius.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let k = radius * 0.552_284_8;
    let mut path = PathBuilder::new();
    path.move_to(rect.left() + radius, rect.top());
    path.line_to(rect.right() - radius, rect.top());
    path.cubic_to(
        rect.right() - radius + k,
        rect.top(),
        rect.right(),
        rect.top() + radius - k,
        rect.right(),
        rect.top() + radius,
    );
    path.line_to(rect.right(), rect.bottom() - radius);
    path.cubic_to(
        rect.right(),
        rect.bottom() - radius + k,
        rect.right() - radius + k,
        rect.bottom(),
        rect.right() - radius,
        rect.bottom(),
    );
    path.line_to(rect.left() + radius, rect.bottom());
    path.cubic_to(
        rect.left() + radius - k,
        rect.bottom(),
        rect.left(),
        rect.bottom() - radius + k,
        rect.left(),
        rect.bottom() - radius,
    );
    path.line_to(rect.left(), rect.top() + radius);
    path.cubic_to(
        rect.left(),
        rect.top() + radius - k,
        rect.left() + radius - k,
        rect.top(),
        rect.left() + radius,
        rect.top(),
    );
    path.close();
    path.finish()
        .ok_or_else(|| "the modifier overlay chip path is invalid".into())
}

fn surface_with_text(
    labels: &[String],
    layout: &Layout,
    mut bitmap: Pixmap,
    tile: Option<&crate::scanning::FrameTile>,
    wrap: bool,
    center_wrapped: bool,
    text_rgb: [u8; 3],
) -> Result<(Surface, i32), String> {
    let mut measured_height = 0;
    validate_pixel_buffer(layout.width, layout.height, bitmap.data().len())?;
    let mut surface = Surface::new(layout.width, layout.height)?;
    let dc = surface.dc();
    // SAFETY: `dc` is the memory DC of `surface`, which lives to the end of this
    // function, and every font selected into it is a live `GdiObject` restored by its
    // `SelectedObject` guard before the font drops. Each DrawTextW gets a live UTF-16
    // buffer and RECT; DT_MODIFYSTRING is never set, so the text is not written past its
    // length.
    unsafe {
        let measure = |text: &str| {
            let mut text = text.encode_utf16().collect::<Vec<_>>();
            let mut measured = RECT::default();
            DrawTextW(
                dc,
                &mut text,
                &mut measured,
                DT_SINGLELINE | DT_CALCRECT | DT_NOPREFIX,
            );
            f64::from(measured.right - measured.left)
        };
        let font = bold_font(FONT_SIZE * layout.scale)?;
        // A key label shrinks so its widest word fits between the paddings,
        // down to a floor; a word still too wide is split with a hyphen
        // instead of running past the key's edge.
        let shrink = if center_wrapped {
            let _measuring = SelectedObject::new(dc, font.0);
            let hyphen = measure(crate::scan_tile::HYPHEN);
            labels
                .iter()
                .zip(&layout.chips)
                .map(|(label, chip)| {
                    let widest = label.split_whitespace().map(measure).fold(0.0, f64::max);
                    crate::scan_tile::label_shrink(
                        widest,
                        hyphen,
                        f64::from(chip.right - chip.left),
                    )
                })
                .fold(1.0, f64::min)
        } else {
            1.0
        };
        let font = if shrink < 1.0 {
            // GDI only has whole-pixel fonts. Shrink from the whole-pixel size
            // that was measured, round down, and always lose at least a pixel,
            // otherwise the "shrunk" font could be the one that did not fit.
            let full = (FONT_SIZE * layout.scale).round().max(1.0);
            bold_font((full * shrink).floor().min(full - 1.0).max(1.0))?
        } else {
            font
        };
        let _font_selection = SelectedObject::new(dc, font.0);
        let mut lines = Vec::with_capacity(labels.len());
        for (label, chip) in labels.iter().zip(&layout.chips) {
            if label.is_empty() {
                continue;
            }
            let mut text_rect = *chip;
            let mut text = if center_wrapped {
                crate::scan_tile::break_long_words(
                    label,
                    f64::from(chip.right - chip.left),
                    measure,
                )
                .encode_utf16()
                .collect::<Vec<_>>()
            } else {
                label.encode_utf16().collect()
            };
            if center_wrapped {
                let mut measured = text_rect;
                let height = DrawTextW(
                    dc,
                    &mut text,
                    &mut measured,
                    DT_CENTER | DT_WORDBREAK | DT_CALCRECT | DT_NOPREFIX,
                );
                measured_height = measured_height.max(height);
                let reserved = tile.map_or(0, |tile| {
                    crate::scan_tile::draw_icon(&mut bitmap, tile, f64::from(height)) as i32
                });
                let free = (layout.height - reserved - height).max(0) / 2;
                text_rect.top = reserved + free;
                text_rect.bottom = layout.height - chip.top.min(free);
            }
            lines.push((text, text_rect));
        }
        let rgba = bitmap.data();
        copy_premultiplied_rgba_to_bgra(rgba, surface.pixels())?;
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(
            dc,
            COLORREF(
                u32::from(text_rgb[0]) | u32::from(text_rgb[1]) << 8 | u32::from(text_rgb[2]) << 16,
            ),
        );
        for (mut text, mut text_rect) in lines {
            let _ = DrawTextW(
                dc,
                &mut text,
                &mut text_rect,
                if wrap {
                    DT_CENTER | DT_WORDBREAK | DT_NOPREFIX
                } else {
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX
                },
            );
        }

        // GDI writes text with alpha 0. The layered window composites
        // premultiplied alpha, so such a pixel adds its colour to whatever is
        // behind the panel: white text happened to stay white, but dark text
        // on a light panel would vanish over a light window. Text only lands
        // on opaque key faces, so the source alpha is the right alpha.
        let output = surface.pixels();
        for (pixel, source) in output
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(rgba.as_chunks::<4>().0)
        {
            pixel[3] = source[3];
        }
    }
    Ok((surface, measured_height))
}

pub(crate) fn present_scan_tile(
    window: HWND,
    tile: &crate::scanning::FrameTile,
) -> Result<(), String> {
    let (layout, surface) = tile_surface(tile)?;
    surface.present(window, layout.x, layout.y)
}

fn tile_surface(tile: &crate::scanning::FrameTile) -> Result<(Layout, Surface), String> {
    let pixmap = crate::scan_tile::bitmap(tile)?;
    let paint = tile.paint_rect();
    let label_left = (tile.rect.x.round() - paint.x.round()) as i32;
    let label_width = tile.rect.width.round().max(1.0) as i32;
    let width = pixmap.width() as i32;
    let height = pixmap.height() as i32;
    let horizontal_padding = (8.0 * tile.scale).round().max(1.0) as i32;
    let vertical_padding = (6.0 * tile.scale).round().max(1.0) as i32;
    let horizontal_padding = horizontal_padding.min((label_width - 1) / 2);
    let vertical_padding = vertical_padding.min((height - 1).max(0) / 2);
    let layout = Layout {
        x: paint.x.round() as i32,
        y: tile.rect.y.round() as i32,
        width,
        height,
        scale: tile.scale * crate::scan_tile::keyboard_font_size(tile) / FONT_SIZE,
        chips: vec![RECT {
            left: label_left + horizontal_padding,
            top: vertical_padding,
            right: label_left + label_width - horizontal_padding,
            bottom: height - vertical_padding,
        }],
    };
    let (surface, _) = surface_with_text(
        std::slice::from_ref(&tile.text),
        &layout,
        pixmap,
        Some(tile),
        true,
        true,
        crate::scan_tile::text_rgb(tile),
    )?;
    Ok((layout, surface))
}

/// Composite before fading. Separate translucent windows would show the
/// background through each key and make the keys more opaque than the gaps.
pub(crate) fn panel_bitmap(
    tiles: &[crate::scanning::FrameTile],
    previous: &[crate::scanning::FrameTile],
    cache: &mut Vec<Pixmap>,
) -> Result<Pixmap, String> {
    let background = tiles
        .first()
        .filter(|tile| tile.is_panel_background())
        .ok_or("Missing panel background")?;
    let mut panel = crate::scan_tile::bitmap(background)?;
    cache.truncate(tiles.len() - 1);
    for (index, tile) in tiles[1..].iter().enumerate() {
        if previous.get(index + 1) != Some(tile) || index >= cache.len() {
            let (layout, mut surface) = tile_surface(tile)?;
            let mut pixels = Pixmap::new(layout.width as u32, layout.height as u32)
                .ok_or("Cannot allocate panel key")?;
            // Swapping red and blue also converts the GDI buffer back to RGBA.
            copy_premultiplied_rgba_to_bgra(surface.pixels(), pixels.data_mut())?;
            if index == cache.len() {
                cache.push(pixels);
            } else {
                cache[index] = pixels;
            }
        }
        let rect = tile.paint_rect();
        panel.draw_pixmap(
            (rect.x.round() - background.rect.x.round()) as i32,
            (rect.y.round() - background.rect.y.round()) as i32,
            cache[index].as_ref(),
            &Default::default(),
            Transform::identity(),
            None,
        );
    }
    Ok(panel)
}

pub(crate) fn present_scan_prompt(
    window: HWND,
    text: &str,
    rect: crate::scanning::Rect,
    scale: f64,
    screen: Option<crate::scanning::Rect>,
    style: crate::scan_tile::HudStyle,
) -> Result<(), String> {
    let labels = [text.to_owned()];
    let draw = |rect: crate::scanning::Rect| {
        use crate::scan_tile::{hud_bitmap, HUD_FONT_SIZE, HUD_PADDING};
        let width = rect.width.round().max(1.0) as i32;
        let height = rect.height.round().max(1.0) as i32;
        let padding = (HUD_PADDING * scale).round() as i32;
        let layout = Layout {
            x: rect.x.round() as i32,
            y: rect.y.round() as i32,
            width,
            height,
            scale: scale * HUD_FONT_SIZE / FONT_SIZE,
            chips: vec![RECT {
                left: padding.min(width / 2),
                top: padding.min(height / 2),
                right: (width - padding).max(width / 2 + 1),
                bottom: (height - padding).max(height / 2 + 1),
            }],
        };
        let bitmap = hud_bitmap(width as u32, height as u32, scale, style)?;
        surface_with_text(
            &labels,
            &layout,
            bitmap,
            None,
            true,
            true,
            style.appearance.palette().text,
        )
    };
    let (mut surface, height) = draw(rect)?;
    let fitted = screen.map_or(rect, |screen| {
        crate::scan_host::hud_rect(rect, screen, f64::from(height), scale)
    });
    if fitted.height != rect.height || fitted.width != rect.width {
        surface = draw(fitted)?.0;
    }
    surface.present(window, fitted.x.round() as i32, fitted.y.round() as i32)
}

#[cfg(test)]
mod tests {
    #[test]
    fn empty_keyboard_backdrop_label_never_reaches_native_text_drawing() {
        let layout = super::Layout {
            x: 0,
            y: 0,
            width: 100,
            height: 50,
            scale: 1.0,
            chips: vec![windows::Win32::Foundation::RECT {
                left: 8,
                top: 6,
                right: 92,
                bottom: 44,
            }],
        };
        for wrapped in [false, true] {
            let result = super::surface_with_text(
                &[String::new()],
                &layout,
                Pixmap::new(100, 50).unwrap(),
                None,
                wrapped,
                wrapped,
                [255, 255, 255],
            );
            assert!(result
                .and_then(|(surface, _)| surface.present(HWND::default(), 0, 0))
                .is_err());
        }
    }
    use super::*;
    use std::ffi::c_void;
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, GetWindowRect, IsWindowVisible, SendMessageTimeoutW, GWL_EXSTYLE,
        SMTO_ABORTIFHUNG, WINDOW_EX_STYLE, WM_NULL, WS_EX_LAYERED, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
    };

    #[derive(Default)]
    struct FakeHost {
        events: Vec<String>,
        pumping: bool,
    }

    impl OverlayHost for FakeHost {
        fn render(&mut self, labels: &[String]) -> Result<(), String> {
            self.events.push(format!("show:{}", labels.join(",")));
            Ok(())
        }

        fn hide(&mut self) {
            self.events.push("hide".into());
        }

        fn pump_messages(&mut self) -> bool {
            self.pumping
        }
    }

    #[test]
    fn held_keys_are_drawn_behind_a_uac_prompt_ready_for_when_it_closes() {
        let (result, visible) = crate::layered_window::on_inactive_desktop(|| {
            let mut host = NativeHost::new().unwrap();
            let result = host.render(&["Shift".to_string()]);
            // SAFETY: `host.window` is the live window `host` owns, and
            // IsWindowVisible only takes a handle.
            (result, unsafe { IsWindowVisible(host.window) }.as_bool())
        });
        assert_eq!(result, Ok(()));
        assert!(visible);
    }

    #[test]
    fn command_loop_renders_latest_updates_and_hides_on_cleanup() {
        let (sender, receiver) = mpsc::channel();
        sender
            .send(Command::SetSnapshot {
                revision: 1,
                labels: vec!["Ctrl".into(), "Shift".into()],
            })
            .unwrap();
        sender
            .send(Command::SetSnapshot {
                revision: 3,
                labels: vec!["Start".into()],
            })
            .unwrap();
        sender
            .send(Command::SetSnapshot {
                revision: 2,
                labels: vec!["Alt".into()],
            })
            .unwrap();
        sender
            .send(Command::SetSnapshot {
                revision: 4,
                labels: Vec::new(),
            })
            .unwrap();
        sender.send(Command::Shutdown).unwrap();
        let mut host = FakeHost {
            pumping: true,
            ..FakeHost::default()
        };
        run_loop(&mut host, receiver, |_| {});
        assert_eq!(
            host.events,
            ["show:Ctrl,Shift", "show:Start", "hide", "hide"]
        );
    }

    #[test]
    fn layout_scales_and_supports_negative_monitor_origins() {
        let labels = vec!["Ctrl".into(), "Shift".into()];
        let normal = layout(
            &labels,
            1.0,
            RECT {
                left: -1920,
                top: 24,
                right: 0,
                bottom: 1080,
            },
        )
        .unwrap();
        assert_eq!((normal.width, normal.height), (184, 70));
        assert_eq!((normal.x, normal.y), (-200, 40));
        assert_eq!(
            normal.chips[0],
            RECT {
                left: 16,
                top: 16,
                right: 84,
                bottom: 54
            }
        );

        let scaled = layout(
            &labels,
            2.0,
            RECT {
                left: 0,
                top: 48,
                right: 3024,
                bottom: 1964,
            },
        )
        .unwrap();
        assert_eq!((scaled.width, scaled.height), (368, 140));
        assert_eq!((scaled.x, scaled.y), (2624, 80));
    }

    #[test]
    fn native_window_is_hidden_and_uses_overlay_styles() {
        let (ready_sender, ready_receiver) = mpsc::sync_channel(1);
        let (stop_sender, stop_receiver) = mpsc::channel();
        let thread = thread::spawn(move || {
            let mut host = NativeHost::new().unwrap();
            ready_sender.send(host.window.0 as isize).unwrap();
            while stop_receiver.try_recv().is_err() {
                assert!(host.pump_messages());
                thread::sleep(Duration::from_millis(2));
            }
            host.hide();
        });
        let raw = ready_receiver.recv_timeout(Duration::from_secs(2)).unwrap();
        let window = HWND(raw as *mut c_void);
        // SAFETY: `window` is the host thread's live overlay window: that thread only
        // destroys it after `stop_sender` is used below. SendMessageTimeoutW writes into the
        // live local `response`.
        unsafe {
            assert!(!IsWindowVisible(window).as_bool());
            let styles = WINDOW_EX_STYLE(GetWindowLongPtrW(window, GWL_EXSTYLE) as u32);
            for required in [
                WS_EX_LAYERED,
                WS_EX_TRANSPARENT,
                WS_EX_TOPMOST,
                WS_EX_TOOLWINDOW,
                WS_EX_NOACTIVATE,
            ] {
                assert!(styles.contains(required));
            }
            let mut response = 0;
            let message = SendMessageTimeoutW(
                window,
                WM_NULL,
                WPARAM(0),
                LPARAM(0),
                SMTO_ABORTIFHUNG,
                1_000,
                Some(&mut response),
            );
            assert_ne!(message.0, 0, "modifier overlay did not service WM_NULL");
        }
        stop_sender.send(()).unwrap();
        thread.join().unwrap();
    }

    #[test]
    #[ignore = "Exports synthetic panels through the native Windows text renderer; no input or desktop capture"]
    fn export_panel_size_fixtures() {
        use crate::{
            scan_panel::Dock,
            scan_preferences::{PanelSize, PanelTheme, Resolved},
            scanning::Rect,
        };
        let directory =
            std::env::var("SWITCHIFY_PANEL_FIXTURES").expect("fixture output directory");
        std::fs::create_dir_all(&directory).unwrap();
        let screen = Rect {
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
        };
        let presets = [PanelSize::Small, PanelSize::Medium, PanelSize::Large]
            .into_iter()
            .flat_map(|size| [(size, PanelTheme::Dark), (size, PanelTheme::Light)]);
        for (size, theme) in presets {
            let mut mouse = crate::scan_mouse::MousePanel::new(
                Resolved {
                    panel_size: size,
                    panel_theme: theme,
                    ..Default::default()
                },
                2,
                100,
            );
            mouse.dock = Dock { row: 0, column: 0 };
            let keyboard_at = |position| {
                let mut keyboard = crate::scan_keyboard::Keyboard::new(false);
                keyboard.dock = mouse.dock;
                keyboard.set_panel_size(size);
                keyboard.set_panel_theme(theme);
                keyboard.configure_predictions(true, position);
                keyboard
            };
            let mut keyboard = keyboard_at(crate::point_scan::PredictionPosition::Above);
            let keyboard_frame = keyboard.frame(screen, 1.0);
            // Some slots filled, an empty placeholder, and words long
            // enough to need shrinking.
            keyboard.predictions(
                Some(crate::prediction::worker::Batch {
                    token: 1,
                    words: {
                        let mut words = crate::prediction::slots(["I", "the", "extraordinarily"]);
                        words[4] = Some("misunderstanding".into());
                        words
                    },
                }),
                false,
            );
            let predictions_frame = keyboard.frame(screen, 1.0);
            let mut left = keyboard_at(crate::point_scan::PredictionPosition::Left);
            left.predictions(
                Some(crate::prediction::worker::Batch {
                    token: 1,
                    words: crate::prediction::slots(["the", "a", "my", "this", "your", "our"]),
                }),
                false,
            );
            // A tile beside the keys: the suggestions still span the key area.
            keyboard.set_extras(crate::panel_extras::PanelExtras {
                rows: Vec::new(),
                columns: vec![vec![crate::custom_panels::Cell {
                    label: "Hello".into(),
                    action: crate::panel_actions::PanelAction::Text {
                        text: "Hello".into(),
                    },
                    span: 1,
                    color: None,
                    show_icon: false,
                }]],
            });
            let columns_frame = keyboard.frame(screen, 1.0);
            keyboard.set_extras(crate::panel_extras::PanelExtras::default());
            keyboard.set_number_line(true);
            let numbers_frame = keyboard.frame(screen, 1.0);
            keyboard.predictions(None, false);
            keyboard.fixture_page(crate::scan_keyboard::Key::Page(
                crate::scan_keyboard::Page::Symbols,
            ));
            let symbols_frame = keyboard.frame(screen, 1.0);
            keyboard.fixture_page(crate::scan_keyboard::Key::Dock);
            let mouse_frame = mouse.frame(screen, 1.0, false);
            // The Speed and more page, with Blocks on.
            mouse.choose(crate::scan_mouse::Key::Page(
                crate::scan_mouse::MousePage::Speed,
            ));
            mouse.blocks = true;
            let mouse_more_frame = mouse.frame(screen, 1.0, false);
            // One of the user's panels with a tile in every colour, an
            // uncoloured tile and the ways out; the scan is on the first row.
            let coloured = |label: &str, color| crate::custom_panels::Cell {
                label: label.into(),
                action: crate::panel_actions::PanelAction::Text { text: label.into() },
                span: 1,
                color,
                show_icon: false,
            };
            use crate::panel_theme::TileColor::*;
            let mut ways_out = crate::custom_panels::sample("colours", "Colours").rows;
            let colours_panel = crate::custom_panels::CustomPanel {
                rows: vec![
                    vec![
                        coloured("Red", Some(Red)),
                        coloured("Orange", Some(Orange)),
                        coloured("Yellow", Some(Yellow)),
                        coloured("Green", Some(Green)),
                    ],
                    vec![
                        coloured("Blue", Some(Blue)),
                        coloured("Purple", Some(Purple)),
                        coloured("Pink", Some(Pink)),
                        coloured("Grey", Some(Grey)),
                    ],
                    vec![coloured("Default", None), ways_out.remove(1).remove(0)],
                ],
                ..crate::custom_panels::sample("colours", "Colours")
            };
            let colours_frame = crate::scan_menu::Menu::custom(
                &colours_panel,
                Resolved {
                    panel_size: size,
                    panel_theme: theme,
                    ..Default::default()
                },
            )
            .frame(screen, 1.0, mouse.dock, false);
            // Home with its tiles in the colours of what they open, and a
            // menu with its own colour on its band.
            let menu = |kind| {
                crate::scan_menu::Menu::builtin(
                    kind,
                    &crate::builtin_panels::default_document(kind),
                    Resolved {
                        panel_size: size,
                        panel_theme: theme,
                        ..Default::default()
                    },
                    None,
                )
                .frame(screen, 1.0, mouse.dock, false)
            };
            let home_frame = menu(crate::scan_menu::Kind::Home);
            let editing_frame = menu(crate::scan_menu::Kind::Editing);
            for (name, frame) in [
                ("panel-colours", colours_frame),
                ("home", home_frame),
                ("editing", editing_frame),
                ("mouse", mouse_frame),
                ("mouse-more", mouse_more_frame),
                ("keyboard", keyboard_frame),
                ("keyboard-predictions", predictions_frame),
                ("keyboard-predictions-left", left.frame(screen, 1.0)),
                ("keyboard-predictions-columns", columns_frame),
                ("keyboard-numbers", numbers_frame),
                ("keyboard-symbols", symbols_frame),
                ("keyboard-position", keyboard.frame(screen, 1.0)),
            ] {
                panel_bitmap(&frame.tiles, &[], &mut Vec::new())
                    .unwrap()
                    .save_png(std::path::Path::new(&directory).join(match theme {
                        PanelTheme::Light => format!("{name}-{size:?}-light.png"),
                        _ => format!("{name}-{size:?}.png"),
                    }))
                    .unwrap();
            }
        }
    }

    /// The keyboard on a display whose left edge is at `x`.
    fn keyboard_frame(x: f64) -> crate::scanning::Frame {
        let keyboard = crate::scan_keyboard::Keyboard::new(false);
        keyboard.frame(
            crate::scanning::Rect {
                x,
                y: 0.0,
                width: 1280.0,
                height: 720.0,
            },
            1.0,
        )
    }

    #[test]
    fn native_tile_paints_the_icon_above_the_label() {
        let mut tile = crate::scan_tile::test_tile(crate::scanning::TileRole::Utility, "Close");
        tile.style.as_mut().unwrap().icon = Some(crate::panel_actions::PanelAction::Close.icon());
        let mut surface = tile_surface(&tile).unwrap().1;
        let background = crate::scan_tile::bitmap(&tile).unwrap();
        let mut rendered = background.clone();
        copy_premultiplied_rgba_to_bgra(surface.pixels(), rendered.data_mut()).unwrap();
        let has_ink = |mut rows: std::ops::Range<u32>| {
            rows.any(|y| {
                (0..rendered.width()).any(|x| rendered.pixel(x, y) != background.pixel(x, y))
            })
        };
        assert!(has_ink(6..18));
        assert!(has_ink(38..50));
    }

    #[test]
    fn composed_panel_refreshes_changed_keys_on_a_negative_display() {
        let tiles = keyboard_frame(-1280.0).tiles;
        let mut cache = Vec::new();
        let original = panel_bitmap(&tiles, &[], &mut cache).unwrap();
        let mut changed = tiles.clone();
        changed[1].text = "Changed".into();
        let updated = panel_bitmap(&changed, &tiles, &mut cache).unwrap();
        assert_ne!(original.data(), updated.data());
        let fresh = panel_bitmap(&changed, &[], &mut Vec::new()).unwrap();
        assert_eq!(updated.data(), fresh.data());
        // Shrunk, all of it is the one icon tile.
        let screen = crate::scanning::Rect {
            x: -1280.0,
            y: 0.0,
            width: 1280.0,
            height: 720.0,
        };
        let shrunk = crate::scan_panel::shrunk(
            &keyboard_frame(-1280.0),
            "Keyboard",
            Default::default(),
            screen,
        )
        .unwrap();
        let icon = panel_bitmap(&shrunk.tiles, &changed, &mut cache).unwrap();
        let alone = crate::scan_tile::bitmap(&shrunk.tiles[0]).unwrap();
        assert_eq!(icon.data(), alone.data());
        assert!(cache.is_empty());
    }

    #[test]
    fn native_window_render_smoke_becomes_visible_and_hides() {
        let mut host = NativeHost::new().unwrap();
        let frame = keyboard_frame(0.0);
        for tile in &frame.tiles {
            super::present_scan_tile(host.window, tile).unwrap();
            // SAFETY: `host.window` is the live overlay window this test created on this thread.
            unsafe {
                assert!(IsWindowVisible(host.window).as_bool());
            }
        }
        host.hide();
        host.render(&["Ctrl".into(), "Shift".into()]).unwrap();
        // SAFETY: `host.window` is the live overlay window this test created on this
        // thread, and `bounds` is a live local.
        unsafe {
            assert!(IsWindowVisible(host.window).as_bool());
            let mut bounds = RECT::default();
            assert!(GetWindowRect(host.window, &mut bounds).is_ok());
            assert!(bounds.right > bounds.left);
            assert!(bounds.bottom > bounds.top);
        }
        host.hide();
        // SAFETY: `host.window` is the live overlay window this test created on this thread.
        unsafe {
            assert!(!IsWindowVisible(host.window).as_bool());
        }
    }

    #[test]
    fn unavailable_overlay_is_a_safe_no_op() {
        let overlay = WindowsModifierOverlay { sender: None };
        overlay
            .set_snapshot(1, vec!["Ctrl".into()])
            .expect("optional overlay failures must not affect input");
    }
}
