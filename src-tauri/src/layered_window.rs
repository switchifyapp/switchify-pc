//! Shared Windows layered overlay windows: class registration, creation with
//! the click-through, non-activating styles, a validated per-pixel-alpha
//! present, and the message pump. The cursor overlay, the modifier overlay
//! and the scan host all draw through this module.
//!
//! It also owns the app's one `GetCursorPos` call, [`pointer_position`],
//! which pointer moves and display navigation read through as well.

use std::ffi::c_void;
use std::mem::size_of;
use std::ptr;
use std::sync::atomic::{AtomicPtr, Ordering};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    GetLastError, COLORREF, ERROR_CLASS_ALREADY_EXISTS, HINSTANCE, HWND, LPARAM, LRESULT, POINT,
    RECT, SIZE, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, GetDC, GetMonitorInfoW,
    MonitorFromPoint, ReleaseDC, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HDC, HGDIOBJ, MONITORINFO,
    MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetCursorPos, PeekMessageW, RegisterClassW,
    ShowWindow, TranslateMessage, UpdateLayeredWindow, MSG, PM_REMOVE, SW_SHOWNOACTIVATE,
    ULW_ALPHA, WINDOW_EX_STYLE, WM_QUIT, WNDCLASSW, WNDCLASS_STYLES, WNDPROC, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

const INVALID_PIXEL_BUFFER: &str = "the overlay pixel buffer has an invalid length";

/// Where the pointer is, or `None` while Windows will not say.
///
/// `GetCursorPos` fails with access denied whenever this thread's desktop is
/// not the one receiving input. A UAC prompt, the lock screen and
/// Ctrl+Alt+Del all move input to the secure desktop, so this is a pause and
/// not a fault. An overlay waits for the desktop to come back (#1988); a
/// pointer move or display change asked for meanwhile reports that it failed.
pub(crate) fn pointer_position() -> Option<POINT> {
    let mut pointer = POINT::default();
    // SAFETY: `pointer` is a live local that GetCursorPos writes one POINT into.
    unsafe { GetCursorPos(&mut pointer) }.ok().map(|()| pointer)
}

/// Whether this thread's desktop is the one receiving input. It is not while
/// a UAC prompt, the lock screen or Ctrl+Alt+Del has the screen.
pub(crate) fn desktop_has_input() -> bool {
    pointer_position().is_some()
}

/// The display an overlay is drawn on.
pub(crate) struct OverlayDisplay {
    /// The whole display.
    pub(crate) bounds: RECT,
    /// The display without the taskbar.
    pub(crate) work_area: RECT,
    /// Device pixels per logical pixel.
    pub(crate) scale: f64,
}

/// The display nearest `point`. The main display's top left corner is
/// `(0, 0)`, so a default `POINT` names the main display.
pub(crate) fn display_at(point: POINT) -> Result<OverlayDisplay, String> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let mut dpi_x = 96;
    let mut dpi_y = 96;
    // SAFETY: MonitorFromPoint with MONITOR_DEFAULTTONEAREST always returns a
    // monitor. `info` is a live local with `cbSize` set, and the DPI outputs
    // are live locals.
    unsafe {
        let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return Err("the active display could not be resolved".into());
        }
        // A failed read leaves the 96 DPI defaults in place.
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
    }
    Ok(OverlayDisplay {
        bounds: info.rcMonitor,
        work_area: info.rcWork,
        scale: f64::from(dpi_x) / 96.0,
    })
}

/// Layered for per-pixel alpha, transparent so clicks pass through, topmost,
/// kept off the taskbar and Alt+Tab, and never activated.
pub(crate) const OVERLAY_STYLES: WINDOW_EX_STYLE = WINDOW_EX_STYLE(
    WS_EX_LAYERED.0
        | WS_EX_TRANSPARENT.0
        | WS_EX_TOPMOST.0
        | WS_EX_TOOLWINDOW.0
        | WS_EX_NOACTIVATE.0,
);

/// A window class registered with Windows once per process, the first time
/// a window of the class is created.
///
/// Each class name must belong to exactly one `LayeredClass` and window
/// procedure: an "already exists" result from Windows counts as success, so a
/// second `LayeredClass` reusing a name would silently get the first one's
/// window procedure and class style.
pub(crate) struct LayeredClass {
    name: PCWSTR,
    style: WNDCLASS_STYLES,
    procedure: WNDPROC,
    /// The module the class was registered with; null until then.
    registered: AtomicPtr<c_void>,
}

// SAFETY: `name` points at a static UTF-16 literal from `w!`, which is never
// written, and the other fields are plain values or atomics.
unsafe impl Sync for LayeredClass {}

impl LayeredClass {
    pub(crate) const fn new(name: PCWSTR, style: WNDCLASS_STYLES, procedure: WNDPROC) -> Self {
        Self {
            name,
            style,
            procedure,
            registered: AtomicPtr::new(ptr::null_mut()),
        }
    }

    fn register(&self) -> Result<HINSTANCE, String> {
        let registered = self.registered.load(Ordering::Acquire);
        if !registered.is_null() {
            return Ok(HINSTANCE(registered));
        }
        // SAFETY: GetModuleHandleW(None) only looks up this executable's own module.
        let module = unsafe { GetModuleHandleW(None) }.map_err(|error| error.to_string())?;
        let registration = WNDCLASSW {
            style: self.style,
            lpfnWndProc: self.procedure,
            hInstance: module.into(),
            lpszClassName: self.name,
            ..Default::default()
        };
        // Another thread may register the same class first, or a development
        // runtime restart may leave it registered; either is success. That is
        // only safe because each class name has a single window procedure.
        // SAFETY: `registration` is a live local whose class name is a static `w!`
        // literal and whose module came from GetModuleHandleW.
        if unsafe { RegisterClassW(&registration) } == 0
            // SAFETY: GetLastError only reads this thread's last error value, set
            // by the failed RegisterClassW.
            && unsafe { GetLastError() } != ERROR_CLASS_ALREADY_EXISTS
        {
            return Err(windows::core::Error::from_thread().to_string());
        }
        self.registered.store(module.0, Ordering::Release);
        Ok(module.into())
    }

    /// Creates a hidden, click-through, non-activating layered popup of this
    /// class. It appears when a bitmap is presented to it.
    pub(crate) fn create_window(&self) -> Result<HWND, String> {
        let instance = self.register()?;
        // SAFETY: the class was registered above with `instance`, `self.name` and the
        // empty title are static `w!` literals, and the parent, menu and create parameter are
        // optional and passed as None.
        unsafe {
            CreateWindowExW(
                OVERLAY_STYLES,
                self.name,
                w!(""),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(instance),
                None,
            )
        }
        .map_err(|error| error.to_string())
    }
}

/// A window procedure for overlays that handle no messages themselves.
pub(crate) unsafe extern "system" fn default_window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: this forwards the exact arguments Windows passed to the window
    // procedure, on the thread it was called on.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

/// Dispatches every queued message for the calling thread's windows.
/// Returns false once `WM_QUIT` arrives.
pub(crate) fn pump_messages() -> bool {
    // SAFETY: `message` is a live local, and PeekMessageW, TranslateMessage and
    // DispatchMessageW only handle messages for windows of the calling thread.
    unsafe {
        let mut message = MSG::default();
        while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
            if message.message == WM_QUIT {
                return false;
            }
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    true
}

pub(crate) struct ScreenDc(HDC);

impl Drop for ScreenDc {
    fn drop(&mut self) {
        // SAFETY: `self.0` is the DC that GetDC(None) returned, released once here. If
        // GetDC failed it is null, and ReleaseDC just fails.
        unsafe {
            let _ = ReleaseDC(None, self.0);
        }
    }
}

pub(crate) struct MemoryDc(HDC);

impl Drop for MemoryDc {
    fn drop(&mut self) {
        // SAFETY: `self.0` is the memory DC CreateCompatibleDC returned, deleted once
        // here; a null DC just makes DeleteDC fail.
        unsafe {
            let _ = DeleteDC(self.0);
        }
    }
}

/// A GDI object (bitmap, font) deleted when dropped.
pub(crate) struct GdiObject(pub(crate) HGDIOBJ);

impl Drop for GdiObject {
    fn drop(&mut self) {
        // SAFETY: `self.0` is a GDI object this wrapper owns, deleted once here. A
        // bitmap is deselected first, because `Surface` drops `_selection` before `_bitmap`.
        unsafe {
            let _ = DeleteObject(self.0);
        }
    }
}

/// Selects an object into a DC and restores the previous one when dropped.
pub(crate) struct SelectedObject {
    dc: HDC,
    previous: HGDIOBJ,
}

impl SelectedObject {
    pub(crate) fn new(dc: HDC, object: HGDIOBJ) -> Self {
        Self {
            dc,
            // SAFETY: SelectObject only swaps GDI handles in `dc`; an invalid handle makes it
            // fail rather than touch memory. The previous object is restored in `Drop`.
            previous: unsafe { SelectObject(dc, object) },
        }
    }
}

impl Drop for SelectedObject {
    fn drop(&mut self) {
        // SAFETY: `self.previous` is the object SelectObject returned for `self.dc`,
        // which is put back once here.
        unsafe {
            SelectObject(self.dc, self.previous);
        }
    }
}

/// A top-down 32-bit DIB selected into a memory DC, ready for
/// `UpdateLayeredWindow`. Fields drop in order: the bitmap is deselected,
/// then deleted, then both DCs are released, on every path.
pub(crate) struct Surface {
    _selection: SelectedObject,
    _bitmap: GdiObject,
    memory: MemoryDc,
    screen: ScreenDc,
    bits: *mut u8,
    width: i32,
    height: i32,
    len: usize,
}

impl Surface {
    pub(crate) fn new(width: i32, height: i32) -> Result<Self, String> {
        let len = pixel_buffer_len(width, height).ok_or(INVALID_PIXEL_BUFFER)?;
        if len == 0 {
            return Err(INVALID_PIXEL_BUFFER.into());
        }
        // SAFETY: the screen and memory DCs are checked before use and released by their
        // wrappers. `bitmap_info` is a live local with `biSize` set, for a top-down 32-bit
        // bitmap whose `width * height * 4` bytes is `len` (checked non-zero and without
        // overflow above). `bits` is a live out pointer checked for null before it is kept,
        // and the bitmap is wrapped so it is deleted after it is deselected.
        unsafe {
            let screen = ScreenDc(GetDC(None));
            if screen.0.is_invalid() {
                return Err("the screen drawing context is unavailable".into());
            }
            let memory = MemoryDc(CreateCompatibleDC(Some(screen.0)));
            if memory.0.is_invalid() {
                return Err("the overlay drawing context is unavailable".into());
            }
            let mut bits: *mut c_void = ptr::null_mut();
            let bitmap_info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let bitmap = CreateDIBSection(
                Some(screen.0),
                &bitmap_info,
                DIB_RGB_COLORS,
                &mut bits,
                None,
                0,
            )
            .map_err(|error| error.to_string())?;
            let bitmap = GdiObject(HGDIOBJ(bitmap.0));
            if bits.is_null() {
                return Err("the overlay bitmap has no pixels".into());
            }
            let selection = SelectedObject::new(memory.0, bitmap.0);
            Ok(Self {
                _selection: selection,
                _bitmap: bitmap,
                memory,
                screen,
                bits: bits.cast(),
                width,
                height,
                len,
            })
        }
    }

    /// The memory DC the bitmap is selected into, for GDI text drawing.
    pub(crate) fn dc(&self) -> HDC {
        self.memory.0
    }

    /// The bitmap's BGRA pixels, exactly `width * height * 4` bytes.
    ///
    /// GDI may batch drawing such as `DrawTextW` on this DC, so the batch is
    /// flushed first; otherwise the CPU could read or write pixels that GDI
    /// has not finished drawing.
    pub(crate) fn pixels(&mut self) -> &mut [u8] {
        // SAFETY: GdiFlush takes no arguments and only finishes this thread's queued GDI
        // drawing.
        unsafe {
            let _ = GdiFlush();
        }
        // SAFETY: CreateDIBSection allocated `len` bytes for a top-down
        // 32-bit bitmap of this size; the bitmap lives as long as `self`.
        unsafe { std::slice::from_raw_parts_mut(self.bits, self.len) }
    }

    /// Moves `window` to `(x, y)`, gives it this bitmap with per-pixel alpha
    /// and shows it without activating it.
    pub(crate) fn present(&self, window: HWND, x: i32, y: i32) -> Result<(), String> {
        self.present_with_opacity(window, x, y, 100)
    }
    pub(crate) fn present_with_opacity(
        &self,
        window: HWND,
        x: i32,
        y: i32,
        opacity: u8,
    ) -> Result<(), String> {
        let destination = POINT { x, y };
        let size = SIZE {
            cx: self.width,
            cy: self.height,
        };
        let source = POINT::default();
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: ((u16::from(opacity) * 255 + 50) / 100) as u8,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        // SAFETY: `window` is a window handle that UpdateLayeredWindow checks, and the
        // DCs, point, size and blend arguments are live fields and locals of `self` for the
        // call. ShowWindow only takes the handle and a show flag.
        unsafe {
            UpdateLayeredWindow(
                window,
                Some(self.screen.0),
                Some(&destination),
                Some(&size),
                Some(self.memory.0),
                Some(&source),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
            .map_err(|error| error.to_string())?;
            let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        }
        Ok(())
    }
}

/// Shows premultiplied RGBA pixels in `window` at `(x, y)`.
pub(crate) fn present_rgba(
    window: HWND,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    rgba: &[u8],
) -> Result<(), String> {
    validate_pixel_buffer(width, height, rgba.len())?;
    let mut surface = Surface::new(width, height)?;
    copy_premultiplied_rgba_to_bgra(rgba, surface.pixels())?;
    surface.present(window, x, y)
}

/// Fills `window` with one colour at a constant alpha.
pub(crate) fn present_solid(
    window: HWND,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    color: [u8; 3],
    alpha: u8,
) -> Result<(), String> {
    let (width, height) = (width.max(1), height.max(1));
    let rgba = solid_rgba(width, height, color, alpha);
    present_rgba(window, x, y, width, height, &rgba)
}

/// Premultiplied RGBA pixels of one colour at a constant alpha.
fn solid_rgba(width: i32, height: i32, color: [u8; 3], alpha: u8) -> Vec<u8> {
    let pixel_count = (width.max(1) as usize) * (height.max(1) as usize);
    let premultiply = |channel: u8| ((u16::from(channel) * u16::from(alpha)) / 255) as u8;
    [
        premultiply(color[0]),
        premultiply(color[1]),
        premultiply(color[2]),
        alpha,
    ]
    .repeat(pixel_count)
}

fn pixel_buffer_len(width: i32, height: i32) -> Option<usize> {
    let width = usize::try_from(width).ok()?;
    let height = usize::try_from(height).ok()?;
    width.checked_mul(height)?.checked_mul(4)
}

/// Checks that `byte_len` is exactly a `width` by `height` RGBA buffer.
pub(crate) fn validate_pixel_buffer(
    width: i32,
    height: i32,
    byte_len: usize,
) -> Result<(), String> {
    if pixel_buffer_len(width, height) != Some(byte_len) {
        return Err(INVALID_PIXEL_BUFFER.into());
    }
    Ok(())
}

/// Swaps red and blue, keeping premultiplied channels and alpha. The swap is
/// its own inverse, so it also turns BGRA back into RGBA.
pub(crate) fn copy_premultiplied_rgba_to_bgra(
    source: &[u8],
    target: &mut [u8],
) -> Result<(), String> {
    if source.len() != target.len() || !source.len().is_multiple_of(4) {
        return Err(INVALID_PIXEL_BUFFER.into());
    }
    for (source, target) in source
        .as_chunks::<4>()
        .0
        .iter()
        .zip(target.as_chunks_mut::<4>().0)
    {
        target.copy_from_slice(&[source[2], source[1], source[0], source[3]]);
    }
    Ok(())
}

/// Runs `work` on a thread attached to a new desktop that never receives
/// input, which is the state the app's threads are in while a UAC prompt or
/// the lock screen has the screen. The desktop is never switched to, so
/// nothing on screen changes and no input is sent.
#[cfg(test)]
pub(crate) fn on_inactive_desktop<T: Send>(work: impl FnOnce() -> T + Send) -> T {
    use windows::core::HSTRING;
    use windows::Win32::Foundation::GENERIC_ALL;
    use windows::Win32::System::StationsAndDesktops::{
        CloseDesktop, CreateDesktopW, SetThreadDesktop, DESKTOP_CONTROL_FLAGS, HDESK,
    };
    let name = HSTRING::from(format!("switchify-test-{}", uuid::Uuid::new_v4()));
    // SAFETY: `name` is a live NUL-terminated string, and the device, device
    // mode and security attributes are optional and passed as None.
    let desktop = unsafe {
        CreateDesktopW(
            &name,
            None,
            None,
            DESKTOP_CONTROL_FLAGS(0),
            GENERIC_ALL.0,
            None,
        )
    }
    .expect("a test desktop should be created");
    // A raw pointer is not Send; the address is.
    let address = desktop.0 as isize;
    // A thread that could not start is kept as an error, so the desktop is
    // still closed below.
    let outcome = std::thread::scope(|scope| {
        std::thread::Builder::new()
            .spawn_scoped(scope, move || {
                // SAFETY: `address` is the open desktop handle above, which is
                // closed only after this scoped thread is joined. The thread is
                // new, so it has no windows or hooks, as SetThreadDesktop requires.
                unsafe { SetThreadDesktop(HDESK(address as *mut c_void)) }
                    .expect("the test thread should attach to the test desktop");
                work()
            })
            .map(|thread| thread.join())
    });
    // Windows refuses to close a desktop a thread is still attached to, so
    // this also checks that nothing was left on it: not the scoped thread,
    // and not this one, which the CreateDesktopW documentation says the new
    // desktop is assigned to.
    // SAFETY: `desktop` is the handle CreateDesktopW returned, closed once
    // here, after the scoped thread that used it has ended.
    unsafe { CloseDesktop(desktop) }
        .expect("the test desktop should close once its thread has ended");
    outcome
        .expect("the test desktop thread should start")
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pointer_cannot_be_read_away_from_the_input_desktop() {
        assert!(on_inactive_desktop(pointer_position).is_none());
    }

    #[test]
    fn a_desktop_that_is_not_on_screen_does_not_have_input() {
        assert!(!on_inactive_desktop(desktop_has_input));
    }

    #[test]
    fn a_default_point_names_the_main_display_even_away_from_the_input_desktop() {
        let display = on_inactive_desktop(|| display_at(POINT::default())).unwrap();
        assert_eq!((display.bounds.left, display.bounds.top), (0, 0));
        assert!(display.bounds.right > 0 && display.bounds.bottom > 0);
        assert!(display.work_area.bottom > display.work_area.top);
        assert!(display.scale > 0.0);
    }

    #[test]
    fn conversion_preserves_premultiplied_channels_and_alpha() {
        let source = [106, 24, 0, 128, 211, 47, 47, 255];
        let mut target = [0; 8];
        copy_premultiplied_rgba_to_bgra(&source, &mut target).unwrap();
        assert_eq!(target, [0, 24, 106, 128, 47, 47, 211, 255]);
        let mut back = [0; 8];
        copy_premultiplied_rgba_to_bgra(&target, &mut back).unwrap();
        assert_eq!(back, source);
    }

    #[test]
    fn conversion_rejects_mismatched_or_partial_buffers() {
        assert!(copy_premultiplied_rgba_to_bgra(&[1, 2, 3], &mut [0; 3]).is_err());
        assert!(copy_premultiplied_rgba_to_bgra(&[1, 2, 3, 4], &mut [0; 8]).is_err());
    }

    #[test]
    fn pixel_buffer_must_match_the_size_exactly() {
        assert!(validate_pixel_buffer(2, 2, 16).is_ok());
        assert!(validate_pixel_buffer(2, 2, 15).is_err());
        assert!(validate_pixel_buffer(2, 2, 20).is_err());
        assert!(validate_pixel_buffer(-1, 2, 8).is_err());
        assert!(validate_pixel_buffer(2, -1, 8).is_err());
        assert!(validate_pixel_buffer(i32::MAX, i32::MAX, 0).is_err());
    }

    #[test]
    fn empty_and_negative_surfaces_are_refused_before_any_gdi_call() {
        assert!(Surface::new(0, 4).is_err());
        assert!(Surface::new(4, 0).is_err());
        assert!(Surface::new(-4, 4).is_err());
    }

    #[test]
    fn present_refuses_a_short_buffer_before_drawing() {
        let error = present_rgba(HWND::default(), 0, 0, 4, 4, &[0; 60]).unwrap_err();
        assert_eq!(error, INVALID_PIXEL_BUFFER);
    }

    #[test]
    fn solid_fill_is_premultiplied_and_at_least_one_pixel() {
        assert_eq!(
            solid_rgba(2, 1, [255, 128, 0], 128),
            [128, 64, 0, 128].repeat(2)
        );
        assert_eq!(solid_rgba(0, -3, [10, 20, 30], 255), [10, 20, 30, 255]);
    }

    #[test]
    fn a_class_is_registered_once_and_its_windows_stay_hidden() {
        use windows::Win32::UI::WindowsAndMessaging::{
            DestroyWindow, GetWindowLongPtrW, IsWindowVisible, GWL_EXSTYLE,
        };
        static CLASS: LayeredClass = LayeredClass::new(
            w!("SwitchifyLayeredWindowTest"),
            WNDCLASS_STYLES(0),
            Some(default_window_proc),
        );
        let first = CLASS.create_window().unwrap();
        assert!(!CLASS.registered.load(Ordering::Acquire).is_null());
        let second = CLASS.create_window().unwrap();
        for window in [first, second] {
            // SAFETY: `window` is a live window created just above on this thread, and it is
            // destroyed once at the end of this iteration.
            unsafe {
                assert!(!IsWindowVisible(window).as_bool());
                let styles = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32;
                assert_eq!(styles & OVERLAY_STYLES.0, OVERLAY_STYLES.0);
                let _ = DestroyWindow(window);
            }
        }
    }

    #[test]
    fn overlay_styles_are_click_through_and_never_activate() {
        for required in [
            WS_EX_LAYERED,
            WS_EX_TRANSPARENT,
            WS_EX_TOPMOST,
            WS_EX_TOOLWINDOW,
            WS_EX_NOACTIVATE,
        ] {
            assert!(OVERLAY_STYLES.contains(required));
        }
    }
}
