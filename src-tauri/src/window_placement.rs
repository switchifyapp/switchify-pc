//! Places the window in front: snaps it to part of its display's work area,
//! centres it, or moves it to the next display. The geometry is plain and
//! tested; the adapters below read and move the real window.

/// A rectangle in the desktop's coordinates: physical pixels on Windows,
/// points from the top-left of the main display on macOS.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Frame {
    fn right(self) -> f64 {
        self.x + self.width
    }
    fn bottom(self) -> f64 {
        self.y + self.height
    }
    fn overlap(self, other: Self) -> f64 {
        let width = self.right().min(other.right()) - self.x.max(other.x);
        let height = self.bottom().min(other.bottom()) - self.y.max(other.y);
        width.max(0.0) * height.max(0.0)
    }
    fn center(self) -> (f64, f64) {
        (self.x + self.width / 2.0, self.y + self.height / 2.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    Left,
    Right,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    Center,
    NextDisplay,
}

/// Where the window goes on `work`, the work area of the display it is on.
/// Halves and quarters split the work area exactly, so two windows snapped
/// side by side meet without a gap or an overlap. Centre keeps the window's
/// size, shrunk to fit.
pub fn snapped(placement: Placement, work: Frame, window: Frame) -> Frame {
    let left = (work.width / 2.0).floor();
    let top = (work.height / 2.0).floor();
    let (x, width) = match placement {
        Placement::Left | Placement::TopLeft | Placement::BottomLeft => (work.x, left),
        Placement::Right | Placement::TopRight | Placement::BottomRight => {
            (work.x + left, work.width - left)
        }
        Placement::Top | Placement::Bottom => (work.x, work.width),
        Placement::Center | Placement::NextDisplay => return centered(work, window),
    };
    let (y, height) = match placement {
        Placement::Top | Placement::TopLeft | Placement::TopRight => (work.y, top),
        Placement::Bottom | Placement::BottomLeft | Placement::BottomRight => {
            (work.y + top, work.height - top)
        }
        _ => (work.y, work.height),
    };
    Frame {
        x,
        y,
        width,
        height,
    }
}

fn centered(work: Frame, window: Frame) -> Frame {
    let width = window.width.min(work.width);
    let height = window.height.min(work.height);
    Frame {
        x: (work.x + (work.width - width) / 2.0).round(),
        y: (work.y + (work.height - height) / 2.0).round(),
        width,
        height,
    }
}

/// The window moved from the `from` work area to `to`, keeping its place and
/// size as a share of the screen, so a window on the left half of one display
/// lands on the left half of the next.
pub fn moved(window: Frame, from: Frame, to: Frame) -> Frame {
    let sx = to.width / from.width.max(1.0);
    let sy = to.height / from.height.max(1.0);
    let width = (window.width * sx).round().clamp(1.0, to.width);
    let height = (window.height * sy).round().clamp(1.0, to.height);
    let x = (to.x + (window.x - from.x) * sx).round();
    let y = (to.y + (window.y - from.y) * sy).round();
    Frame {
        x: x.clamp(to.x, to.right() - width),
        y: y.clamp(to.y, to.bottom() - height),
        width,
        height,
    }
}

/// The display a window is on: the one it overlaps most, or else the one
/// whose centre is nearest.
pub fn display_of(window: Frame, displays: &[Frame]) -> Option<usize> {
    let (cx, cy) = window.center();
    let distance = |display: &Frame| {
        let (x, y) = display.center();
        (x - cx).powi(2) + (y - cy).powi(2)
    };
    (0..displays.len()).max_by(|&a, &b| {
        let (da, db) = (&displays[a], &displays[b]);
        window
            .overlap(*da)
            .total_cmp(&window.overlap(*db))
            .then_with(|| distance(db).total_cmp(&distance(da)))
            .then(b.cmp(&a))
    })
}

/// Where the window should go, given its frame and every display's work area.
/// Next display goes left to right, then top to bottom, the order the
/// Displays menu uses, whatever order the system lists them in.
pub fn target(placement: Placement, window: Frame, displays: &[Frame]) -> Result<Frame, String> {
    let mut displays = displays.to_vec();
    displays.sort_by(|a, b| {
        (a.x, a.y, a.width, a.height)
            .partial_cmp(&(b.x, b.y, b.width, b.height))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let current = display_of(window, &displays).ok_or("No display was found.")?;
    let work = displays[current];
    if placement != Placement::NextDisplay {
        return Ok(snapped(placement, work, window));
    }
    if displays.len() < 2 {
        return Err("There is only one display.".into());
    }
    Ok(moved(
        window,
        work,
        displays[(current + 1) % displays.len()],
    ))
}

/// Places the window in front.
pub fn place(placement: Placement) -> Result<(), String> {
    platform::place(placement)
}

#[cfg(target_os = "windows")]
mod platform {
    use super::{target, Frame, Placement};
    use windows_sys::Win32::{
        Foundation::{GetLastError, ERROR_TIMEOUT, HWND, LPARAM, RECT},
        Graphics::{
            Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS},
            Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO},
        },
        UI::WindowsAndMessaging::*,
    };

    const UNMOVABLE: &str = "This window can't be moved.";
    const NOT_RESPONDING: &str = "The window in front isn't responding.";

    /// Whether the window's app answers within a second. Windows only calls
    /// an app hung after five, and moving a window waits for its app on the
    /// thread that scans.
    fn responding(window: HWND) -> bool {
        // SAFETY: IsHungAppWindow only reads by handle; Windows validates
        // HWNDs, so a window closed meanwhile just fails the call.
        if unsafe { IsHungAppWindow(window) } != 0 {
            return false;
        }
        let mut reply = 0;
        // SAFETY: WM_NULL carries no pointer parameters, and `reply` is a
        // live local the call may write its result into. A stale `window`
        // makes the call fail rather than misbehave.
        let answered = unsafe {
            SendMessageTimeoutW(window, WM_NULL, 0, 0, SMTO_ABORTIFHUNG, 1000, &mut reply)
        };
        // Any other failure, such as a window Windows keeps Switchify PC
        // from messaging, is left to the move to report.
        // SAFETY: GetLastError takes no arguments and reads this thread's
        // error from the call just above.
        answered != 0 || unsafe { GetLastError() } != ERROR_TIMEOUT
    }

    fn frame(rect: RECT) -> Frame {
        Frame {
            x: rect.left.into(),
            y: rect.top.into(),
            width: (rect.right - rect.left).into(),
            height: (rect.bottom - rect.top).into(),
        }
    }

    unsafe extern "system" fn collect(
        monitor: HMONITOR,
        _: HDC,
        _: *mut RECT,
        data: LPARAM,
    ) -> windows_sys::core::BOOL {
        // SAFETY: `work_areas` is the only caller of EnumDisplayMonitors with
        // this callback and passes `&mut works` as `data`. The enumeration
        // is synchronous, so the Vec outlives every callback and nothing
        // else borrows it meanwhile.
        let works = unsafe { &mut *(data as *mut Vec<Frame>) };
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            // SAFETY: MONITORINFO is plain integers and RECTs, for which
            // all-zero bytes are a valid value.
            ..unsafe { std::mem::zeroed() }
        };
        // SAFETY: `monitor` is the handle Windows passed to this callback,
        // and `info` is a live local whose cbSize is set to its size.
        if unsafe { GetMonitorInfoW(monitor, &mut info) } != 0 {
            works.push(frame(info.rcWork));
        }
        1
    }

    fn work_areas() -> Vec<Frame> {
        let mut works = Vec::<Frame>::new();
        // SAFETY: null HDC and clip rectangle enumerate every monitor.
        // `collect` casts `data` back to the `Vec<Frame>` passed here, which
        // stays borrowed until this synchronous enumeration returns.
        unsafe {
            EnumDisplayMonitors(
                std::ptr::null_mut(),
                std::ptr::null(),
                Some(collect),
                &mut works as *mut _ as LPARAM,
            );
        }
        works
    }

    /// The window's outer rectangle and the part of it that is drawn. They
    /// differ by the invisible resize border Windows 10 and 11 add.
    fn bounds(window: HWND) -> Result<(RECT, RECT), String> {
        // SAFETY: RECT is four integers, so all-zero bytes are valid.
        let mut outer: RECT = unsafe { std::mem::zeroed() };
        // SAFETY: `outer` is a live local RECT for the call to fill; a stale
        // `window` makes the call fail, which is checked.
        if unsafe { GetWindowRect(window, &mut outer) } == 0 {
            return Err(UNMOVABLE.into());
        }
        let mut visible = outer;
        // SAFETY: DWMWA_EXTENDED_FRAME_BOUNDS writes a RECT, and the buffer is
        // `visible`, a live local RECT whose exact size is passed.
        let read = unsafe {
            DwmGetWindowAttribute(
                window,
                DWMWA_EXTENDED_FRAME_BOUNDS as u32,
                &mut visible as *mut _ as *mut _,
                std::mem::size_of::<RECT>() as u32,
            )
        };
        if read != 0 {
            visible = outer;
        }
        Ok((outer, visible))
    }

    fn movable(window: HWND) -> bool {
        // SAFETY: GetShellWindow takes no arguments.
        if window.is_null() || window == unsafe { GetShellWindow() } {
            return false;
        }
        let mut class = [0u16; 32];
        // SAFETY: the buffer is the live local `class` and its true length in
        // UTF-16 units is passed, so the call cannot write past it; the
        // returned length never exceeds that, and 0 on failure is clamped.
        let length = unsafe { GetClassNameW(window, class.as_mut_ptr(), class.len() as i32) };
        let class = String::from_utf16_lossy(&class[..length.max(0) as usize]);
        // SAFETY: reads a window long by handle; no pointers are passed.
        let style = unsafe { GetWindowLongW(window, GWL_STYLE) } as u32;
        !matches!(
            class.as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        ) && style & WS_CHILD == 0
    }

    /// Sets the window so its drawn part fills `goal`, growing it by the
    /// invisible border measured now.
    fn apply(window: HWND, goal: Frame) -> Result<(), String> {
        let (outer, visible) = bounds(window)?;
        let x = goal.x as i32 - (visible.left - outer.left);
        let y = goal.y as i32 - (visible.top - outer.top);
        let width = goal.width as i32 + (visible.left - outer.left) + (outer.right - visible.right);
        let height =
            goal.height as i32 + (visible.top - outer.top) + (outer.bottom - visible.bottom);
        let flags = SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE;
        // SAFETY: SWP_NOZORDER makes the null insert-after handle unused, no
        // pointers are passed, and a stale `window` only fails the call.
        if unsafe { SetWindowPos(window, std::ptr::null_mut(), x, y, width, height, flags) } == 0 {
            // For example, a window that runs as administrator when this copy
            // of Switchify PC lacks UI Access.
            return Err(UNMOVABLE.into());
        }
        Ok(())
    }

    pub fn place(placement: Placement) -> Result<(), String> {
        // SAFETY: GetForegroundWindow takes no arguments; null is handled.
        let window = unsafe { GetForegroundWindow() };
        if window.is_null() {
            return Err("No window is in front.".into());
        }
        if !movable(window) {
            return Err(UNMOVABLE.into());
        }
        // SAFETY: queries a window by handle; no pointers are passed.
        if unsafe { IsIconic(window) } != 0 {
            return Err("The window in front is minimised.".into());
        }
        if !responding(window) {
            return Err(NOT_RESPONDING.into());
        }
        let works = work_areas();
        // Checked before anything changes, so a refusal leaves the window as it was.
        let (_, visible) = bounds(window)?;
        target(placement, frame(visible), &works)?;
        // A maximised window ignores a new size until it is restored.
        // SAFETY: queries a window by handle; no pointers are passed.
        let zoomed = unsafe { IsZoomed(window) } != 0;
        if zoomed {
            // SAFETY: changes show state by handle; no pointers are passed,
            // and a stale `window` only fails the call.
            unsafe { ShowWindow(window, SW_RESTORE) };
        }
        let result = bounds(window)
            .and_then(|(_, visible)| target(placement, frame(visible), &works))
            .and_then(|goal| {
                apply(window, goal)?;
                // A window that crosses to a display with another scale resizes
                // itself on arrival, and its invisible border changes with the
                // scale; setting the frame again, measured afresh, keeps the
                // one chosen.
                if placement == Placement::NextDisplay {
                    apply(window, goal)?;
                }
                Ok(())
            });
        if result.is_err() && zoomed {
            // SAFETY: changes show state by handle; no pointers are passed,
            // and a stale `window` only fails the call.
            unsafe { ShowWindow(window, SW_MAXIMIZE) };
        }
        result
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::{target, Frame, Placement};
    use core_foundation::{
        base::{CFType, CFTypeRef, TCFType},
        boolean::CFBoolean,
        string::{CFString, CFStringRef},
    };
    use core_graphics::geometry::{CGPoint, CGSize};

    const UNMOVABLE: &str = "This window can't be moved.";
    const NOT_RESPONDING: &str = "The window in front isn't responding.";
    /// `kAXErrorCannotComplete`: among other things, the app did not answer in time.
    const CANNOT_COMPLETE: i32 = -25204;
    /// `kAXErrorNoValue`.
    const NO_VALUE: i32 = -25212;
    /// A plain-data type an `AXValue` holds, with the AXValueType constant
    /// that names it, so `read` and `write` cannot pair a type with the wrong
    /// kind.
    ///
    /// # Safety
    ///
    /// All-zero bytes must be a valid `Self`, and `KIND` must be the
    /// AXValueType whose data has exactly the layout of `Self`.
    unsafe trait AxValue: Copy {
        const KIND: u32;
    }
    // SAFETY: CGPoint is two f64s, valid when zeroed, and
    // kAXValueCGPointType holds exactly a CGPoint.
    unsafe impl AxValue for CGPoint {
        /// kAXValueCGPointType
        const KIND: u32 = 1;
    }
    // SAFETY: CGSize is two f64s, valid when zeroed, and kAXValueCGSizeType
    // holds exactly a CGSize.
    unsafe impl AxValue for CGSize {
        /// kAXValueCGSizeType
        const KIND: u32 = 2;
    }

    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn AXUIElementCreateApplication(pid: i32) -> CFTypeRef;
        fn AXUIElementCopyAttributeValue(
            element: CFTypeRef,
            attribute: CFStringRef,
            value: *mut CFTypeRef,
        ) -> i32;
        fn AXUIElementSetAttributeValue(
            element: CFTypeRef,
            attribute: CFStringRef,
            value: CFTypeRef,
        ) -> i32;
        fn AXUIElementSetMessagingTimeout(element: CFTypeRef, seconds: f32) -> i32;
        fn AXValueCreate(kind: u32, value: *const std::ffi::c_void) -> CFTypeRef;
        fn AXValueGetValue(value: CFTypeRef, kind: u32, out: *mut std::ffi::c_void) -> u8;
    }

    /// The failure to report for an Accessibility error.
    fn why(code: i32, otherwise: &str) -> String {
        let message = if code == CANNOT_COMPLETE {
            NOT_RESPONDING
        } else {
            otherwise
        };
        message.into()
    }

    fn copy(element: &CFType, name: &str) -> Result<CFType, i32> {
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
        if result != 0 {
            return Err(result);
        }
        if value.is_null() {
            return Err(NO_VALUE);
        }
        // SAFETY: the call succeeded and `value` is non-null, and a Copy
        // function returns a +1 reference, which this wrapper takes over and
        // releases once.
        Ok(unsafe { CFType::wrap_under_create_rule(value) })
    }

    /// Reads an `AXValue` holding a `CGPoint` or `CGSize`, both plain data.
    fn read<T: AxValue>(element: &CFType, name: &str) -> Result<T, String> {
        let value = copy(element, name).map_err(|code| why(code, UNMOVABLE))?;
        // SAFETY: the AxValue contract says all-zero bytes are a valid T.
        let mut out: T = unsafe { std::mem::zeroed() };
        // SAFETY: `value` is a live AXValue and, by the AxValue contract,
        // T::KIND names T's own AXValue type, so the call writes exactly one
        // T into `out`. AXValueGetValue fails without writing if the value
        // holds another type.
        let ok =
            unsafe { AXValueGetValue(value.as_CFTypeRef(), T::KIND, &mut out as *mut T as *mut _) };
        if ok == 0 {
            return Err(UNMOVABLE.into());
        }
        Ok(out)
    }

    fn write<T: AxValue>(element: &CFType, name: &str, value: &T) -> Result<(), String> {
        // SAFETY: by the AxValue contract, T::KIND names T's own AXValue type,
        // so AXValueCreate reads exactly one T from `value`, a live reference
        // it copies before returning.
        let value = unsafe { AXValueCreate(T::KIND, value as *const T as *const _) };
        if value.is_null() {
            return Err(UNMOVABLE.into());
        }
        // SAFETY: `value` is non-null and came from a Create function, so it
        // is a +1 reference that this wrapper takes over and releases once.
        let value = unsafe { CFType::wrap_under_create_rule(value) };
        let name = CFString::new(name);
        // SAFETY: `element`, `name` and `value` are live CF objects borrowed
        // for the call; the setter retains what it keeps.
        let result = unsafe {
            AXUIElementSetAttributeValue(
                element.as_CFTypeRef(),
                name.as_concrete_TypeRef(),
                value.as_CFTypeRef(),
            )
        };
        if result != 0 {
            return Err(why(result, UNMOVABLE));
        }
        Ok(())
    }

    /// Every screen's visible frame (without the menu bar and Dock), turned
    /// to the top-left coordinates Accessibility uses.
    fn work_areas() -> Result<Vec<Frame>, String> {
        use objc2::MainThreadMarker;
        use objc2_app_kit::NSScreen;
        let mtm = MainThreadMarker::new().ok_or("Moving a window requires the main thread.")?;
        let screens = NSScreen::screens(mtm);
        let primary = screens.firstObject().ok_or("No display was found.")?;
        let top = primary.frame().origin.y + primary.frame().size.height;
        Ok(screens
            .iter()
            .map(|screen| {
                let r = screen.visibleFrame();
                Frame {
                    x: r.origin.x,
                    y: top - r.origin.y - r.size.height,
                    width: r.size.width,
                    height: r.size.height,
                }
            })
            .collect())
    }

    pub fn place(placement: Placement) -> Result<(), String> {
        let pid = crate::scan_host::foreground()? as i32;
        // SAFETY: AXUIElementCreateApplication takes a process id by value;
        // a null result is handled below.
        let application = unsafe { AXUIElementCreateApplication(pid) };
        if application.is_null() {
            return Err("No window is in front.".into());
        }
        // SAFETY: `application` is non-null and came from a Create function,
        // so it is a +1 reference that this wrapper takes over and releases.
        let application = unsafe { CFType::wrap_under_create_rule(application) };
        // This runs on the thread that scans: a hung app gives up after a
        // second instead of the system's six.
        // SAFETY: `application` is a live AXUIElement borrowed for the call.
        unsafe { AXUIElementSetMessagingTimeout(application.as_CFTypeRef(), 1.0) };
        let window = match copy(&application, "AXFocusedWindow") {
            Ok(window) => window,
            Err(CANNOT_COMPLETE) => return Err(NOT_RESPONDING.into()),
            Err(_) => copy(&application, "AXMainWindow")
                .map_err(|code| why(code, "No window is in front."))?,
        };
        let full_screen = copy(&window, "AXFullScreen")
            .ok()
            .and_then(|value| value.downcast::<CFBoolean>())
            .is_some_and(bool::from);
        if full_screen {
            return Err("Leave full screen first.".into());
        }
        let position: CGPoint = read(&window, "AXPosition")?;
        let size: CGSize = read(&window, "AXSize")?;
        let window_frame = Frame {
            x: position.x,
            y: position.y,
            width: size.width,
            height: size.height,
        };
        let goal = target(placement, window_frame, &work_areas()?)?;
        let position = CGPoint::new(goal.x, goal.y);
        let size = CGSize::new(goal.width, goal.height);
        // Move, size, then move again: a window can't grow past the screen
        // edge it starts against, and some clamp their position to their size.
        write(&window, "AXPosition", &position)?;
        write(&window, "AXSize", &size)?;
        write(&window, "AXPosition", &position)
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
mod platform {
    pub fn place(_: super::Placement) -> Result<(), String> {
        Err("Moving windows is not supported on this platform.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(x: f64, y: f64, width: f64, height: f64) -> Frame {
        Frame {
            x,
            y,
            width,
            height,
        }
    }

    const WORK: Frame = Frame {
        x: 0.0,
        y: 0.0,
        width: 1921.0,
        height: 1041.0,
    };
    const WINDOW: Frame = Frame {
        x: 100.0,
        y: 80.0,
        width: 800.0,
        height: 600.0,
    };

    #[test]
    fn halves_and_quarters_split_the_work_area_without_gaps() {
        use Placement::*;
        let left = snapped(Left, WORK, WINDOW);
        let right = snapped(Right, WORK, WINDOW);
        assert_eq!(left, frame(0.0, 0.0, 960.0, 1041.0));
        assert_eq!(right, frame(960.0, 0.0, 961.0, 1041.0));
        assert_eq!(snapped(Top, WORK, WINDOW), frame(0.0, 0.0, 1921.0, 520.0));
        assert_eq!(
            snapped(Bottom, WORK, WINDOW),
            frame(0.0, 520.0, 1921.0, 521.0)
        );
        assert_eq!(
            snapped(TopLeft, WORK, WINDOW),
            frame(0.0, 0.0, 960.0, 520.0)
        );
        assert_eq!(
            snapped(BottomRight, WORK, WINDOW),
            frame(960.0, 520.0, 961.0, 521.0)
        );
        let quarters = [TopLeft, TopRight, BottomLeft, BottomRight]
            .map(|placement| snapped(placement, WORK, WINDOW));
        let area: f64 = quarters.iter().map(|q| q.width * q.height).sum();
        assert_eq!(area, WORK.width * WORK.height);
    }

    #[test]
    fn snapping_stays_on_the_work_area_of_a_display_left_of_or_above_the_main_one() {
        // A display to the left, with a taskbar along its top.
        let work = frame(-1280.0, 40.0, 1280.0, 984.0);
        assert_eq!(
            snapped(Placement::Right, work, WINDOW),
            frame(-640.0, 40.0, 640.0, 984.0)
        );
        assert_eq!(
            snapped(Placement::BottomLeft, work, WINDOW),
            frame(-1280.0, 532.0, 640.0, 492.0)
        );
    }

    #[test]
    fn centre_keeps_the_size_and_shrinks_a_window_too_big_to_fit() {
        assert_eq!(
            snapped(Placement::Center, WORK, WINDOW),
            frame(561.0, 221.0, 800.0, 600.0)
        );
        assert_eq!(
            snapped(Placement::Center, WORK, frame(-50.0, 0.0, 4000.0, 3000.0)),
            WORK
        );
    }

    #[test]
    fn a_window_belongs_to_the_display_it_overlaps_most() {
        let displays = [
            frame(0.0, 0.0, 1920.0, 1040.0),
            frame(1920.0, 0.0, 1280.0, 984.0),
        ];
        assert_eq!(display_of(WINDOW, &displays), Some(0));
        assert_eq!(
            display_of(frame(1800.0, 100.0, 800.0, 600.0), &displays),
            Some(1)
        );
        // Off every display: the nearest centre.
        assert_eq!(
            display_of(frame(4000.0, 100.0, 100.0, 100.0), &displays),
            Some(1)
        );
        assert_eq!(display_of(WINDOW, &[]), None);
    }

    #[test]
    fn next_display_keeps_the_window_share_of_the_screen_and_wraps() {
        let displays = [
            frame(0.0, 0.0, 2000.0, 1000.0),
            frame(2000.0, 0.0, 1000.0, 500.0),
        ];
        let left_half = frame(0.0, 0.0, 1000.0, 1000.0);
        assert_eq!(
            target(Placement::NextDisplay, left_half, &displays),
            Ok(frame(2000.0, 0.0, 500.0, 500.0))
        );
        let back = frame(2500.0, 250.0, 500.0, 250.0);
        assert_eq!(
            target(Placement::NextDisplay, back, &displays),
            Ok(frame(1000.0, 500.0, 1000.0, 500.0))
        );
    }

    #[test]
    fn next_display_goes_left_to_right_whatever_order_the_system_lists() {
        let left = frame(-1000.0, 0.0, 1000.0, 1000.0);
        let middle = frame(0.0, 0.0, 1000.0, 1000.0);
        let right = frame(1000.0, 0.0, 1000.0, 1000.0);
        let listed = [right, left, middle];
        let on = |display: Frame| frame(display.x + 100.0, 100.0, 400.0, 400.0);
        assert_eq!(
            target(Placement::NextDisplay, on(left), &listed),
            Ok(on(middle))
        );
        assert_eq!(
            target(Placement::NextDisplay, on(middle), &listed),
            Ok(on(right))
        );
        assert_eq!(
            target(Placement::NextDisplay, on(right), &listed),
            Ok(on(left))
        );
    }

    #[test]
    fn a_moved_window_never_hangs_off_the_next_display() {
        let from = frame(0.0, 0.0, 1000.0, 1000.0);
        let to = frame(1000.0, 0.0, 1000.0, 1000.0);
        // Partly off the right of the first display.
        let moved = moved(frame(900.0, 950.0, 400.0, 400.0), from, to);
        assert_eq!(moved, frame(1600.0, 600.0, 400.0, 400.0));
    }

    #[test]
    fn next_display_needs_a_second_display() {
        assert_eq!(
            target(Placement::NextDisplay, WINDOW, &[WORK]),
            Err("There is only one display.".into())
        );
        assert_eq!(
            target(Placement::Left, WINDOW, &[]),
            Err("No display was found.".into())
        );
    }
}
