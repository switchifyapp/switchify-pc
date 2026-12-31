//! Native, nonactivating strips, using the same display units as input injection.
use crate::scanning::Rect;

/// Work area in the same native coordinates used by the scan engine.
pub fn work_area(screen: Rect) -> Result<Rect, String> {
    #[cfg(target_os = "windows")]
    // SAFETY: MonitorFromPoint takes a plain POINT and, with
    // MONITOR_DEFAULTTONEAREST, always returns a valid monitor handle.
    // GetMonitorInfoW writes only into `info`, a live local whose cbSize is
    // the size of MONITORINFO, and its result is checked before `info` is read.
    unsafe {
        use windows::Win32::{
            Foundation::POINT,
            Graphics::Gdi::{
                GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
            },
        };
        let monitor = MonitorFromPoint(
            POINT {
                x: (screen.x + screen.width / 2.0) as i32,
                y: (screen.y + screen.height / 2.0) as i32,
            },
            MONITOR_DEFAULTTONEAREST,
        );
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return Err("Display work area is unavailable.".into());
        }
        let r = info.rcWork;
        Ok(Rect {
            x: r.left.into(),
            y: r.top.into(),
            width: (r.right - r.left).into(),
            height: (r.bottom - r.top).into(),
        })
    }
    #[cfg(target_os = "macos")]
    {
        use objc2::MainThreadMarker;
        use objc2_app_kit::NSScreen;
        let mtm = MainThreadMarker::new().ok_or("Keyboard requires the main thread.")?;
        let screens = NSScreen::screens(mtm);
        let primary = screens
            .firstObject()
            .ok_or("Display work area is unavailable.")?;
        let top = primary.frame().origin.y + primary.frame().size.height;
        for s in screens.iter() {
            let r = s.frame();
            if (r.origin.x - screen.x).abs() < 1.0
                && (top - r.origin.y - r.size.height - screen.y).abs() < 1.0
            {
                let r = s.visibleFrame();
                return Ok(Rect {
                    x: r.origin.x,
                    y: top - r.origin.y - r.size.height,
                    width: r.size.width,
                    height: r.size.height,
                });
            }
        }
        Err("Display work area is unavailable.".into())
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    Ok(screen)
}

#[cfg(target_os = "windows")]
mod platform {
    use super::*;
    use windows::{
        core::w,
        Win32::{
            Foundation::HWND,
            UI::{
                Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT},
                WindowsAndMessaging::*,
            },
        },
    };
    pub fn present_translucent(
        hosts: &mut [Host],
        tiles: &[crate::scanning::FrameTile],
        opacity: u8,
        clicks: crate::scanning::ClickArea,
        previous: &[crate::scanning::FrameTile],
        cache: &mut Vec<tiny_skia::Pixmap>,
    ) -> Result<(), String> {
        let pixels =
            crate::modifier_overlay::windows_backend::panel_bitmap(tiles, previous, cache)?;
        let panel = &mut hosts[0];
        panel.ensure_windows(1)?;
        panel.set_clickable(false);
        let rect = tiles[0].rect;
        let mut surface =
            crate::layered_window::Surface::new(pixels.width() as i32, pixels.height() as i32)?;
        crate::layered_window::copy_premultiplied_rgba_to_bgra(pixels.data(), surface.pixels())?;
        surface.present_with_opacity(
            panel.windows[0],
            rect.x.round() as i32,
            rect.y.round() as i32,
            opacity,
        )?;
        // The panel itself passes clicks through. A second window over the
        // part that takes them, drawn all but clear, receives them.
        let hit = &mut hosts[1];
        if let Some(area) = clicks.rect(tiles) {
            // A fully transparent pixel passes clicks through on Windows.
            hit.ensure_windows(1)?;
            hit.set_clickable(true);
            hit.picture(area, |_| {
                let mut pixels = tiny_skia::Pixmap::new(
                    area.width.round().max(1.0) as u32,
                    area.height.round().max(1.0) as u32,
                )
                .ok_or("Cannot allocate the panel's hit area")?;
                pixels.fill(tiny_skia::Color::from_rgba8(0, 0, 0, 1));
                Ok(pixels)
            })?;
        } else {
            hit.hide();
        }
        Ok(())
    }
    /// Whether the mouse message being handled was injected by Switchify.
    fn own_press() -> bool {
        // SAFETY: GetMessageExtraInfo takes no arguments and reads the extra
        // information of the message this thread is handling.
        crate::input::own_input(unsafe { GetMessageExtraInfo() }.0 as i64)
    }
    /// Sent once after `TrackMouseEvent` when the pointer leaves the window.
    const WM_MOUSELEAVE: u32 = 0x02A3;
    /// Where a mouse message for `hwnd` happened, in screen coordinates.
    /// The message carries the position inside the window, which has no
    /// frame, so the window's corner is the client area's.
    fn screen_point(hwnd: HWND, lparam: windows::Win32::Foundation::LPARAM) -> Option<(f64, f64)> {
        let mut window = windows::Win32::Foundation::RECT::default();
        // SAFETY: `hwnd` is the live window the calling procedure was called
        // for, and GetWindowRect writes only into `window`, a live local.
        unsafe { GetWindowRect(hwnd, &mut window) }.ok()?;
        // The low and high words are signed: a captured or dragged pointer
        // can be left of or above the window.
        let x = i32::from(lparam.0 as u16 as i16);
        let y = i32::from((lparam.0 >> 16) as u16 as i16);
        Some((f64::from(window.left + x), f64::from(window.top + y)))
    }
    /// Only a host that takes clicks receives mouse messages: the menu bar,
    /// and every tile of a panel chosen by touch. Every other host is
    /// click-through. A click never activates the host, so the controlled
    /// application keeps focus.
    unsafe extern "system" fn window_proc(
        hwnd: HWND,
        message: u32,
        wparam: windows::Win32::Foundation::WPARAM,
        lparam: windows::Win32::Foundation::LPARAM,
    ) -> windows::Win32::Foundation::LRESULT {
        use windows::Win32::Foundation::LRESULT;
        match message {
            // A click Switchify made itself is meant for the window behind
            // the panel. The panel hides for it, and one that still arrives
            // here chooses nothing.
            WM_LBUTTONDOWN if own_press() => {
                crate::panel_clicks::cancelled();
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                // The bar is a background window, so it only ever hears
                // about the mouse while the pointer is over it. Ask to be
                // told when the pointer leaves, so a press dragged off the
                // bar is not a click.
                // SAFETY: `hwnd` is the live window this procedure was called
                // for. The TRACKMOUSEEVENT is a temporary that outlives the
                // call, and its cbSize is its own size.
                unsafe {
                    let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    });
                }
                match screen_point(hwnd, lparam) {
                    Some(at) => crate::panel_clicks::pressed(at),
                    None => crate::panel_clicks::cancelled(),
                }
                LRESULT(0)
            }
            // A release only reaches the host with the pointer over it.
            WM_LBUTTONUP => {
                match screen_point(hwnd, lparam) {
                    Some(at) => crate::panel_clicks::released(at),
                    None => crate::panel_clicks::cancelled(),
                }
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                crate::panel_clicks::cancelled();
                LRESULT(0)
            }
            // The pointer is over the bar with the button up: whatever was
            // pressed ended elsewhere. 0x0001 is MK_LBUTTON.
            WM_MOUSEMOVE if wparam.0 & 0x0001 == 0 => {
                crate::panel_clicks::cancelled();
                LRESULT(0)
            }
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            WM_SETCURSOR => {
                // SAFETY: IDC_HAND is a system cursor, so no module handle is
                // passed, and SetCursor only gets a cursor LoadCursorW returned
                // successfully. The shared system cursor is never destroyed.
                unsafe {
                    if let Ok(cursor) = LoadCursorW(None, IDC_HAND) {
                        SetCursor(Some(cursor));
                    }
                }
                LRESULT(1)
            }
            // SAFETY: forwards the message this procedure received, with its
            // original window and parameters, on the window's own thread.
            _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
        }
    }
    static CLASS: crate::layered_window::LayeredClass = crate::layered_window::LayeredClass::new(
        w!("SwitchifyPointScanStrip"),
        WNDCLASS_STYLES(0),
        Some(window_proc),
    );
    pub struct Host {
        windows: Vec<HWND>,
        last_rects: Vec<crate::scanning::PaintedRect>,
        /// The last bitmap shown by `picture`, so an unchanged one is not sent again.
        last_picture: Option<(Rect, Vec<u8>)>,
        /// The host takes mouse clicks instead of passing them through.
        clickable: bool,
    }
    impl Host {
        pub fn new() -> Result<Self, String> {
            Ok(Self {
                windows: vec![],
                last_rects: vec![],
                last_picture: None,
                clickable: false,
            })
        }
        fn set_clickable(&mut self, clickable: bool) {
            if self.clickable == clickable {
                return;
            }
            // SAFETY: callers run `ensure_windows(1)` first,
            // so `windows[0]` is a window this host created and has not
            // destroyed (only Drop destroys them). Reading and writing
            // GWL_EXSTYLE passes no pointers.
            unsafe {
                let styles = GetWindowLongPtrW(self.windows[0], GWL_EXSTYLE) as u32;
                let styles = if clickable {
                    styles & !WS_EX_TRANSPARENT.0
                } else {
                    styles | WS_EX_TRANSPARENT.0
                };
                SetWindowLongPtrW(self.windows[0], GWL_EXSTYLE, styles as isize);
            }
            self.clickable = clickable;
        }
        fn ensure_windows(&mut self, count: usize) -> Result<(), String> {
            while self.windows.len() < count {
                self.windows.push(CLASS.create_window()?);
            }
            Ok(())
        }
        pub fn render(&mut self, rects: &[crate::scanning::PaintedRect]) -> Result<(), String> {
            if self.last_rects == rects {
                return Ok(());
            }
            self.last_picture = None;
            self.ensure_windows(rects.len())?;
            // SAFETY: each `window` is a handle this host created and only
            // destroys in Drop, and ShowWindow passes no pointers.
            unsafe {
                for (index, window) in self.windows.iter().enumerate() {
                    if let Some(paint) = rects.get(index) {
                        let r = &paint.rect;
                        crate::layered_window::present_solid(
                            *window,
                            r.x.round() as i32,
                            r.y.round() as i32,
                            r.width.round().max(1.0) as i32,
                            r.height.round().max(1.0) as i32,
                            paint.color,
                            paint.opacity,
                        )?;
                    } else {
                        let _ = ShowWindow(*window, SW_HIDE);
                    }
                }
            }
            self.last_rects = rects.to_vec();
            Ok(())
        }
        pub fn text_panel(
            &mut self,
            text: &str,
            rect: Rect,
            scale: f64,
            screen: Option<Rect>,
            style: crate::scan_tile::HudStyle,
        ) -> Result<(), String> {
            self.ensure_windows(1)?;
            self.last_picture = None;
            crate::modifier_overlay::windows_backend::present_scan_prompt(
                self.windows[0],
                text,
                rect,
                scale,
                screen,
                style,
            )?;
            // The prompt host can predate an open panel. Showing an already
            // visible window does not put it above newly created tile hosts.
            // SAFETY: `ensure_windows(1)` above guarantees `windows[0]` is a
            // live window owned by this host; HWND_TOPMOST is a documented
            // sentinel and no pointers are passed.
            unsafe {
                SetWindowPos(
                    self.windows[0],
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                )
                .map_err(|error| error.to_string())
            }
        }
        pub fn countdown(&mut self, countdown: &crate::scanning::Countdown) -> Result<(), String> {
            self.picture(countdown.rect(), |ratio| countdown.bitmap(ratio))
        }
        /// Shows a bitmap at `rect`. `draw` gets the device pixels per display
        /// unit, which on Windows is always one.
        pub fn picture(
            &mut self,
            rect: Rect,
            draw: impl FnOnce(f64) -> Result<tiny_skia::Pixmap, String>,
        ) -> Result<(), String> {
            self.ensure_windows(1)?;
            let pixels = draw(1.0)?;
            if self
                .last_picture
                .as_ref()
                .is_some_and(|(old, data)| *old == rect && data == pixels.data())
            {
                return Ok(());
            }
            self.last_picture = None;
            crate::layered_window::present_rgba(
                self.windows[0],
                rect.x.round() as i32,
                rect.y.round() as i32,
                pixels.width() as i32,
                pixels.height() as i32,
                pixels.data(),
            )?;
            self.last_picture = Some((rect, pixels.take()));
            Ok(())
        }
        /// Puts a shown picture back above overlay windows shown after it,
        /// without moving or redrawing it.
        pub fn raise(&self) {
            if self.last_picture.is_some() {
                if let Some(window) = self.windows.first() {
                    // SAFETY: `window` is a live handle owned by this host
                    // (only Drop destroys it); no pointers are passed.
                    unsafe {
                        let _ = SetWindowPos(
                            *window,
                            Some(HWND_TOPMOST),
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                        );
                    }
                }
            }
        }
        /// Shows one tile of a panel that takes clicks on `clicks`.
        pub fn tile(
            &mut self,
            tile: &crate::scanning::FrameTile,
            clicks: crate::scanning::ClickArea,
        ) -> Result<(), String> {
            self.ensure_windows(1)?;
            self.last_picture = None;
            // A panel chosen by touch takes clicks everywhere, its background
            // included, so a touch that misses a tile does not land on the
            // window behind.
            self.set_clickable(tile.is_menu_bar() || clicks != crate::scanning::ClickArea::MenuBar);
            crate::modifier_overlay::windows_backend::present_scan_tile(self.windows[0], tile)
        }
        pub fn hide(&mut self) {
            self.last_rects.clear();
            self.last_picture = None;
            if self.clickable {
                crate::panel_clicks::cancelled();
            }
            for window in &self.windows {
                // SAFETY: `window` is a live handle owned by this host (only
                // Drop destroys it); ShowWindow passes no pointers.
                unsafe {
                    let _ = ShowWindow(*window, SW_HIDE);
                }
            }
        }
    }
    impl Drop for Host {
        fn drop(&mut self) {
            for window in &self.windows {
                // SAFETY: this host created each window and destroys it
                // exactly once, here; the handles are dropped with the host.
                unsafe {
                    let _ = DestroyWindow(*window);
                }
            }
        }
    }
    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn reused_prompt_stays_above_panel_without_taking_focus() {
            let rect = Rect {
                x: 0.0,
                y: 0.0,
                width: 200.0,
                height: 48.0,
            };
            // SAFETY: GetForegroundWindow takes no arguments.
            let foreground = unsafe { GetForegroundWindow() };
            let mut title = Host::new().unwrap();
            title
                .text_panel("Hold Select", rect, 1.0, None, Default::default())
                .unwrap();
            let mut panel = Host::new().unwrap();
            panel
                .tile(
                    &crate::scanning::FrameTile::panel_background(
                        Rect {
                            height: 240.0,
                            ..rect
                        },
                        1.0,
                        Default::default(),
                        Default::default(),
                    ),
                    Default::default(),
                )
                .unwrap();
            // Reuse the prompt created before the opaque panel, including an
            // unchanged prompt on the next scan tick and a change of text.
            for text in ["Hold Select", "Hold Select", "Choose drag destination"] {
                title
                    .text_panel(text, rect, 1.0, None, Default::default())
                    .unwrap();
                // SAFETY: both hosts are alive, so their windows exist;
                // GetWindow walks the z-order by handle and the loop stops on
                // an invalid one. No call here takes a pointer.
                unsafe {
                    let mut above = GetWindow(panel.windows[0], GW_HWNDPREV).unwrap();
                    while above != title.windows[0] && !above.is_invalid() {
                        above = GetWindow(above, GW_HWNDPREV).unwrap_or_default();
                    }
                    assert_eq!(above, title.windows[0], "title must be above panel");
                    assert_eq!(GetForegroundWindow(), foreground);
                    let styles = GetWindowLongPtrW(title.windows[0], GWL_EXSTYLE) as u32;
                    assert_ne!(styles & WS_EX_NOACTIVATE.0, 0);
                    assert_ne!(styles & WS_EX_TRANSPARENT.0, 0);
                }
            }
        }

        #[test]
        fn a_host_takes_clicks_on_the_menu_bar_or_a_touched_panel_and_never_activates() {
            use crate::panel_clicks::{take_click, Click};
            use crate::scanning::{ClickArea, TileRole};
            use windows::Win32::Foundation::{LPARAM, WPARAM};
            // Away from the screen's corner, so a point that ignored the
            // window's position would be wrong.
            let rect = Rect {
                x: 40.0,
                y: 60.0,
                width: 300.0,
                height: 28.0,
            };
            let key = |role| crate::scanning::FrameTile {
                thickness: Default::default(),
                color: Default::default(),
                appearance: Default::default(),
                band: None,
                text: "Settings".into(),
                rect,
                scale: 1.0,
                style: Some(crate::scanning::TileStyle {
                    icon: None,
                    role,
                    active: false,
                    row_scan: None,
                    strip: Default::default(),
                }),
                selected: false,
            };
            // A mouse message's position inside the window, as two signed words.
            let inside =
                |x: i16, y: i16| Some(LPARAM(((y as u16 as isize) << 16) | (x as u16 as isize)));
            let down = Some(WPARAM(1));
            let up = Some(WPARAM(0));
            // SAFETY: GetForegroundWindow takes no arguments.
            let foreground = unsafe { GetForegroundWindow() };
            let mut host = Host::new().unwrap();
            let styles =
                // SAFETY: only called after `tile`, which creates
                // `windows[0]`, while the host is alive; no pointers are passed.
                |host: &Host| unsafe { GetWindowLongPtrW(host.windows[0], GWL_EXSTYLE) as u32 };
            host.tile(&key(TileRole::MenuBar), ClickArea::MenuBar)
                .unwrap();
            let bar = styles(&host);
            assert_eq!(bar & WS_EX_TRANSPARENT.0, 0, "the bar takes clicks");
            assert_ne!(bar & WS_EX_NOACTIVATE.0, 0, "but never takes focus");
            let _guard = crate::panel_clicks::TEST_LOCK
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            crate::panel_clicks::cancelled();
            let _ = take_click();
            // SAFETY: `window` is the live host window created by `tile`,
            // the messages are sent from the thread that created it, and none
            // of them carries a pointer parameter.
            unsafe {
                let window = host.windows[0];
                assert_eq!(
                    SendMessageW(window, WM_MOUSEACTIVATE, None, None).0,
                    MA_NOACTIVATE as isize
                );
                SendMessageW(window, WM_LBUTTONUP, up, inside(5, 7));
                assert_eq!(take_click(), None, "a drag released over the bar");
                // A press Switchify injected carries its marker and is not a
                // click, whether a switch or a phone made it.
                for marker in [
                    crate::input::SCAN_EVENT_MARKER,
                    crate::input::PHONE_EVENT_MARKER,
                ] {
                    SetMessageExtraInfo(LPARAM(marker as isize));
                    SendMessageW(window, WM_LBUTTONDOWN, down, inside(5, 7));
                    SetMessageExtraInfo(LPARAM(0));
                    SendMessageW(window, WM_LBUTTONUP, up, inside(5, 7));
                    assert_eq!(take_click(), None, "{marker:#x}");
                }
                SendMessageW(window, WM_LBUTTONDOWN, down, inside(5, 7));
                SendMessageW(window, WM_LBUTTONUP, up, inside(9, 11));
            }
            assert_eq!(
                take_click(),
                Some(Click {
                    pressed: (45.0, 67.0),
                    released: (49.0, 71.0),
                }),
                "a press and release is a click, placed on the screen"
            );
            // SAFETY: as above, the host window is alive and owned by this
            // thread, and no message carries a pointer parameter.
            unsafe {
                let window = host.windows[0];
                // A press dragged off the bar: the pointer leaves before any
                // release reaches the bar.
                SendMessageW(window, WM_LBUTTONDOWN, down, inside(5, 7));
                SendMessageW(window, WM_MOUSELEAVE, None, None);
                SendMessageW(window, WM_LBUTTONUP, up, inside(5, 7));
                assert_eq!(take_click(), None, "released off the bar");
                // A press whose release the bar never saw: the pointer comes
                // back over the bar with the button up.
                SendMessageW(window, WM_LBUTTONDOWN, down, inside(5, 7));
                SendMessageW(window, WM_MOUSEMOVE, up, inside(5, 7));
                SendMessageW(window, WM_LBUTTONUP, up, inside(5, 7));
                assert_eq!(take_click(), None, "button already up");
                // Moving over the bar with the button held keeps the press.
                // A position left of and above the window is negative.
                SendMessageW(window, WM_LBUTTONDOWN, down, inside(5, 7));
                SendMessageW(window, WM_MOUSEMOVE, down, inside(6, 7));
                SendMessageW(window, WM_LBUTTONUP, up, inside(-3, -4));
                assert_eq!(
                    take_click(),
                    Some(Click {
                        pressed: (45.0, 67.0),
                        released: (37.0, 56.0),
                    }),
                    "held across a move"
                );
            }
            // A press still held when the panel hides is forgotten, so a later
            // drag released over the bar is not a click.
            // SAFETY: the host window is alive and owned by this thread, and
            // the message carries no pointer parameter.
            unsafe {
                SendMessageW(host.windows[0], WM_LBUTTONDOWN, down, inside(5, 7));
            }
            host.hide();
            host.tile(&key(TileRole::MenuBar), ClickArea::MenuBar)
                .unwrap();
            // SAFETY: hiding keeps the window and `tile` shows it again, so
            // the handle is live; the message carries no pointer parameter.
            unsafe {
                SendMessageW(host.windows[0], WM_LBUTTONUP, up, inside(5, 7));
            }
            assert_eq!(take_click(), None, "hidden mid-press");
            // The same host later shows a key, which passes clicks through
            // unless the panel is chosen by touch.
            host.tile(&key(TileRole::Utility), ClickArea::MenuBar)
                .unwrap();
            assert_ne!(styles(&host) & WS_EX_TRANSPARENT.0, 0);
            for role in [TileRole::Utility, TileRole::Panel, TileRole::MenuBar] {
                host.tile(&key(role), ClickArea::Panel).unwrap();
                let touched = styles(&host);
                assert_eq!(touched & WS_EX_TRANSPARENT.0, 0, "{role:?} takes touches");
                assert_ne!(touched & WS_EX_NOACTIVATE.0, 0, "{role:?} takes no focus");
            }
            host.tile(&key(TileRole::Utility), ClickArea::Panel)
                .unwrap();
            // SAFETY: the host window is alive and owned by this thread, and
            // the messages carry no pointer parameter.
            unsafe {
                let window = host.windows[0];
                assert_eq!(
                    SendMessageW(window, WM_MOUSEACTIVATE, None, None).0,
                    MA_NOACTIVATE as isize
                );
                SendMessageW(window, WM_LBUTTONDOWN, down, inside(20, 10));
                SendMessageW(window, WM_LBUTTONUP, up, inside(21, 12));
            }
            assert_eq!(
                take_click(),
                Some(Click {
                    pressed: (60.0, 70.0),
                    released: (61.0, 72.0),
                }),
                "a touch on a key is reported where it happened"
            );
            // A touched key hidden mid-press forgets the press too.
            // SAFETY: as above.
            unsafe {
                SendMessageW(host.windows[0], WM_LBUTTONDOWN, down, inside(20, 10));
            }
            host.hide();
            host.tile(&key(TileRole::Utility), ClickArea::Panel)
                .unwrap();
            // SAFETY: as above; `tile` shows the kept window again.
            unsafe {
                SendMessageW(host.windows[0], WM_LBUTTONUP, up, inside(20, 10));
            }
            assert_eq!(take_click(), None, "hidden mid-touch");
            // Turning touch off makes the key pass clicks through again.
            host.tile(&key(TileRole::Utility), ClickArea::MenuBar)
                .unwrap();
            assert_ne!(styles(&host) & WS_EX_TRANSPARENT.0, 0);
            // SAFETY: GetForegroundWindow takes no arguments.
            assert_eq!(unsafe { GetForegroundWindow() }, foreground);
        }
    }
}
#[cfg(target_os = "macos")]
mod platform {
    use super::*;
    use objc2::{rc::Retained, MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{NSColor, NSPanel, NSScreen};
    use objc2_foundation::{NSPoint, NSRect, NSSize};
    fn set_label_color(label: &objc2_app_kit::NSTextField, [r, g, b]: [u8; 3]) {
        label.setTextColor(Some(&NSColor::colorWithSRGBRed_green_blue_alpha(
            f64::from(r) / 255.0,
            f64::from(g) / 255.0,
            f64::from(b) / 255.0,
            1.0,
        )));
    }

    struct PromptCache {
        text: String,
        requested: Rect,
        scale: f64,
        screen: Option<Rect>,
        style: crate::scan_tile::HudStyle,
    }
    pub struct Host {
        panels: Vec<Retained<NSPanel>>,
        image_view: Option<Retained<objc2_app_kit::NSImageView>>,
        /// The last bitmap shown by `picture`, so an unchanged one is not sent again.
        last_picture: Option<(Rect, Vec<u8>)>,
        last_rects: Vec<crate::scanning::PaintedRect>,
        last_title: Option<PromptCache>,
        title: Option<(
            Retained<objc2_app_kit::NSImageView>,
            Retained<objc2_app_kit::NSTextField>,
        )>,
    }
    impl Host {
        pub fn new() -> Result<Self, String> {
            Ok(Self {
                panels: vec![],
                image_view: None,
                last_picture: None,
                last_rects: vec![],
                title: None,
                last_title: None,
            })
        }
        pub fn render(&mut self, rects: &[crate::scanning::PaintedRect]) -> Result<(), String> {
            let mtm =
                MainThreadMarker::new().ok_or("Point scan requires the AppKit main thread.")?;
            if self.last_rects != rects {
                // The panel moves, so a picture skipped as unchanged would be in the wrong place.
                self.last_picture = None;
                let screens = NSScreen::screens(mtm);
                let primary = screens
                    .firstObject()
                    .ok_or("No scanning display is available.")?;
                let top = primary.frame().origin.y + primary.frame().size.height;
                while self.panels.len() < rects.len() {
                    self.panels.push(crate::overlay::platform::make_panel(mtm));
                }
                for (panel, paint) in self.panels.iter().zip(rects) {
                    let r = &paint.rect;
                    panel.setBackgroundColor(Some(&NSColor::colorWithSRGBRed_green_blue_alpha(
                        paint.color[0] as f64 / 255.0,
                        paint.color[1] as f64 / 255.0,
                        paint.color[2] as f64 / 255.0,
                        paint.opacity as f64 / 255.0,
                    )));
                    panel.setFrame_display(
                        NSRect::new(
                            NSPoint::new(r.x, top - r.y - r.height),
                            NSSize::new(r.width, r.height),
                        ),
                        false,
                    );
                }
                self.last_rects = rects.to_vec();
            }
            // Every tile is its own panel at one window level, so a frame is
            // presented background first and its keys after it. Order the
            // panel front on every presentation, not only when its geometry
            // changed: a key whose rect is unchanged must still rise above a
            // background that was just raised, or the panel shows no keys.
            for (index, panel) in self.panels.iter().enumerate() {
                if index < rects.len() {
                    panel.orderFrontRegardless();
                } else {
                    panel.orderOut(None);
                }
            }
            Ok(())
        }
        pub fn text_panel(
            &mut self,
            text: &str,
            requested: Rect,
            scale: f64,
            screen: Option<Rect>,
            style: crate::scan_tile::HudStyle,
        ) -> Result<(), String> {
            use objc2_app_kit::{
                NSFont, NSFontWeightSemibold, NSImageView, NSTextAlignment, NSTextField,
            };
            use objc2_foundation::NSString;
            if self.last_title.as_ref().is_some_and(|old| {
                old.text == text
                    && old.requested == requested
                    && old.scale == scale
                    && old.screen == screen
                    && old.style == style
            }) {
                // Tile windows may have been raised since this title was
                // painted, even when its text and geometry are unchanged.
                if let Some(panel) = self.panels.first() {
                    panel.orderFrontRegardless();
                }
                return Ok(());
            }
            let mtm = MainThreadMarker::new().ok_or("Scan prompt requires the main thread.")?;
            let mut rect =
                screen.map_or(requested, |screen| hud_rect(requested, screen, 0.0, scale));
            let bounds = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(rect.width, rect.height));
            if self.title.is_none() {
                let view = NSImageView::initWithFrame(NSImageView::alloc(mtm), bounds);
                let label = NSTextField::wrappingLabelWithString(&NSString::from_str(text), mtm);
                label.setAlignment(NSTextAlignment::Center);
                view.addSubview(&label);
                self.title = Some((view, label));
            }
            let (view, label) = self.title.as_ref().ok_or("Scan prompt is unavailable.")?;
            view.setFrame(bounds);
            set_label_color(label, style.appearance.palette().text);
            let value = NSString::from_str(text);
            if label.stringValue() != value {
                label.setStringValue(&value);
            }
            label.setFont(Some(&NSFont::systemFontOfSize_weight(
                crate::scan_tile::HUD_FONT_SIZE * scale,
                // SAFETY: NSFontWeightSemibold is an immutable AppKit constant
                // that is initialised before any Rust code runs.
                unsafe { NSFontWeightSemibold },
            )));
            let width = (rect.width - 2.0 * crate::scan_tile::HUD_PADDING * scale).max(1.0);
            let measured = label
                .cell()
                .ok_or("Scan prompt text is unavailable.")?
                .cellSizeForBounds(NSRect::new(
                    NSPoint::new(0.0, 0.0),
                    NSSize::new(width, f64::MAX),
                ));
            if let Some(screen) = screen {
                rect = hud_rect(requested, screen, measured.height, scale);
            }
            let height = measured
                .height
                .min((rect.height - 2.0 * crate::scan_tile::HUD_PADDING * scale).max(1.0));
            view.setFrame(NSRect::new(
                NSPoint::new(0.0, 0.0),
                NSSize::new(rect.width, rect.height),
            ));

            label.setFrame(NSRect::new(
                NSPoint::new(
                    crate::scan_tile::HUD_PADDING * scale,
                    (rect.height - height) / 2.0,
                ),
                NSSize::new(width, height),
            ));
            let view = view.clone();
            self.render(&[crate::scanning::PaintedRect {
                rect,
                color: [30, 35, 46],
                opacity: 0,
                role: crate::scanning::VisualRole::Accent,
            }])?;
            let panel = self
                .panels
                .first()
                .ok_or("Scan prompt panel is unavailable.")?;
            let ratio = panel.backingScaleFactor();
            let pixels = crate::scan_tile::hud_bitmap(
                (rect.width * ratio).round().max(1.0) as u32,
                (rect.height * ratio).round().max(1.0) as u32,
                scale * ratio,
                style,
            )?;
            let image = crate::overlay::platform::image_from_rgba_rect(
                pixels.data(),
                pixels.width() as usize,
                pixels.height() as usize,
                rect.width,
                rect.height,
            )?;
            view.setImage(Some(&image));
            if panel.contentView().as_deref() != Some(view.as_ref()) {
                panel.setContentView(Some(&view));
            }
            self.last_title = Some(PromptCache {
                text: text.to_owned(),
                requested,
                scale,
                screen,
                style,
            });
            Ok(())
        }
        pub fn countdown(&mut self, countdown: &crate::scanning::Countdown) -> Result<(), String> {
            self.picture(countdown.rect(), |ratio| countdown.bitmap(ratio))
        }
        /// Shows a bitmap at `rect`. `draw` gets the device pixels per point
        /// of the display the panel is on.
        pub fn picture(
            &mut self,
            rect: Rect,
            draw: impl FnOnce(f64) -> Result<tiny_skia::Pixmap, String>,
        ) -> Result<(), String> {
            use objc2_app_kit::NSImageView;
            let mtm = MainThreadMarker::new().ok_or("Overlay drawing requires the main thread.")?;
            // A picture already showing at this rect needs no move or reorder;
            // `hide` forgets it, so a hidden panel is always shown again.
            if self.last_picture.as_ref().map(|(old, _)| *old) != Some(rect) {
                self.render(&[crate::scanning::PaintedRect {
                    rect,
                    color: [0, 0, 0],
                    opacity: 0,
                    role: crate::scanning::VisualRole::Accent,
                }])?;
            }
            let ratio = self.panels[0].backingScaleFactor();
            let pixels = draw(ratio)?;
            let bounds = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(rect.width, rect.height));
            if self.image_view.is_none() {
                let view = NSImageView::initWithFrame(NSImageView::alloc(mtm), bounds);
                self.image_view = Some(view);
            }
            let view = self.image_view.clone().unwrap();
            let shown = self.panels[0].contentView().as_deref() == Some(view.as_ref());
            if shown
                && self
                    .last_picture
                    .as_ref()
                    .is_some_and(|(old, data)| *old == rect && data == pixels.data())
            {
                return Ok(());
            }
            self.last_picture = None;
            let image = crate::overlay::platform::image_from_rgba_rect(
                pixels.data(),
                pixels.width() as usize,
                pixels.height() as usize,
                rect.width,
                rect.height,
            )?;
            if !shown {
                self.panels[0].setContentView(Some(&view));
            }
            view.setFrame(bounds);
            view.setImage(Some(&image));
            self.last_picture = Some((rect, pixels.take()));
            Ok(())
        }
        /// Puts a shown picture back above overlay panels ordered front after
        /// it, without moving or redrawing it.
        pub fn raise(&self) {
            if self.last_picture.is_some() {
                if let Some(panel) = self.panels.first() {
                    panel.orderFrontRegardless();
                }
            }
        }
        pub fn hide(&mut self) {
            self.last_title = None;
            self.last_picture = None;
            self.last_rects.clear();
            for panel in &self.panels {
                panel.orderOut(None);
            }
        }
    }
    struct TileView {
        container: Retained<objc2_app_kit::NSView>,
        image: Retained<objc2_app_kit::NSImageView>,
        label: Retained<objc2_app_kit::NSTextField>,
        shown: Option<crate::scanning::FrameTile>,
    }
    /// Every tile of a panel, such as the keyboard, in one window. Its views
    /// are reused and committed together, and the window is ordered front
    /// only once they are ready, so a frame never appears one key at a time.
    pub struct TilePanel {
        panel: Retained<NSPanel>,
        content: Retained<objc2_app_kit::NSView>,
        views: Vec<TileView>,
        /// The part that takes mouse clicks, in a panel of its own over the
        /// tile panel, which passes them through.
        hit_area: Option<Retained<NSPanel>>,
    }
    objc2::define_class!(
        /// The content of the panel that takes clicks. It reports where the
        /// mouse was pressed and released; the nonactivating panel keeps
        /// focus where it was.
        #[unsafe(super(objc2_app_kit::NSView))]
        #[thread_kind = objc2::MainThreadOnly]
        #[name = "SwitchifyScanHitAreaView"]
        struct HitAreaView;

        impl HitAreaView {
            #[unsafe(method(mouseDown:))]
            fn mouse_down(&self, event: &objc2_app_kit::NSEvent) {
                // A click Switchify made itself is meant for the window
                // behind the panel. The panel hides for it, and one that
                // still arrives here chooses nothing.
                let own = event.CGEvent().is_some_and(|event| {
                    crate::input::own_input(objc2_core_graphics::CGEvent::integer_value_field(
                        Some(&event),
                        objc2_core_graphics::CGEventField::EventSourceUserData,
                    ))
                });
                if own {
                    crate::panel_clicks::cancelled();
                    return;
                }
                match self.screen_point(event) {
                    Some(at) => crate::panel_clicks::pressed(at),
                    None => crate::panel_clicks::cancelled(),
                }
            }
            #[unsafe(method(mouseUp:))]
            fn mouse_up(&self, event: &objc2_app_kit::NSEvent) {
                // The release comes here wherever the pointer went after the
                // press. One that ended off the tile it began on, or off the
                // panel, chooses nothing.
                match self.screen_point(event) {
                    Some(at) => crate::panel_clicks::released(at),
                    None => crate::panel_clicks::cancelled(),
                }
            }
            #[unsafe(method(acceptsFirstMouse:))]
            fn accepts_first_mouse(&self, _event: Option<&objc2_app_kit::NSEvent>) -> bool {
                true
            }
            /// The view takes every click as a whole.
            #[unsafe(method_id(hitTest:))]
            fn hit_test(&self, point: NSPoint) -> Option<Retained<objc2_app_kit::NSView>> {
                use objc2::Message;
                let frame = self.frame();
                let inside = point.x >= frame.origin.x
                    && point.x < frame.origin.x + frame.size.width
                    && point.y >= frame.origin.y
                    && point.y < frame.origin.y + frame.size.height;
                inside.then(|| Retained::into_super(self.retain()))
            }
        }
    );
    impl HitAreaView {
        /// Where a mouse event for this view happened, in the scan engine's
        /// screen coordinates, which run down from the top of the primary
        /// display. AppKit's run up from its bottom.
        fn screen_point(&self, event: &objc2_app_kit::NSEvent) -> Option<(f64, f64)> {
            let window = self.window()?.frame();
            let at = event.locationInWindow();
            let primary = NSScreen::screens(self.mtm()).firstObject()?.frame();
            let top = primary.origin.y + primary.size.height;
            Some((window.origin.x + at.x, top - (window.origin.y + at.y)))
        }
        fn new(mtm: MainThreadMarker) -> Retained<Self> {
            use objc2::MainThreadOnly;
            let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1.0, 1.0));
            // SAFETY: HitAreaView is an NSView subclass, so `initWithFrame:`
            // takes an NSRect and returns the initialised view; `mtm` proves
            // this runs on the main thread, as AppKit views require.
            unsafe { objc2::msg_send![Self::alloc(mtm), initWithFrame: frame] }
        }
    }
    /// An image and a centred label for one tile, added to `parent` behind
    /// whatever is added after it.
    fn tile_view(mtm: MainThreadMarker, parent: &objc2_app_kit::NSView) -> TileView {
        use objc2_app_kit::{NSImageView, NSTextAlignment, NSTextField, NSView};
        use objc2_foundation::NSString;
        let zero = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1.0, 1.0));
        let container = NSView::initWithFrame(NSView::alloc(mtm), zero);
        let image = NSImageView::initWithFrame(NSImageView::alloc(mtm), zero);
        let label = NSTextField::wrappingLabelWithString(&NSString::from_str(""), mtm);
        label.setTextColor(Some(&NSColor::whiteColor()));
        label.setAlignment(NSTextAlignment::Center);
        container.addSubview(&image);
        container.addSubview(&label);
        parent.addSubview(&container);
        TileView {
            container,
            image,
            label,
            shown: None,
        }
    }
    impl TilePanel {
        pub fn new() -> Result<Self, String> {
            use objc2_app_kit::NSView;
            let mtm =
                MainThreadMarker::new().ok_or("Scan tiles require the AppKit main thread.")?;
            let panel = crate::overlay::platform::make_panel(mtm);
            let content = NSView::initWithFrame(
                NSView::alloc(mtm),
                NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1.0, 1.0)),
            );
            content.setWantsLayer(true);
            panel.setContentView(Some(&content));
            Ok(Self {
                panel,
                content,
                views: vec![],
                hit_area: None,
            })
        }
        /// Positions the panel that takes clicks over the tile panel, at
        /// `area`'s place on screen, or takes it away when there is none.
        fn update_hit_area(
            &mut self,
            mtm: MainThreadMarker,
            area: Option<Rect>,
            top: f64,
        ) -> Result<(), String> {
            let Some(area) = area else {
                if let Some(panel) = &self.hit_area {
                    panel.orderOut(None);
                    crate::panel_clicks::cancelled();
                }
                return Ok(());
            };
            let panel = self.hit_area.get_or_insert_with(|| {
                let panel = crate::overlay::platform::make_panel(mtm);
                panel.setIgnoresMouseEvents(false);
                let content = HitAreaView::new(mtm);
                content.setWantsLayer(true);
                panel.setContentView(Some(&content));
                // Draw every tile in the tile panel so the whole panel fades
                // once. Only this nearly clear hit target receives clicks.
                panel.setBackgroundColor(Some(&NSColor::colorWithSRGBRed_green_blue_alpha(
                    0.0,
                    0.0,
                    0.0,
                    1.0 / 255.0,
                )));
                panel
            });
            let frame = Rect {
                x: 0.0,
                y: 0.0,
                width: area.width.round().max(1.0),
                height: area.height.round().max(1.0),
            };
            panel.setFrame_display(
                NSRect::new(
                    NSPoint::new(area.x.round(), top - area.y.round() - frame.height),
                    NSSize::new(frame.width, frame.height),
                ),
                panel.isVisible(),
            );
            // As for the tile panel: a hit area not yet shown is drawn before
            // it appears, so its first frame is never blank.
            if !panel.isVisible() {
                panel.displayIfNeeded();
            }
            Ok(())
        }
        pub fn present(
            &mut self,
            tiles: &[crate::scanning::FrameTile],
            opacity: u8,
            clicks: crate::scanning::ClickArea,
        ) -> Result<(), String> {
            use objc2_quartz_core::CATransaction;
            let mtm =
                MainThreadMarker::new().ok_or("Scan tiles require the AppKit main thread.")?;
            let rects: Vec<Rect> = tiles.iter().map(|tile| tile.paint_rect()).collect();
            let Some((bounds, frames)) = super::tile_panel_layout(&rects) else {
                self.hide();
                return Ok(());
            };
            let screens = NSScreen::screens(mtm);
            let primary = screens
                .firstObject()
                .ok_or("No scanning display is available.")?;
            let top = primary.frame().origin.y + primary.frame().size.height;
            CATransaction::begin();
            CATransaction::setDisableActions(true);
            let result = self
                .update_views(mtm, tiles, &frames)
                .and_then(|()| self.update_hit_area(mtm, clicks.rect(tiles), top));
            if result.is_ok() {
                self.panel.setAlphaValue(f64::from(opacity) / 100.0);
                let visible = self.panel.isVisible();
                // The views are already in place, so a visible panel redraws
                // at its new size in the same pass instead of stretching.
                self.panel.setFrame_display(
                    NSRect::new(
                        NSPoint::new(bounds.x, top - bounds.y - bounds.height),
                        NSSize::new(bounds.width, bounds.height),
                    ),
                    visible,
                );
                if !visible {
                    self.panel.displayIfNeeded();
                }
            }
            CATransaction::commit();
            if let Err(error) = result {
                self.hide();
                return Err(error);
            }
            // Push the committed views out before the panel appears, so a
            // reopened panel never shows its previous frame.
            CATransaction::flush();
            self.panel.orderFrontRegardless();
            // The hit area is ordered after the tiles so it is in front of them.
            if let Some(hit_area) = self
                .hit_area
                .as_ref()
                .filter(|_| clicks.rect(tiles).is_some())
            {
                hit_area.orderFrontRegardless();
            }
            Ok(())
        }
        fn update_views(
            &mut self,
            mtm: MainThreadMarker,
            tiles: &[crate::scanning::FrameTile],
            frames: &[Rect],
        ) -> Result<(), String> {
            // Views draw in the order they were added, so the panel
            // background, which comes first, stays behind its keys.
            while self.views.len() < tiles.len() {
                let view = tile_view(mtm, &self.content);
                self.views.push(view);
            }
            for (index, view) in self.views.iter_mut().enumerate() {
                match tiles.get(index).zip(frames.get(index)) {
                    Some((tile, frame)) => {
                        view.container.setFrame(NSRect::new(
                            NSPoint::new(frame.x, frame.y),
                            NSSize::new(frame.width, frame.height),
                        ));
                        view.container.setHidden(false);
                        if view.shown.as_ref() != Some(tile) {
                            // Forget the old tile first, so a failed update is
                            // drawn again next time rather than skipped.
                            view.shown = None;
                            show_tile(view, tile, frame)?;
                            view.shown = Some(tile.clone());
                        }
                    }
                    None => view.container.setHidden(true),
                }
            }
            Ok(())
        }
        pub fn hide(&mut self) {
            self.panel.orderOut(None);
            if let Some(hit_area) = &self.hit_area {
                hit_area.orderOut(None);
                crate::panel_clicks::cancelled();
            }
        }
    }
    fn show_tile(
        view: &TileView,
        tile: &crate::scanning::FrameTile,
        frame: &Rect,
    ) -> Result<(), String> {
        let mut pixels = crate::scan_tile::bitmap(tile)?;
        if tile.is_panel_background() {
            view.label.setHidden(true);
        } else {
            show_tile_label(view, tile, frame, &mut pixels)?;
        }
        let image = crate::overlay::platform::image_from_rgba_rect(
            pixels.data(),
            pixels.width() as usize,
            pixels.height() as usize,
            frame.width,
            frame.height,
        )?;
        let bounds = NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(frame.width, frame.height),
        );
        view.image.setFrame(bounds);
        view.image.setImage(Some(&image));
        Ok(())
    }

    fn show_tile_label(
        view: &TileView,
        tile: &crate::scanning::FrameTile,
        frame: &Rect,
        pixels: &mut tiny_skia::Pixmap,
    ) -> Result<(), String> {
        use objc2_app_kit::NSFont;
        use objc2_foundation::NSString;
        let label = &view.label;
        set_label_color(label, crate::scan_tile::text_rgb(tile));
        let font_size = crate::scan_tile::keyboard_font_size(tile) * tile.scale;
        label.setFont(Some(&NSFont::boldSystemFontOfSize(font_size)));
        let padding = 8.0 * tile.scale;
        let label_left = tile.rect.x.round() - tile.paint_rect().x.round();
        let width = ((tile.rect.x + tile.rect.width).round() - tile.rect.x.round() - padding * 2.0)
            .max(1.0);
        let cell = label.cell().ok_or("Keyboard label is unavailable.")?;
        // A long word shrinks the label, down to a floor, so it fits the key;
        // a word still too wide is split with a hyphen instead of breaking
        // wherever the line runs out. Words are measured unwrapped with the
        // font that draws them.
        let measure = |text: &str| {
            label.setStringValue(&NSString::from_str(text));
            cell.cellSizeForBounds(NSRect::new(
                NSPoint::new(0.0, 0.0),
                NSSize::new(f64::MAX, f64::MAX),
            ))
            .width
        };
        let hyphen = measure(crate::scan_tile::HYPHEN);
        let widest = tile
            .text
            .split_whitespace()
            .map(measure)
            .fold(0.0, f64::max);
        let shrink = crate::scan_tile::label_shrink(widest, hyphen, width);
        if shrink < 1.0 {
            label.setFont(Some(&NSFont::boldSystemFontOfSize(font_size * shrink)));
        }
        let text = crate::scan_tile::break_long_words(&tile.text, width, measure);
        label.setStringValue(&NSString::from_str(&text));
        let measured = cell.cellSizeForBounds(NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(width, f64::MAX),
        ));
        let height = measured.height.min(frame.height);
        let reserved = crate::scan_tile::draw_icon(pixels, tile, height);
        label.setFrame(NSRect::new(
            NSPoint::new(
                label_left + padding,
                (frame.height - reserved - height) / 2.0,
            ),
            NSSize::new(width, height),
        ));
        label.setHidden(false);
        Ok(())
    }
}
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
mod platform {
    use super::*;
    pub struct Host;
    impl Host {
        pub fn new() -> Result<Self, String> {
            Err("Point scan is supported on Windows and macOS.".into())
        }
        pub fn render(&mut self, _: &[crate::scanning::PaintedRect]) -> Result<(), String> {
            Err("Point scan is unavailable.".into())
        }
        pub fn text_panel(
            &mut self,
            _: &str,
            _: Rect,
            _: f64,
            _: Option<Rect>,
            _: crate::scan_tile::HudStyle,
        ) -> Result<(), String> {
            Err("Scanning is unavailable.".into())
        }
        pub fn countdown(&mut self, _: &crate::scanning::Countdown) -> Result<(), String> {
            Err("Scanning is unavailable.".into())
        }
        pub fn picture(
            &mut self,
            _: Rect,
            _: impl FnOnce(f64) -> Result<tiny_skia::Pixmap, String>,
        ) -> Result<(), String> {
            Err("Scanning is unavailable.".into())
        }
        pub fn raise(&self) {}
        pub fn tile(
            &mut self,
            _: &crate::scanning::FrameTile,
            _: crate::scanning::ClickArea,
        ) -> Result<(), String> {
            Err("Scanning is unavailable.".into())
        }
        pub fn hide(&mut self) {}
    }
}
#[cfg(target_os = "windows")]
pub use platform::present_translucent;
pub use platform::Host;
#[cfg(target_os = "macos")]
pub use platform::TilePanel;

pub fn modifiers_released() -> bool {
    #[cfg(target_os = "windows")]
    {
        // SAFETY: GetAsyncKeyState takes a virtual-key code (Shift, Control,
        // Alt and both Windows keys) and passes no pointers.
        [0x10, 0x11, 0x12, 0x5B, 0x5C].iter().all(|key| unsafe {
            windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(*key) >= 0
        })
    }
    #[cfg(target_os = "macos")]
    {
        use objc2_app_kit::{NSEvent, NSEventModifierFlags as Flags};
        !NSEvent::modifierFlags_class()
            .intersects(Flags::Shift | Flags::Control | Flags::Option | Flags::Command)
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        false
    }
}

/// Opaque foreground identity; never emitted or persisted.
pub fn foreground() -> Result<usize, String> {
    #[cfg(target_os = "windows")]
    {
        // SAFETY: GetForegroundWindow takes no arguments; a null result is
        // handled below.
        let hwnd = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
        if hwnd.0.is_null() {
            Err("No foreground window is available.".into())
        } else {
            Ok(hwnd.0 as usize)
        }
    }
    #[cfg(target_os = "macos")]
    {
        objc2_app_kit::NSWorkspace::sharedWorkspace()
            .frontmostApplication()
            .map(|app| app.processIdentifier() as usize)
            .ok_or("No foreground application is available.".into())
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        Err("Local scanning is unavailable.".into())
    }
}

#[cfg(target_os = "macos")]
pub fn close_foreground_window() -> Result<(), String> {
    use core_foundation::{
        base::{CFType, CFTypeRef, TCFType},
        string::{CFString, CFStringRef},
    };
    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn AXUIElementCreateApplication(pid: i32) -> CFTypeRef;
        fn AXUIElementCopyAttributeValue(
            element: CFTypeRef,
            attribute: CFStringRef,
            value: *mut CFTypeRef,
        ) -> i32;
        fn AXUIElementPerformAction(element: CFTypeRef, action: CFStringRef) -> i32;
    }
    fn attribute(element: &CFType, name: &str) -> Result<CFType, String> {
        let name = CFString::new(name);
        let mut value = std::ptr::null();
        // SAFETY: `element` and `name` are live CF objects borrowed for the
        // call, and `value` is a local out-pointer the call may fill.
        let result = unsafe {
            AXUIElementCopyAttributeValue(
                element.as_CFTypeRef(),
                name.as_concrete_TypeRef(),
                &mut value,
            )
        };
        if result != 0 || value.is_null() {
            return Err("The foreground window's close button is unavailable.".into());
        }
        // SAFETY: the call succeeded and `value` is non-null, and a Copy
        // function returns a +1 reference, which this wrapper takes over and
        // releases once.
        Ok(unsafe { CFType::wrap_under_create_rule(value) })
    }
    // SAFETY: AXUIElementCreateApplication takes a process id by value; on
    // macOS `foreground` returns the frontmost app's pid, so the cast is
    // lossless.
    let application = unsafe { AXUIElementCreateApplication(foreground()? as i32) };
    if application.is_null() {
        return Err("No foreground application is available.".into());
    }
    // SAFETY: `application` is non-null and came from a Create function, so
    // it is a +1 reference that this wrapper takes over and releases once.
    let application = unsafe { CFType::wrap_under_create_rule(application) };
    let window = attribute(&application, "AXFocusedWindow")?;
    let button = attribute(&window, "AXCloseButton")?;
    let action = CFString::new("AXPress");
    // SAFETY: `button` and `action` are live CF objects borrowed for the call.
    if unsafe { AXUIElementPerformAction(button.as_CFTypeRef(), action.as_concrete_TypeRef()) } != 0
    {
        return Err("The foreground window could not be closed.".into());
    }
    Ok(())
}

impl Host {
    pub fn label(
        &mut self,
        label: &crate::scanning::FrameLabel,
        style: crate::scan_tile::HudStyle,
    ) -> Result<(), String> {
        self.text_panel(
            &label.text,
            label.rect,
            label.hud.as_ref().map_or(label.scale, |hud| hud.scale),
            label.hud.as_ref().map(|hud| hud.screen),
            style,
        )
    }
}

/// The frame of one window holding every tile, and each tile's frame inside
/// it measured up from the window's bottom-left corner, as AppKit lays out
/// views. Tile rects use the scan engine's top-left display coordinates.
/// Edges snap to whole points, as separate tile windows did, so keys at
/// fractional positions stay sharp.
#[cfg(any(target_os = "macos", test))]
fn tile_panel_layout(tiles: &[Rect]) -> Option<(Rect, Vec<Rect>)> {
    let edges: Vec<_> = tiles
        .iter()
        .map(|tile| {
            let (left, top) = (tile.x.round(), tile.y.round());
            // A tile never snaps away to nothing, which would hide the panel.
            (
                left,
                top,
                (tile.x + tile.width).round().max(left + 1.0),
                (tile.y + tile.height).round().max(top + 1.0),
            )
        })
        .collect();
    let &(mut left, mut top, mut right, mut bottom) = edges.first()?;
    for &(l, t, r, b) in &edges[1..] {
        left = left.min(l);
        top = top.min(t);
        right = right.max(r);
        bottom = bottom.max(b);
    }
    let frames = edges
        .iter()
        .map(|&(l, t, r, b)| Rect {
            x: l - left,
            y: bottom - b,
            width: r - l,
            height: b - t,
        })
        .collect();
    Some((
        Rect {
            x: left,
            y: top,
            width: right - left,
            height: bottom - top,
        },
        frames,
    ))
}

pub(crate) fn hud_rect(requested: Rect, screen: Rect, text_height: f64, scale: f64) -> Rect {
    let width = requested.width.min(screen.width).max(1.0);
    let height = requested
        .height
        .max(text_height + 2.0 * crate::scan_tile::HUD_PADDING * scale)
        .min(screen.height)
        .max(1.0);
    Rect {
        x: requested.x.clamp(screen.x, screen.x + screen.width - width),
        y: requested
            .y
            .clamp(screen.y, screen.y + screen.height - height),
        width,
        height,
    }
}

#[cfg(test)]
mod tile_panel_tests {
    use super::*;

    fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn no_tiles_have_no_panel() {
        assert!(tile_panel_layout(&[]).is_none());
    }

    #[test]
    fn panel_covers_every_tile_and_flips_them_into_view_coordinates() {
        let background = rect(100.0, 600.0, 400.0, 200.0);
        let top_left_key = rect(110.0, 610.0, 50.0, 40.0);
        let bottom_right_key = rect(440.0, 750.0, 50.0, 40.0);
        let (bounds, frames) =
            tile_panel_layout(&[background, top_left_key, bottom_right_key]).unwrap();
        assert_eq!(bounds, background);
        assert_eq!(frames[0], rect(0.0, 0.0, 400.0, 200.0));
        // The key nearest the top of the screen sits nearest the top of the view.
        assert_eq!(frames[1], rect(10.0, 150.0, 50.0, 40.0));
        assert_eq!(frames[2], rect(340.0, 10.0, 50.0, 40.0));
    }

    #[test]
    fn panel_grows_to_tiles_outside_the_first_and_on_negative_displays() {
        let (bounds, frames) = tile_panel_layout(&[
            rect(-300.0, -100.0, 100.0, 50.0),
            rect(-350.0, -120.0, 20.0, 10.0),
            rect(-210.0, -60.0, 30.0, 20.0),
        ])
        .unwrap();
        assert_eq!(bounds, rect(-350.0, -120.0, 170.0, 80.0));
        assert_eq!(frames[0], rect(50.0, 10.0, 100.0, 50.0));
        assert_eq!(frames[1], rect(0.0, 70.0, 20.0, 10.0));
        assert_eq!(frames[2], rect(140.0, 0.0, 30.0, 20.0));
    }

    #[test]
    fn fractional_tiles_snap_to_whole_points_without_gaps() {
        let (bounds, frames) = tile_panel_layout(&[
            rect(10.4, 20.6, 100.0, 50.0),
            rect(12.3, 22.5, 33.3, 20.0),
            rect(45.6, 22.5, 33.3, 20.0),
        ])
        .unwrap();
        assert_eq!(bounds, rect(10.0, 21.0, 100.0, 50.0));
        assert_eq!(frames[0], rect(0.0, 0.0, 100.0, 50.0));
        assert_eq!(frames[1], rect(2.0, 28.0, 34.0, 20.0));
        // Neighbouring keys share an edge, so no seam opens between them.
        assert_eq!(frames[2], rect(36.0, 28.0, 33.0, 20.0));
    }

    #[test]
    fn a_sub_point_tile_keeps_one_point() {
        let (_, frames) = tile_panel_layout(&[rect(10.1, 10.1, 0.3, 0.3)]).unwrap();
        assert_eq!(frames[0], rect(0.0, 0.0, 1.0, 1.0));
    }
}

#[cfg(test)]
mod hud_tests {
    use super::*;

    #[test]
    fn wrapped_hud_grows_and_stays_inside_scaled_negative_displays() {
        for scale in [1.0, 2.0] {
            let screen = Rect {
                x: -640.0 * scale,
                y: -200.0 * scale,
                width: 640.0 * scale,
                height: 480.0 * scale,
            };
            let requested = Rect {
                x: screen.x + 20.0 * scale,
                y: screen.y + 420.0 * scale,
                width: 360.0 * scale,
                height: 64.0 * scale,
            };
            let rect = hud_rect(requested, screen, 120.0 * scale, scale);
            assert_eq!(rect.width, requested.width);
            assert_eq!(rect.x, requested.x);
            assert_eq!(rect.height, 144.0 * scale);
            assert_eq!(rect.y + rect.height, screen.y + screen.height);
            assert_eq!(
                hud_rect(requested, screen, 20.0 * scale, scale).height,
                requested.height
            );
        }
    }

    #[test]
    fn tiny_display_bounds_cap_long_hud_and_preserve_visible_geometry() {
        let screen = Rect {
            x: 100.0,
            y: -50.0,
            width: 160.0,
            height: 100.0,
        };
        let requested = Rect {
            x: 110.0,
            y: -30.0,
            width: 720.0,
            height: 64.0,
        };
        assert_eq!(hud_rect(requested, screen, 400.0, 1.0), screen);
    }
}
