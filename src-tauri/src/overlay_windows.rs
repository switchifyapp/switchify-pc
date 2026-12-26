use std::cell::RefCell;
use std::sync::mpsc::Receiver;
use std::thread;

use tauri::AppHandle;
use windows::core::w;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    ShowWindow, CS_HREDRAW, CS_VREDRAW, SW_HIDE, WNDCLASS_STYLES,
};

use crate::layered_window::{
    default_window_proc, display_at, pointer_position, present_rgba, present_solid, pump_messages,
    LayeredClass,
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
        // A UAC prompt or the lock screen has the screen, so there is no
        // pointer to mark. Failing here would end the overlay thread, and
        // scanning cannot start without it. The next frame draws again once
        // the desktop is back.
        let Some(cursor) = pointer_position() else {
            self.hide();
            return Ok(());
        };
        let display = display_at(cursor)?;
        let pixmap = render_marker(frame, display.scale);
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
            let thickness = ((2.0 * display.scale).round() as i32).max(1);
            present_solid(
                self.horizontal,
                display.bounds.left,
                cursor.y - thickness / 2,
                display.bounds.right - display.bounds.left,
                thickness,
                frame.color,
                184,
            )?;
            present_solid(
                self.vertical,
                cursor.x - thickness / 2,
                display.bounds.top,
                thickness,
                display.bounds.bottom - display.bounds.top,
                frame.color,
                184,
            )?;
        } else {
            // SAFETY: the two windows were created by this host, and ShowWindow only
            // takes a handle and a show flag.
            unsafe {
                let _ = ShowWindow(self.horizontal, SW_HIDE);
                let _ = ShowWindow(self.vertical, SW_HIDE);
            }
        }
        Ok(())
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
    use crate::input::PointerFeedback;
    use crate::layered_window::on_inactive_desktop;
    use crate::overlay::tests::test_overlay;
    use crate::state::AppSettings;
    use crate::switch_input::fake_workers::wait_until;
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
    fn a_frame_behind_a_uac_prompt_draws_nothing_and_is_not_a_failure() {
        use windows::Win32::UI::WindowsAndMessaging::IsWindowVisible;
        let frame = Frame {
            feedback: PointerFeedback::Move,
            logical_size: 128,
            color: [255, 255, 255],
            crosshairs: true,
            click_elapsed: Duration::ZERO,
        };
        let (shown, result, left) = on_inactive_desktop(|| {
            let mut host = WindowsOverlayHost::new().unwrap();
            let windows = [host.marker, host.horizontal, host.vertical];
            let visible = || {
                // SAFETY: the three windows belong to `host`, which is alive
                // here, and IsWindowVisible only takes a handle.
                windows.map(|window| unsafe { IsWindowVisible(window) }.as_bool())
            };
            // As if the marker and crosshairs were showing when the prompt arrived.
            for window in windows {
                present_solid(window, 0, 0, 1, 1, [255; 3], 255).unwrap();
            }
            let shown = visible();
            let result = host.render(&frame);
            (shown, result, visible())
        });
        assert_eq!(shown, [true; 3]);
        assert_eq!(result, Ok(()));
        assert_eq!(left, [false; 3]);
    }

    /// The whole failure in #1988: a click was still animating when a UAC
    /// prompt took the screen, the frame failed, the overlay thread ended and
    /// scanning could not reserve the overlay again until a restart.
    #[test]
    fn scanning_can_reserve_the_overlay_after_a_frame_was_due_behind_a_uac_prompt() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let (overlay, receiver) = test_overlay();
        let gate = overlay.gate.clone();
        let frames = AtomicUsize::new(0);
        thread::scope(|scope| {
            // Owns the overlay, so the loop below ends when this thread does,
            // whether it finishes or a wait times out.
            let driver = scope.spawn(|| {
                let overlay = overlay;
                overlay.show(
                    PointerFeedback::Click {
                        button: crate::protocol::MouseButton::Left,
                        count: 1,
                    },
                    AppSettings::default(),
                );
                wait_until("a frame behind the prompt", || {
                    frames.load(Ordering::SeqCst) > 0
                });
                let token = overlay.suppress_for_scan().unwrap();
                wait_until("the hide scanning waits for", || overlay.scan_ready(token));
            });
            on_inactive_desktop(|| {
                let host = RefCell::new(WindowsOverlayHost::new().unwrap());
                run_loop(
                    |frame, epoch| {
                        gate.present(epoch, || {
                            frames.fetch_add(1, Ordering::SeqCst);
                            host.borrow_mut().render(frame)
                        })
                    },
                    |epoch| gate.hide(epoch, || host.borrow_mut().hide()),
                    pump_messages,
                    receiver,
                    gate.clone(),
                );
            });
            driver.join().unwrap();
        });
    }

    #[test]
    fn windows_quit_message_stops_the_overlay_loop() {
        // SAFETY: PostQuitMessage only posts WM_QUIT to this thread's own queue.
        unsafe { PostQuitMessage(0) };

        assert!(!pump_messages());
    }
}
