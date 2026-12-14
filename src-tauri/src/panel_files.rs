use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
};
use tauri::{AppHandle, Emitter, Manager, RunEvent};

use crate::panel_transfer::EXTENSION;

#[derive(Default)]
pub(crate) struct Queue(Mutex<VecDeque<PathBuf>>);

impl Queue {
    pub(crate) fn startup() -> Self {
        let queue = Self::default();
        queue.append_arguments(std::env::args_os(), Path::new(""));
        queue
    }

    fn paths(&self) -> MutexGuard<'_, VecDeque<PathBuf>> {
        self.0.lock().unwrap_or_else(|error| error.into_inner())
    }

    fn append_arguments(&self, args: impl Iterator<Item = impl AsRef<Path>>, cwd: &Path) -> bool {
        self.append(args.skip(1).map(|arg| cwd.join(arg)))
    }

    fn append(&self, paths: impl Iterator<Item = PathBuf>) -> bool {
        let mut queued = self.paths();
        let before = queued.len();
        queued.extend(paths.filter(|path| {
            path.extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case(EXTENSION))
        }));
        queued.len() > before
    }
}

pub(crate) fn take(app: &AppHandle) -> Option<PathBuf> {
    app.state::<Queue>().paths().pop_front()
}

pub(crate) fn pending(app: &AppHandle) -> bool {
    !app.state::<Queue>().paths().is_empty()
}

fn notify(app: &AppHandle) {
    let _ = app.emit("panel-file-open", ());
}

pub(crate) fn forward(app: &AppHandle, args: &[String], cwd: &str) -> bool {
    if app
        .state::<Queue>()
        .append_arguments(args.iter(), Path::new(cwd))
    {
        notify(app);
        return true;
    }
    false
}

pub(crate) fn on_event(app: &AppHandle, event: RunEvent) {
    match event {
        RunEvent::Ready if pending(app) => {
            crate::show_main_window(app, None);
            notify(app);
        }
        #[cfg(target_os = "macos")]
        RunEvent::Opened { urls } => {
            let paths = urls.into_iter().filter_map(|url| url.to_file_path().ok());
            if app.state::<Queue>().append(paths) {
                crate::show_main_window(app, None);
                notify(app);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forwarded_files_follow_pending_files_in_the_senders_directory() {
        let queue = Queue::default();
        let first = PathBuf::from("First.switchifypanel");
        assert!(queue.append_arguments(["app", "First.switchifypanel"].into_iter(), Path::new("")));
        let cwd = Path::new("Shared panels");
        let args = [
            "app.switchifypanel",
            "--start-hidden",
            "not.json",
            "Éire 1.SWITCHIFYPANEL",
            "二.switchifypanel",
        ];
        assert!(queue.append_arguments(args.into_iter(), cwd));
        assert!(queue.append_arguments(["app", args[3]].into_iter(), cwd));
        assert_eq!(
            *queue.paths(),
            [
                first,
                cwd.join(args[3]),
                cwd.join(args[4]),
                cwd.join(args[3])
            ]
        );
    }
}
