use std::cell::RefCell;
use std::mem::size_of;
use std::sync::mpsc::Receiver;
use std::thread;

use tauri::AppHandle;
use windows::core::w;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, ShowWindow, CS_HREDRAW, CS_VREDRAW, SW_HIDE, WNDCLASS_STYLES,
};

use crate::layered_window::{
    default_window_proc, present_rgba, present_solid, pump_messages, LayeredClass,
};
use crate::overlay::{render_marker, run_loop, Command, Frame, VisibilityGate};
use crate::state::{emit_state, set_activity, ActivityKind, SharedModel};

static CLASS: LayeredClass = LayeredClass::new(
    w!("SwitchifyCursorOverlayNative"),
    WNDCLASS_STYLES(CS_HREDRAW.0 | CS_VREDRAW.0),
    Some(default_window_proc),
);

pub(super) fn spawn(
    app: AppHandle,
    shared: SharedModel,
    receiver: Receiver<Command>,
    gate: VisibilityGate,
) {
    thread::Builder::new()
        .name("Switchify cursor overlay".into())
        .spawn(move || {
            let host = match WindowsOverlayHost::new() {
                Ok(host) => host,
                Err(error) => {
                    report_failure(&app, &shared, &error);
                    return;
                }
            };
            let failure_app = app.clone();
            let failure_shared = shared.clone();
            let host = RefCell::new(host);
            run_loop(
                |frame, epoch| {
                    let result = gate.present(epoch, || host.borrow_mut().render(frame));
                    if let Err(error) = &result {
                        report_failure(&failure_app, &failure_shared, error);
                    }
                    result
                },
                |epoch| gate.hide(epoch, || host.borrow_mut().hide()),
                pump_messages,
                receiver,
                gate.clone(),
            );
        })
        .expect("cursor overlay thread should start");
}

fn report_failure(app: &AppHandle, shared: &SharedModel, error: &str) {
    set_activity(
        shared,
        ActivityKind::Error,
        format!("Cursor overlay was disabled: {error}"),
    );
    emit_state(app, shared);
}

struct WindowsOverlayHost {
    marker: HWND,
    horizontal: HWND,
    vertical: HWND,
}

impl WindowsOverlayHost {
    fn new() -> Result<Self, String> {
        Ok(Self {
            marker: CLASS.create_window()?,
            horizontal: CLASS.create_window()?,
            vertical: CLASS.create_window()?,
        })
    }

    fn render(&mut self, frame: &Frame) -> Result<(), String> {
        // SAFETY: `cursor` and `info` are live locals, `info.cbSize` is set, and the
        // DPI outputs are live locals. MonitorFromPoint with MONITOR_DEFAULTTONEAREST always
        // returns a monitor, and the windows are this host's own overlay windows. ShowWindow
        // only takes a handle and a show flag.
        unsafe {
            let mut cursor = POINT::default();
            GetCursorPos(&mut cursor).map_err(|error| error.to_string())?;
            let monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !GetMonitorInfoW(monitor, &mut info).as_bool() {
                return Err("the active display could not be resolved".into());
            }
            let mut dpi_x = 96;
            let mut dpi_y = 96;
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
            let scale = f64::from(dpi_x) / 96.0;
            let pixmap = render_marker(frame, scale);
            let width = pixmap.width() as i32;
            let height = pixmap.height() as i32;
            present_rgba(
                self.marker,
                cursor.x - width / 2,
                cursor.y - height / 2,
                width,
                height,
                pixmap.data(),
            )?;
            if frame.crosshairs {
                let thickness = ((2.0 * scale).round() as i32).max(1);
                present_solid(
                    self.horizontal,
                    info.rcMonitor.left,
                    cursor.y - thickness / 2,
                    info.rcMonitor.right - info.rcMonitor.left,
                    thickness,
                    frame.color,
                    184,
                )?;
                present_solid(
                    self.vertical,
                    cursor.x - thickness / 2,
                    info.rcMonitor.top,
                    thickness,
                    info.rcMonitor.bottom - info.rcMonitor.top,
                    frame.color,
                    184,
                )?;
            } else {
                let _ = ShowWindow(self.horizontal, SW_HIDE);
                let _ = ShowWindow(self.vertical, SW_HIDE);
            }
            Ok(())
        }
    }

    fn hide(&mut self) {
        // SAFETY: the three windows were created by this host, and ShowWindow only takes
        // a handle and a show flag.
        unsafe {
            let _ = ShowWindow(self.marker, SW_HIDE);
            let _ = ShowWindow(self.horizontal, SW_HIDE);
            let _ = ShowWindow(self.vertical, SW_HIDE);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::c_void;
    use std::sync::mpsc;
    use std::time::Duration;
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        PostQuitMessage, SendMessageTimeoutW, SMTO_ABORTIFHUNG, WM_NULL,
    };

    #[test]
    fn windows_overlay_thread_services_hidden_window_messages() {
        let (command_sender, command_receiver) = mpsc::channel();
        let (ready_sender, ready_receiver) = mpsc::sync_channel(1);
        let overlay_thread = thread::spawn(move || {
            let host = RefCell::new(WindowsOverlayHost::new().unwrap());
            let handles = {
                let host = host.borrow();
                [
                    host.marker.0 as isize,
                    host.horizontal.0 as isize,
                    host.vertical.0 as isize,
                ]
            };
            ready_sender.send(handles).unwrap();
            run_loop(
                |frame, _| host.borrow_mut().render(frame),
                |_| host.borrow_mut().hide(),
                pump_messages,
                command_receiver,
                VisibilityGate::default(),
            );
        });
        let handles = ready_receiver.recv_timeout(Duration::from_secs(2)).unwrap();

        for handle in handles {
            let mut message_result = 0;
            // SAFETY: the overlay thread keeps these windows alive until
            // `command_sender` is dropped below, and SendMessageTimeoutW writes into
            // the live local `message_result`.
            let response = unsafe {
                SendMessageTimeoutW(
                    HWND(handle as *mut c_void),
                    WM_NULL,
                    WPARAM(0),
                    LPARAM(0),
                    SMTO_ABORTIFHUNG,
                    1_000,
                    Some(&mut message_result),
                )
            };
            assert_ne!(response.0, 0, "overlay window did not service WM_NULL");
        }

        drop(command_sender);
        overlay_thread.join().unwrap();
    }

    #[test]
    fn windows_quit_message_stops_the_overlay_loop() {
        // SAFETY: PostQuitMessage only posts WM_QUIT to this thread's own queue.
        unsafe { PostQuitMessage(0) };

        assert!(!pump_messages());
    }
}
