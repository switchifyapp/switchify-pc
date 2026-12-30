mod activity;
mod context;
mod database;
mod model;
mod nearby;
mod textslinger;
#[cfg(test)]
pub(crate) use model::slots;
pub(crate) use model::SLOTS;
pub mod worker;

use crate::scan_keyboard::{Key, Keyboard, Stroke};
use std::{
    cell::RefCell,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicU8, Ordering},
    sync::mpsc,
    thread::JoinHandle,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Manager};
use worker::{Edit, Request, Response};

#[cfg(target_os = "windows")]
struct Job(windows_sys::Win32::Foundation::HANDLE);
#[cfg(target_os = "windows")]
impl Job {
    fn new() -> Result<Self, ()> {
        use windows_sys::Win32::System::JobObjects::*;
        // SAFETY: null security attributes and name are allowed and give an
        // unnamed job. The handle is checked for null and then owned by `job`,
        // which closes it on every early return. `info` is plain data, valid
        // when zeroed, and the pointer and size passed describe that local,
        // which outlives the call.
        unsafe {
            let h = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if h.is_null() {
                return Err(());
            }
            let job = Self(h);
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if SetInformationJobObject(
                h,
                JobObjectExtendedLimitInformation,
                (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of_val(&info) as u32,
            ) == 0
            {
                return Err(());
            }
            Ok(job)
        }
    }
    fn assign(&self, process: windows_sys::Win32::Foundation::HANDLE) -> std::io::Result<()> {
        // SAFETY: `self.0` is the open job handle this value owns, and the
        // caller passes a live process handle it keeps open for the call.
        if unsafe {
            windows_sys::Win32::System::JobObjects::AssignProcessToJobObject(self.0, process)
        } == 0
        {
            return Err(std::io::Error::last_os_error());
        }
        Ok(())
    }
    /// Ends every process in the job at once: the worker and anything it
    /// started, such as the TextSlinger runtime.
    fn terminate(&self) {
        // SAFETY: `self.0` is the open job handle this value owns until drop.
        unsafe {
            windows_sys::Win32::System::JobObjects::TerminateJobObject(self.0, 1);
        }
    }
}
#[cfg(target_os = "windows")]
impl Drop for Job {
    fn drop(&mut self) {
        // SAFETY: `self.0` is the job handle this value owns exclusively, and
        // drop runs once, so it is closed exactly once.
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.0);
        }
    }
}
/// A worker process: one this app started through the Shell on Windows, or
/// any other command.
/// Commands other than the worker are only started in tests on Windows.
#[cfg_attr(
    all(target_os = "windows", not(test)),
    allow(
        dead_code,
        reason = "outside tests, Windows starts only the worker, through the Shell"
    )
)]
enum Process {
    Child(Child),
    #[cfg(target_os = "windows")]
    Shell(crate::windows_worker_launch::Worker),
}
impl Process {
    #[cfg_attr(
        all(target_os = "windows", not(test)),
        allow(
            dead_code,
            reason = "outside tests, Windows never reads the worker's process id"
        )
    )]
    fn id(&self) -> u32 {
        match self {
            Self::Child(child) => child.id(),
            #[cfg(target_os = "windows")]
            Self::Shell(worker) => worker.id(),
        }
    }
    #[cfg(test)]
    fn try_wait(&mut self) -> std::io::Result<Option<()>> {
        match self {
            Self::Child(child) => Ok(child.try_wait()?.map(|_| ())),
            #[cfg(target_os = "windows")]
            Self::Shell(worker) => Ok(worker.try_wait()?.map(|_| ())),
        }
    }
    /// Whether the worker has exited. On macOS an exited worker is left
    /// unreaped, so its pid, which is also its process group id, cannot be
    /// reused until [`Client::terminate`] has ended the group and reaped it.
    fn exited(&mut self) -> std::io::Result<bool> {
        match self {
            #[cfg(target_os = "macos")]
            Self::Child(child) => exited_unreaped(child.id()),
            #[cfg(not(target_os = "macos"))]
            Self::Child(child) => Ok(child.try_wait()?.is_some()),
            #[cfg(target_os = "windows")]
            Self::Shell(worker) => Ok(worker.try_wait()?.is_some()),
        }
    }
    fn kill(&mut self) -> std::io::Result<()> {
        match self {
            Self::Child(child) => child.kill(),
            #[cfg(target_os = "windows")]
            Self::Shell(worker) => worker.kill(),
        }
    }
    fn wait(&mut self) -> std::io::Result<()> {
        match self {
            Self::Child(child) => child.wait().map(|_| ()),
            #[cfg(target_os = "windows")]
            Self::Shell(worker) => worker.wait(),
        }
    }
}
/// Whether the child `pid` has exited, without reaping it.
#[cfg(target_os = "macos")]
fn exited_unreaped(pid: u32) -> std::io::Result<bool> {
    let mut info = libc::siginfo_t::default();
    // SAFETY: `info` is a live local that outlives the call, and waitid writes
    // only into it. `WNOWAIT` leaves the child for `Child::wait` to reap.
    let result = unsafe {
        libc::waitid(
            libc::P_PID,
            pid,
            &mut info,
            libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
        )
    };
    if result != 0 {
        return Err(std::io::Error::last_os_error());
    }
    // With `WNOHANG`, a child that is still running leaves `si_pid` zero.
    // Darwin also reports a stopped child, which has not exited.
    Ok(info.si_pid != 0
        && matches!(
            info.si_code,
            libc::CLD_EXITED | libc::CLD_KILLED | libc::CLD_DUMPED
        ))
}
struct Client {
    child: Process,
    input: Input,
    replies: mpsc::Receiver<Result<Response, ()>>,
    reader: Option<JoinHandle<()>>,
    #[cfg(target_os = "windows")]
    job: Job,
    /// Set once [`Client::terminate`] has run. The worker has been killed and
    /// waited for by then, so on macOS its pid may belong to another group.
    ended: bool,
}
impl Client {
    /// A worker for the TextSlinger runtime in `runtime`. It is contained
    /// before this returns, and told to start loading the model.
    fn start(runtime: &Path) -> Result<Self, ()> {
        #[cfg(target_os = "windows")]
        {
            // Through the Shell: a UIAccess build cannot start a copy of
            // itself with CreateProcess unless it is elevated. This runs on
            // the scan thread, so the wait for the worker to connect happens
            // on the reader thread, which also sends the warm-up.
            let job = Job::new()?;
            let args = [worker::ARG.into(), runtime.as_os_str().to_owned()];
            let (process, pending) =
                crate::windows_worker_launch::start(&args, |handle| job.assign(handle))
                    .map_err(|_| ())?;
            let watched = process.duplicate().map_err(|_| ())?;
            let (connected, input) = mpsc::sync_channel(1);
            let (tx, replies) = mpsc::sync_channel(1);
            let reader = std::thread::spawn(move || {
                let Ok(pipes) = pending.accept(&watched) else {
                    let _ = tx.send(Err(()));
                    return;
                };
                let mut to_worker = pipes.to_worker;
                if worker::send(&mut to_worker, &Request::Warm).is_err()
                    || connected.send(to_worker).is_err()
                {
                    let _ = tx.send(Err(()));
                    return;
                }
                read_replies(pipes.from_worker, tx);
            });
            Ok(Self {
                child: Process::Shell(process),
                input: Input {
                    pipe: None,
                    pending: Some(input),
                },
                replies,
                reader: Some(reader),
                job,
                ended: false,
            })
        }
        #[cfg(not(target_os = "windows"))]
        {
            let mut command = Command::new(std::env::current_exe().map_err(|_| ())?);
            command.arg(worker::ARG).arg(runtime);
            let mut client = Self::spawn(command)?;
            worker::send(&mut client.input, &Request::Warm)?;
            Ok(client)
        }
    }
    #[cfg_attr(
        all(target_os = "windows", not(test)),
        allow(
            dead_code,
            reason = "outside tests, Windows starts only the worker, through the Shell"
        )
    )]
    fn spawn(mut command: Command) -> Result<Self, ()> {
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        #[cfg(target_os = "macos")]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let mut child = command.spawn().map_err(|_| ())?;
        #[cfg(target_os = "windows")]
        let job = {
            use std::os::windows::io::AsRawHandle;
            match Job::new().and_then(|job| {
                job.assign(child.as_raw_handle()).map_err(|_| ())?;
                Ok(job)
            }) {
                Ok(j) => j,
                Err(_) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(());
                }
            }
        };
        let input = child.stdin.take().ok_or(())?;
        let output = child.stdout.take().ok_or(())?;
        Ok(Self::connect(
            Process::Child(child),
            Input::open(Box::new(input)),
            output,
            #[cfg(target_os = "windows")]
            job,
        ))
    }
    fn connect(
        child: Process,
        input: Input,
        output: impl Read + Send + 'static,
        #[cfg(target_os = "windows")] job: Job,
    ) -> Self {
        let (tx, replies) = mpsc::sync_channel(1);
        let reader = std::thread::spawn(move || read_replies(output, tx));
        Self {
            child,
            input,
            replies,
            reader: Some(reader),
            #[cfg(target_os = "windows")]
            job,
            ended: false,
        }
    }
}
/// Passes each reply on until the worker's output ends or the client goes.
fn read_replies(mut output: impl Read, tx: mpsc::SyncSender<Result<Response, ()>>) {
    loop {
        let reply = worker::receive(&mut output);
        let failed = reply.is_err();
        if tx.send(reply).is_err() || failed {
            break;
        }
    }
}
/// Requests to a worker. On Windows a worker started through the Shell has
/// no request pipe until the reader thread has accepted its connection.
struct Input {
    pipe: Option<Box<dyn Write + Send>>,
    #[cfg(target_os = "windows")]
    pending: Option<mpsc::Receiver<std::fs::File>>,
}
impl Input {
    fn open(pipe: Box<dyn Write + Send>) -> Self {
        Self {
            pipe: Some(pipe),
            #[cfg(target_os = "windows")]
            pending: None,
        }
    }
    /// Whether a request can be written without waiting for the worker to
    /// connect. A worker that never connected counts as ready: the write
    /// fails, and the reader has already reported it.
    fn ready(&mut self) -> bool {
        #[cfg(target_os = "windows")]
        if let Some(pending) = &self.pending {
            match pending.try_recv() {
                Ok(pipe) => self.pipe = Some(Box::new(pipe)),
                Err(mpsc::TryRecvError::Empty) => return false,
                Err(mpsc::TryRecvError::Disconnected) => {}
            }
            self.pending = None;
        }
        true
    }
    fn pipe(&mut self) -> std::io::Result<&mut Box<dyn Write + Send>> {
        // Callers check `ready` first; this wait is only a fallback.
        #[cfg(target_os = "windows")]
        if let Some(pending) = self.pending.take() {
            if let Ok(pipe) = pending.recv() {
                self.pipe = Some(Box::new(pipe));
            }
        }
        self.pipe
            .as_mut()
            .ok_or_else(|| std::io::ErrorKind::BrokenPipe.into())
    }
}
impl Write for Input {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.pipe()?.write(bytes)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.pipe()?.flush()
    }
}
impl Client {
    /// Ends the worker and everything it started, then reaps it. Runs once:
    /// calling it again, as `Drop` does after an explicit call, does nothing.
    fn terminate(&mut self) {
        if self.ended {
            return;
        }
        self.ended = true;
        // The runtime the worker starts can inherit the worker's output, so
        // the reader below may only see EOF once it is gone too. End the
        // whole job or process group, never only the worker.
        #[cfg(target_os = "windows")]
        self.job.terminate();
        // SAFETY: kill takes only plain integers and touches no memory, so it
        // has no memory-safety requirements. The worker was spawned with
        // `process_group(0)`, so its pid is its group id. Nothing has reaped
        // the worker yet (`Process::exited` leaves it unreaped, and `ended`
        // stops a second call), so that id still belongs to its group.
        #[cfg(target_os = "macos")]
        unsafe {
            libc::kill(-(self.child.id() as i32), libc::SIGKILL);
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        // Drain the bounded channel before joining, including a final EOF reply.
        while let Some(reader) = self.reader.as_ref() {
            if reader.is_finished() {
                break;
            }
            let _ = self.replies.recv_timeout(Duration::from_millis(10));
        }
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        self.terminate();
    }
}
/// A second missed reply deadline this soon after a worker was replaced
/// means the model cannot keep up, rather than one stall.
const RECOVERY: Duration = Duration::from_secs(60);
/// Replacements one keyboard gets, however far apart. A slow scanner on a
/// machine that stalls on every call would otherwise never be offered Retry.
const RECOVERIES: u8 = 2;
/// The spare worker for this keyboard open, if it is still running. One that
/// has exited is reaped.
fn adopt(spare: &mut Option<Client>) -> Option<Client> {
    let mut client = spare.take()?;
    matches!(client.child.exited(), Ok(false)).then_some(client)
}

/// Earlier versions could learn from typing into this file, and its SQLite
/// journals. TextSlinger does not learn, so whatever is left is deleted.
fn learned_words(app: &AppHandle) -> Option<PathBuf> {
    Some(
        app.path()
            .app_config_dir()
            .ok()?
            .join("prediction/personal.sqlite"),
    )
}
/// Whether every file is gone. Each one is attempted even if another fails.
fn delete_learned_words_at(path: &Path) -> bool {
    ["", "-journal", "-wal", "-shm", ".forget"]
        .iter()
        .fold(true, |all, suffix| {
            let mut file = path.as_os_str().to_owned();
            file.push(suffix);
            let gone = match std::fs::remove_file(PathBuf::from(file)) {
                Ok(()) => true,
                Err(error) => error.kind() == std::io::ErrorKind::NotFound,
            };
            all && gone
        })
}
/// Deletes words an earlier version learned from typing. Run at startup.
pub fn delete_learned_words(app: &AppHandle) {
    if let Some(path) = learned_words(app) {
        delete_learned_words_at(&path);
        if let Some(folder) = path.parent() {
            // Only removed when empty.
            let _ = std::fs::remove_dir(folder);
        }
    }
}
#[derive(Default)]
struct Service {
    client: Option<Client>,
    /// When the worker was last replaced after a missed deadline, and how
    /// often since the keyboard opened.
    recovered: Option<Instant>,
    recoveries: u8,
    /// Whether each character Switchify typed belongs to a word, newest
    /// last. It holds no text, and says if a word is in progress when the
    /// context is lost.
    shape: Vec<bool>,
    /// Whether the character under the start of `shape` belongs to a word.
    /// Text never seen is taken to.
    beyond: bool,
    /// The context was lost inside a word, so its remaining letters would be
    /// completed as if they began one. Nothing reaches the worker until a
    /// word boundary is typed.
    held: bool,
    /// The activity epoch last seen, to notice input from outside.
    epoch: Option<u64>,
    /// The window typing goes to, to notice another one coming to the front.
    target: Option<usize>,
    /// Choosing a suggestion found that typing had moved. The keyboard still
    /// shows the old suggestions until the next poll.
    outdated: bool,
    /// Characters the worker has had since its context was last cleared.
    known: usize,
    failed: bool,
    generation: u64,
    outstanding: Option<Instant>,
    last: Option<Instant>,
    edit: Vec<Edit>,
    edit_revision: u64,
    acknowledged_revision: u64,
    reset: bool,
    accept: Option<(u64, usize)>,
    /// The activity epoch when the suggestion was chosen. A deletion needs it
    /// unchanged and the observer healthy at the moment of injection.
    accept_activity: (u64, bool),
    accepting: bool,
    panel: bool,
    /// Shift, Caps, suggestion visibility, sentence start and the keyboard layout:
    /// a change makes every shown suggestion stale.
    case: Option<(
        worker::Shift,
        bool,
        bool,
        bool,
        crate::point_scan::KeyboardLayout,
    )>,
}
/// How an accepted suggestion that was not fully typed left the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InsertFailure {
    /// Nothing was deleted or typed.
    Untouched,
    /// Some of it was deleted or typed in the same window.
    Changed,
    /// Another window took focus.
    Left,
}
impl InsertFailure {
    /// Focus leaving outranks partial typing: typing continues in the new
    /// window, whatever landed in the old one.
    fn classify(changed: bool, same_window: bool) -> Self {
        match (changed, same_window) {
            (_, false) => Self::Left,
            (true, true) => Self::Changed,
            (false, true) => Self::Untouched,
        }
    }
}
#[derive(Clone, Copy)]
pub struct InputScope {
    foreground: usize,
    activity: (u64, bool),
}
impl InputScope {
    pub fn capture() -> Self {
        #[cfg(not(test))]
        let foreground = crate::scan_host::foreground().unwrap_or(0);
        #[cfg(test)]
        let foreground = 1;
        Self {
            foreground,
            activity: activity::snapshot(),
        }
    }
    fn unchanged(self) -> bool {
        self.foreground != 0 && Self::capture().foreground == self.foreground
    }
    /// Whether typing stayed in one place: the same window, and no click or
    /// key from outside Switchify meanwhile.
    fn undisturbed(self) -> bool {
        self.unchanged() && still_undisturbed(self.activity, activity::snapshot())
    }
}
pub fn reset() {
    SERVICE.with(|s| {
        let mut s = s.borrow_mut();
        s.moved();
        s.outdated |= s.panel;
        s.accept = None;
    });
}
/// Dictation was started or stopped. What it types arrives through the
/// system's speech input and is never seen here, so the caret is taken to
/// sit inside text never seen, as after a navigation key: suggestions wait
/// for the next word boundary, and no accepted suggestion deletes letters
/// typed before it.
pub fn dictation_toggled() {
    SERVICE.with(|s| {
        let mut s = s.borrow_mut();
        s.generation = s.generation.wrapping_add(1);
        s.displaced(true);
        s.outdated |= s.panel;
        s.last = None;
        s.accept = None;
    });
}
/// Letters, digits and apostrophes continue a word; anything else ends it.
fn word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '\'' || c == '’'
}
impl Service {
    fn in_word(&self) -> bool {
        self.shape.last().copied().unwrap_or(self.beyond)
    }
    fn shaped(&mut self, edit: &Edit) {
        match edit {
            Edit::Append(text) => {
                self.shape.extend(text.chars().map(word_char));
                let extra = self.shape.len().saturating_sub(512);
                if let Some(last) = self.shape.drain(..extra).next_back() {
                    self.beyond = last;
                }
            }
            Edit::Backspace => {
                if self.shape.pop().is_none() {
                    self.beyond = true;
                }
            }
            Edit::Reset | Edit::End => {}
        }
    }
    fn forget(&mut self) {
        self.known = 0;
        self.edit.clear();
        self.reset = true;
    }
    /// Input from outside Switchify, or another window in front, may have
    /// moved the caret, so what was typed before says nothing about where the
    /// next letter lands. An observer that is not running cannot tell, and
    /// changes nothing. When it comes back, the caret may have moved from any
    /// text typed before, so that text is lost. A moment with no window in
    /// front, given as 0, is not another window. Returns whether the context
    /// changed.
    fn observe(&mut self, (epoch, healthy): (u64, bool), foreground: usize) -> bool {
        let seen = std::mem::replace(&mut self.epoch, healthy.then_some(epoch));
        let input = healthy && seen.is_some_and(|seen| seen != epoch);
        let unwatched = healthy && seen.is_none() && self.known > 0;
        let window = foreground != 0
            && self
                .target
                .replace(foreground)
                .is_some_and(|seen| seen != foreground);
        if input || window {
            self.moved();
        } else if unwatched {
            self.outdate();
            self.interrupt();
        }
        input || window || unwatched
    }
    /// Makes replies for the text so far stale, and asks again at once.
    fn outdate(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.last = None;
    }
    /// The context is lost and typing continues somewhere else. Suggestions
    /// start afresh there, and any made for the old place are stale.
    fn moved(&mut self) {
        self.outdate();
        self.shape.clear();
        self.beyond = false;
        self.held = false;
        self.forget();
    }
    /// Enter or Tab: the text so far is finished, so its last word is
    /// complete, and typing continues on a new line or field.
    fn finish(&mut self) {
        self.shape.clear();
        self.beyond = false;
        self.held = false;
        self.known = 0;
        self.queue_edit(Edit::End);
    }
    /// Typing moved, so the suggestions shown belong to the old place. One
    /// chosen but not yet asked for fails; one already asked for is refused
    /// by its generation.
    fn left_suggestions(&mut self, keyboard: &mut Keyboard) {
        keyboard.forget_typed();
        if self.accept.take().is_some() {
            keyboard.failed();
        }
    }
    /// The context is lost and the caret has not moved. Inside a word,
    /// suggestions wait for the next one.
    fn interrupt(&mut self) {
        self.held |= self.in_word();
        self.forget();
    }
    /// Sends the worker its next request, if it is free to take one: the
    /// suggestion the user accepted, or else a query for the words that
    /// follow what has been typed.
    fn request_next(&mut self, keyboard: &mut Keyboard) {
        // A worker still connecting gets nothing yet, so its reply deadline
        // starts once it can answer.
        if self.outstanding.is_some() {
            return;
        }
        let Some(client) = self.client.as_mut() else {
            // A reply failed the worker.
            return;
        };
        if !client.input.ready() {
            return;
        }
        let request = if let Some((token, index)) = self.accept.take() {
            self.accepting = true;
            Request::Accept {
                generation: self.generation,
                token,
                revision: self.edit_revision,
                index,
            }
        } else {
            if self
                .last
                .is_some_and(|t| t.elapsed() < Duration::from_millis(250))
            {
                return;
            }
            Request::Query {
                generation: self.generation,
                edits: self.take_edits(),
                abbreviations: crate::abbreviations::source()
                    .map(|(folder, revision)| (folder.to_owned(), revision)),
                revision: self.edit_revision,
                shift: keyboard.prediction_shift(),
                caps: keyboard.caps,
                sentence_start: keyboard.prediction_sentence_start(),
                layout: Some(keyboard.layout),
            }
        };
        let now = Instant::now();
        self.last = Some(now);
        self.outstanding = Some(now);
        let sent = self
            .client
            .as_mut()
            .is_some_and(|client| worker::send(&mut client.input, &request).is_ok());
        if !sent {
            self.fail(keyboard);
        }
    }
    /// An accepted suggestion was not fully typed. Focus went elsewhere:
    /// typing continues there. Part of it landed: the caret is in text that
    /// was never seen. Otherwise nothing changed and the caret has not moved.
    fn insert_failed(&mut self, failure: InsertFailure) {
        match failure {
            InsertFailure::Left => self.moved(),
            InsertFailure::Changed => self.displaced(true),
            InsertFailure::Untouched => self.interrupt(),
        }
    }
    /// The context is lost and the caret is somewhere in the text nearby,
    /// which was never seen. After a navigation key it is taken to be
    /// inside a word; after a shortcut, only if it was before.
    fn displaced(&mut self, navigated: bool) {
        self.held |= navigated || self.in_word();
        self.shape.clear();
        self.beyond = self.held;
        self.forget();
    }
    /// A successful edit. It is sent to the worker unless suggestions are
    /// held, or it deletes text the worker never had and leaves the caret
    /// inside a word. A character that ends the word, or a Backspace that
    /// reaches one, releases the hold.
    fn typed(&mut self, edit: Edit) {
        let unknown = matches!(edit, Edit::Backspace) && self.known == 0;
        self.shaped(&edit);
        if self.held || unknown {
            self.held = self.in_word();
            self.forget();
            return;
        }
        match &edit {
            Edit::Append(text) => self.known = (self.known + text.chars().count()).min(512),
            Edit::Backspace => self.known -= 1,
            Edit::Reset | Edit::End => {}
        }
        self.queue_edit(edit);
    }
    fn sync_keyboard(&mut self, keyboard: &mut Keyboard) {
        let case = (
            keyboard.prediction_shift(),
            keyboard.caps,
            keyboard.accepts_predictions(),
            keyboard.prediction_sentence_start(),
            keyboard.layout,
        );
        // Replies are not polled while closed. Restart the pending query's
        // deadline on return, when its display generation also changes.
        if self.case.is_none() && self.outstanding.is_some() {
            self.outstanding = Some(Instant::now());
        }
        if self.case != Some(case) {
            self.case = Some(case);
            self.generation = self.generation.wrapping_add(1);
            self.last = None;
            keyboard.predictions(None, self.failed);
        }
    }
    fn response_timed_out(&self, now: Instant) -> bool {
        // Model loading is asynchronous; only inference uses the query deadline.
        let deadline = Duration::from_secs(2);
        self.outstanding
            .is_some_and(|sent| now.duration_since(sent) >= deadline)
    }

    /// One keyboard stroke. `unchanged` is whether typing stayed in one
    /// place meanwhile.
    fn stroke(&mut self, stroke: Stroke, success: bool, unchanged: bool) {
        if !unchanged {
            self.moved();
            return;
        }
        // A key that failed to type moved nothing, whatever it was.
        if !success {
            self.interrupt();
            return;
        }
        if stroke.shortcut() {
            self.displaced(false);
            return;
        }
        let edit = stroke
            .character()
            .map(|c| Edit::Append(c.to_string()))
            .or_else(|| {
                (stroke.key == Key::Named("Backspace") && !stroke.modifiers[0])
                    .then_some(Edit::Backspace)
            });
        match edit {
            Some(edit) => self.typed(edit),
            // Enter and Tab start a new line or field.
            None if matches!(stroke.key, Key::Named("Enter" | "Tab")) => self.finish(),
            None => self.displaced(true),
        }
    }
    fn queue_edit(&mut self, edit: Edit) {
        self.edit_revision = self.edit_revision.wrapping_add(1);
        if self.edit.len() >= 512 {
            self.forget();
        }
        self.edit.push(edit);
    }
    /// The edits to send. After a lost context they begin afresh with first
    /// words, unless suggestions are held inside a word.
    fn take_edits(&mut self) -> Vec<Edit> {
        let mut edits = std::mem::take(&mut self.edit);
        if std::mem::take(&mut self.reset) {
            self.edit_revision = self.edit_revision.wrapping_add(1);
            edits.insert(0, if self.held { Edit::Reset } else { Edit::End });
        }
        edits
    }

    fn received_suggestions(
        &mut self,
        keyboard: &mut Keyboard,
        generation: u64,
        revision: u64,
        batch: Option<worker::Batch>,
        status: database::Status,
    ) {
        if revision < self.acknowledged_revision || revision > self.edit_revision {
            self.fail(keyboard);
            return;
        }
        self.acknowledged_revision = revision;
        if generation == self.generation && revision == self.edit_revision {
            self.suggestions(keyboard, batch, status);
        }
    }
    fn suggestions(
        &mut self,
        keyboard: &mut Keyboard,
        batch: Option<worker::Batch>,
        status: database::Status,
    ) {
        keyboard.predictions(
            batch.filter(|_| keyboard.accepts_predictions()),
            status == database::Status::Unavailable,
        );
        keyboard.prediction_loading = status == database::Status::Loading;
    }
    /// A reply missed its deadline. One stall should not cost a switch user a
    /// trip to Retry, so the worker and its private text context are killed
    /// and a new worker starts on the next poll. A second missed deadline
    /// within `RECOVERY` of that, or one after `RECOVERIES` replacements,
    /// fails for good whatever the replacement answered in between, so a
    /// model that cannot keep up never loops.
    fn timed_out(&mut self, keyboard: &mut Keyboard, now: Instant) {
        if self.recoveries >= RECOVERIES
            || self
                .recovered
                .is_some_and(|at| now.duration_since(at) < RECOVERY)
        {
            self.fail(keyboard);
            return;
        }
        self.discard(keyboard, false);
        self.recovered = Some(now);
        self.recoveries += 1;
        keyboard.prediction_loading = true;
        self.interrupt();
        self.generation = self.generation.wrapping_add(1);
        self.last = None;
    }
    fn fail(&mut self, keyboard: &mut Keyboard) {
        self.failed = true;
        self.discard(keyboard, true);
    }
    /// Kills and reaps the worker and fails an acceptance waiting on it.
    fn discard(&mut self, keyboard: &mut Keyboard, failed: bool) {
        self.client = None;
        self.edit.clear();
        self.outstanding = None;
        keyboard.predictions(None, failed);
        if self.accepting || self.accept.is_some() {
            keyboard.failed();
        }
        self.accept = None;
        self.accepting = false;
    }
}
thread_local! { static SERVICE: RefCell<Service> = RefCell::new(Service::default()); }
thread_local! { static SPARE: RefCell<Option<Client>> = const { RefCell::new(None) }; }
// 0 = idle, 1 = starting, 2 = running. A failed or disabled hook can retry.
static KEYBOARD_ACTIVITY: AtomicU8 = AtomicU8::new(0);

fn claim_keyboard_activity_start(state: &AtomicU8, healthy: bool) -> bool {
    if healthy {
        return false;
    }
    let _ = state.compare_exchange(2, 0, Ordering::SeqCst, Ordering::SeqCst);
    state
        .compare_exchange(0, 1, Ordering::SeqCst, Ordering::SeqCst)
        .is_ok()
}

pub(crate) fn set_captured_keys(ignored: &[String]) {
    activity::set_ignored(
        ignored
            .iter()
            .filter_map(|name| crate::switch_input::prediction_key_code(name))
            .collect(),
    );
}
pub fn start_keyboard_activity() {
    if claim_keyboard_activity_start(&KEYBOARD_ACTIVITY, activity::snapshot().1) {
        std::thread::spawn(move || {
            let started = activity::start();
            if !started {
                // Avoid a busy retry loop while native input access is unavailable.
                std::thread::sleep(Duration::from_secs(1));
            }
            KEYBOARD_ACTIVITY.store(if started { 2 } else { 0 }, Ordering::SeqCst);
        });
    }
}

pub fn keyboard_input_context() -> Option<crate::scan_keyboard::TypingContext> {
    let (epoch, healthy) = activity::snapshot();
    if !healthy {
        return None;
    }
    let foreground = crate::scan_host::foreground().ok()?;
    (foreground != 0).then_some(crate::scan_keyboard::TypingContext {
        foreground,
        activity: epoch,
    })
}
/// End prediction: the worker, its private text context and any spare
/// worker are killed and reaped.
pub fn stop() {
    SERVICE.with(|s| *s.borrow_mut() = Service::default());
    SPARE.with(|s| *s.borrow_mut() = None);
    // The next scan session loads the model again before the keyboard opens.
    PRELOADED.with(|p| p.set(false));
}
/// Keep the worker's text until typing moves or scanning ends.
/// An acceptance already sent must never type on reopening.
pub fn close() {
    SERVICE.with(|slot| {
        let mut service = slot.borrow_mut();
        if service.failed || service.accepting || service.client.is_none() {
            *service = Service::default();
            return;
        }
        service.accept = None;
        service.case = None;
        service.panel = false;
        service.recovered = None;
        service.recoveries = 0;
    });
}
thread_local! {
    /// Whether this scan session has tried to start a worker before the
    /// keyboard was first opened. Tried once per session, so a runtime that
    /// cannot start is not restarted over and over while nobody is typing.
    static PRELOADED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// Starts a spare worker so the first keyboard open finds the model loaded.
fn preload(app: &AppHandle) {
    if PRELOADED.with(|p| p.replace(true)) || SERVICE.with(|s| s.borrow().client.is_some()) {
        return;
    }
    let Ok(runtime) = runtime_folder(app) else {
        return;
    };
    SPARE.with(|s| *s.borrow_mut() = Client::start(&runtime).ok());
}
/// Restart only prediction. The keyboard and its scan session remain open,
/// while the old worker and its private text context are discarded.
pub fn retry() {
    let kept = SERVICE.with(|s| {
        let mut s = s.borrow_mut();
        s.interrupt();
        (
            std::mem::take(&mut s.shape),
            s.beyond,
            s.held,
            s.epoch,
            s.target,
        )
    });
    stop();
    SERVICE.with(|s| {
        let mut s = s.borrow_mut();
        (s.shape, s.beyond, s.held, s.epoch, s.target) = kept;
        // Tells the new worker if suggestions are held.
        s.reset = true;
    });
}
/// Only typing from an open prediction panel belongs to its word context.
/// Shortcuts and navigation retain the normal panel reset behaviour.
pub fn panel_edit(request: &crate::point_workflow::Request) -> Option<Edit> {
    use crate::{key_press::Key as Pressed, point_workflow::Request as Action};
    if !SERVICE.with(|slot| slot.borrow().panel) {
        return None;
    }
    match request {
        Action::Text(text) => Some(Edit::Append(text.clone())),
        Action::Press(press) => match press.keys() {
            [Pressed::Character(c)] => Some(Edit::Append(c.to_ascii_lowercase().to_string())),
            [Pressed::Named("Shift"), Pressed::Character(c)] if c.is_ascii_alphabetic() => {
                Some(Edit::Append(c.to_ascii_uppercase().to_string()))
            }
            [Pressed::Named("Space")] => Some(Edit::Append(" ".into())),
            [Pressed::Named("Backspace")] => Some(Edit::Backspace),
            _ => None,
        },
        _ => None,
    }
}
pub fn record_panel(edit: Edit, success: bool, scope: InputScope) {
    record_edit(edit, false, success, scope);
}
pub fn record(stroke: Stroke, success: bool, scope: InputScope) {
    SERVICE.with(|s| {
        let mut s = s.borrow_mut();
        s.outdate();
        s.observe(activity::snapshot(), scope.foreground);
        s.stroke(stroke, success, scope.undisturbed());
    });
}
pub fn record_punctuation(mark: char, removed_space: bool, success: bool, scope: InputScope) {
    record_edit(
        Edit::Append(format!("{mark} ")),
        removed_space,
        success,
        scope,
    );
}
fn record_edit(edit: Edit, removed_space: bool, success: bool, scope: InputScope) {
    SERVICE.with(|s| {
        let mut s = s.borrow_mut();
        s.outdate();
        s.observe(activity::snapshot(), scope.foreground);
        s.outdated |= s.panel;
        let unchanged = scope.undisturbed();
        if success && unchanged {
            if removed_space {
                s.typed(Edit::Backspace);
            }
            s.typed(edit);
        } else if unchanged {
            s.interrupt();
        } else {
            s.moved();
        }
    });
}
pub fn inserting() -> bool {
    SERVICE.with(|slot| {
        let service = slot.borrow();
        service.accept.is_some() || service.accepting
    })
}
pub fn select(token: u64, index: usize) -> Result<(), String> {
    SERVICE.with(|s| {
        let mut s = s.borrow_mut();
        // The suggestion was made for the text the worker has now. Input the
        // last poll has not seen, or edits not yet sent, make it stale.
        let scope = InputScope::capture();
        let moved = s.observe(scope.activity, scope.foreground);
        s.outdated |= moved;
        if moved
            || s.reset
            || !s.edit.is_empty()
            || s.failed
            || s.client.is_none()
            || s.accept.is_some()
            || s.accepting
        {
            return Err("Prediction is unavailable.".into());
        }
        s.accept = Some((token, index));
        s.accept_activity = scope.activity;
        Ok(())
    })
}
/// Whether an accepted suggestion may delete typed characters. This covers
/// the time since the suggestion was chosen. Any keyboard or mouse activity not made by
/// Switchify, or an observer that cannot vouch for the interval, refuses the
/// deletion. Appending without deleting keeps its existing checks.
fn may_delete(backspaces: usize, chosen: (u64, bool), now: (u64, bool)) -> bool {
    backspaces == 0 || (chosen.1 && now == chosen)
}
/// Whether typing a suggestion may continue: no keyboard or mouse activity
/// from outside Switchify since it started. An observer that was not
/// running when typing started cannot tell, and does not stop it; one that
/// stops part-way does.
fn still_undisturbed(started: (u64, bool), now: (u64, bool)) -> bool {
    !started.1 || now == started
}

/// The bundled TextSlinger runtime folder. Development builds run from the
/// source tree, where `npm run prediction-model` puts it.
fn runtime_folder(app: &AppHandle) -> Result<PathBuf, ()> {
    let bundled = app
        .path()
        .resolve(
            "resources/textslinger/runtime",
            tauri::path::BaseDirectory::Resource,
        )
        .map_err(|_| ());
    let development = cfg!(debug_assertions)
        .then(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/textslinger/runtime"));
    runtime_resource(bundled, development)
}

/// The first folder holding a runtime manifest.
fn runtime_resource(
    bundled: Result<PathBuf, ()>,
    development: Option<PathBuf>,
) -> Result<PathBuf, ()> {
    bundled
        .ok()
        .filter(|path| path.join("manifest.json").is_file())
        .or_else(|| development.filter(|path| path.join("manifest.json").is_file()))
        .ok_or(())
}

/// A suggestion the worker has made ready to type. `poll` hands it back
/// rather than typing it, because typing takes as long as the text is long
/// and its caller holds the scanner's lock. The caller types it with
/// `type_out` once the scanner is unlocked.
pub struct Insertion {
    generation: u64,
    backspaces: usize,
    text: Option<String>,
    /// Outside activity when the poll that received it began. That poll
    /// found that typing had not moved.
    started: (u64, bool),
    /// The keyboard polled was waiting for a suggestion to be typed.
    awaited: bool,
}
/// What typing an `Insertion` came to, for the keyboard that chose it.
pub struct Inserted {
    awaited: bool,
    /// `None` if it was not typed.
    typed: Option<Typed>,
}
/// A suggestion that was typed in full.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Typed {
    trailing_space: bool,
    contains_letter: bool,
    /// Where it was typed, read once it was known that nothing else had
    /// typed or clicked meanwhile. The keyboard is told later, and whatever
    /// happens before then must not pass for part of this typing.
    context: Option<crate::scan_keyboard::TypingContext>,
}
impl Insertion {
    /// Types the suggestion, checking before each character that it still
    /// goes where it was chosen for. Touches no keyboard: `Inserted::apply`
    /// tells the keyboard afterwards.
    pub fn type_out(self, app: &AppHandle) -> Inserted {
        self.type_when(|| crate::point_scan_ready(app).is_ok())
    }
    /// `type_out`, typing only if `ready` says scanning may use the desktop.
    fn type_when(self, ready: impl FnOnce() -> bool) -> Inserted {
        let Self {
            generation,
            backspaces,
            text,
            started,
            awaited,
        } = self;
        SERVICE.with(|slot| {
            let mut s = slot.borrow_mut();
            s.accepting = false;
            let mut failure = InsertFailure::Untouched;
            let result = if generation == s.generation {
                text.ok_or(()).and_then(|text| {
                    if !ready() {
                        return Err(());
                    }
                    let scope = InputScope::capture();
                    let foreground = s.target;
                    if Some(scope.foreground) != foreground || !scope.unchanged() {
                        let left =
                            foreground.is_some_and(|f| f != scope.foreground) || !scope.unchanged();
                        failure = InsertFailure::classify(false, !left);
                        return Err(());
                    }
                    if !may_delete(backspaces, s.accept_activity, activity::snapshot()) {
                        return Err(());
                    }
                    // A click or key from outside Switchify may have moved
                    // the caret between characters.
                    let undisturbed = || still_undisturbed(started, activity::snapshot());
                    crate::scan_executor::prediction_replace(backspaces, &text, || {
                        scope.unchanged() && undisturbed()
                    })
                    .map_err(|failed| {
                        failure = InsertFailure::classify(failed.changed, scope.unchanged());
                    })?;
                    if !scope.unchanged() {
                        failure = InsertFailure::classify(true, false);
                        return Err(());
                    }
                    if !undisturbed() {
                        failure = InsertFailure::classify(true, true);
                        return Err(());
                    }
                    let typed = Typed {
                        trailing_space: text.ends_with(' '),
                        contains_letter: text.chars().any(char::is_alphabetic),
                        context: keyboard_input_context(),
                    };
                    for _ in 0..backspaces {
                        s.typed(Edit::Backspace);
                    }
                    s.typed(Edit::Append(text));
                    Ok(typed)
                })
            } else {
                Err(())
            };
            s.generation = s.generation.wrapping_add(1);
            s.last = None;
            if result.is_err() {
                s.insert_failed(failure);
                let _ = crate::scan_executor::cleanup();
            }
            Inserted {
                awaited,
                typed: result.ok(),
            }
        })
    }
}
impl Inserted {
    /// Tells the keyboard what became of the suggestion it chose, and asks
    /// the worker for the words that follow. With no keyboard there is no
    /// one to tell, and the next poll asks.
    pub fn apply(self, keyboard: Option<&mut Keyboard>) {
        let Some(keyboard) = keyboard else {
            return;
        };
        // A keyboard that was waiting when the suggestion was polled and is
        // not waiting now was put in its place while the text was typed. It
        // chose nothing, so it has nothing to be told.
        if self.awaited && !keyboard.prediction_pending() {
            return;
        }
        keyboard.predictions(None, false);
        match self.typed {
            Some(typed) => {
                if keyboard.succeeded() {
                    keyboard.prediction_inserted(
                        typed.trailing_space,
                        typed.contains_letter,
                        typed.context,
                    );
                }
            }
            None => keyboard.failed(),
        }
        SERVICE.with(|slot| slot.borrow_mut().request_next(keyboard));
    }
}

/// Keeps the worker and the keyboard's suggestions up to date. Returns a
/// suggestion that is ready to type, for the caller to type and apply.
pub fn poll(
    app: &AppHandle,
    keyboard: Option<&mut Keyboard>,
    enabled: bool,
    panel: bool,
) -> Option<Insertion> {
    if !enabled {
        stop();
        if let Some(keyboard) = keyboard {
            keyboard.predictions(None, false);
        }
        return None;
    }
    let Some(keyboard) = keyboard else {
        close();
        preload(app);
        return None;
    };
    SERVICE.with(|slot| {
        let mut s = slot.borrow_mut();
        s.panel = panel;
        let polled = InputScope::capture();
        let moved = s.observe(polled.activity, polled.foreground);
        if std::mem::take(&mut s.outdated) || moved {
            s.left_suggestions(keyboard);
        }
        s.sync_keyboard(keyboard);
        if s.failed {
            keyboard.predictions(None, true);
            return None;
        }
        if s.client.is_none() {
            s.client = SPARE
                .with(|spare| adopt(&mut spare.borrow_mut()))
                .or_else(|| Client::start(&runtime_folder(app).ok()?).ok());
            if s.client.is_none() {
                s.failed = true;
                keyboard.predictions(None, true);
                return None;
            }
            keyboard.prediction_loading = true;
        }
        if s.response_timed_out(Instant::now()) {
            s.timed_out(keyboard, Instant::now());
            return None;
        }
        let reply = s.client.as_ref().unwrap().replies.try_recv();
        match reply {
            Ok(Ok(response)) => {
                s.outstanding = None;
                match response {
                    Response::Suggestions {
                        generation,
                        batch,
                        revision,
                        status,
                    } => {
                        s.received_suggestions(
                            keyboard,
                            generation,
                            revision,
                            batch.map(|batch| *batch),
                            status,
                        );
                    }
                    Response::Insert {
                        generation,
                        backspaces,
                        text,
                    } => {
                        // Nothing more is asked of the worker until this
                        // has been typed and applied.
                        return Some(Insertion {
                            generation,
                            backspaces,
                            text,
                            started: polled.activity,
                            awaited: keyboard.prediction_pending(),
                        });
                    }
                }
            }
            Ok(Err(())) | Err(mpsc::TryRecvError::Disconnected) => {
                s.fail(keyboard);
                return None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
        s.request_next(keyboard);
        None
    })
}

#[cfg(test)]
pub(crate) use tests::{assert_ends_prediction, assert_resumes_prediction};

#[cfg(test)]
mod tests {
    use super::*;

    fn worker_with_unfinished_word() -> u32 {
        let worker = sleeper();
        let held = worker.child.id();
        SERVICE.with(|slot| {
            *slot.borrow_mut() = Service {
                client: Some(worker),
                ..service("hel")
            };
        });
        held
    }

    pub(crate) fn assert_ends_prediction(end_session: impl FnOnce()) {
        let held = worker_with_unfinished_word();
        close();
        assert!(alive(held));
        end_session();
        assert!(!alive(held));
        SERVICE.with(|slot| assert!(slot.borrow().edit.is_empty()));
    }

    #[test]
    fn retry_discards_failed_worker_state_and_private_edits() {
        stop();
        SERVICE.with(|slot| {
            let mut service = slot.borrow_mut();
            service.failed = true;
            service.generation = 17;
            service.edit.push(Edit::Append("test".into()));
            service.accept = Some((3, 0));
        });
        retry();
        SERVICE.with(|slot| {
            let service = slot.borrow();
            assert!(!service.failed);
            assert_eq!(service.generation, 0);
            assert!(service.edit.is_empty());
            assert!(service.accept.is_none());
            assert!(service.client.is_none());
        });
    }
    #[test]
    fn deleting_needs_an_unbroken_watch_since_the_suggestion_was_chosen() {
        assert!(may_delete(0, (3, false), (9, false)));
        assert!(may_delete(2, (3, true), (3, true)));
        assert!(!may_delete(2, (3, true), (4, true)));
        assert!(!may_delete(2, (3, true), (3, false)));
        assert!(!may_delete(2, (3, false), (3, false)));
    }
    #[test]
    fn typing_a_suggestion_stops_after_outside_input() {
        assert!(still_undisturbed((3, true), (3, true)));
        // A click or key from outside moved the epoch: the caret may move.
        assert!(!still_undisturbed((3, true), (4, true)));
        // The observer stopped part-way and can no longer vouch.
        assert!(!still_undisturbed((3, true), (3, false)));
        // It was never running, so typing carries on as before.
        assert!(still_undisturbed((3, false), (9, false)));
    }
    #[test]
    fn activity_observer_retries_after_failure_or_lost_hook() {
        let state = AtomicU8::new(0);
        assert!(claim_keyboard_activity_start(&state, false));
        assert!(!claim_keyboard_activity_start(&state, false));
        state.store(0, Ordering::SeqCst); // first hook attempt failed
        assert!(claim_keyboard_activity_start(&state, false));
        state.store(2, Ordering::SeqCst); // second hook started
        assert!(!claim_keyboard_activity_start(&state, true));
        assert!(claim_keyboard_activity_start(&state, false)); // hook later stopped
    }
    #[test]
    fn punctuation_records_the_backspace_and_insert_as_one_successful_edit() {
        stop();
        SERVICE.with(|slot| {
            let mut service = slot.borrow_mut();
            service.typed(Edit::Append(" ".into()));
            service.edit.clear();
        });
        record_punctuation('.', true, true, InputScope::capture());
        SERVICE.with(|slot| {
            let service = slot.borrow();
            assert_eq!(service.edit.len(), 2);
            assert!(matches!(service.edit[0], Edit::Backspace));
            assert!(matches!(service.edit[1], Edit::Append(ref text) if text == ". "));
        });
        record_punctuation('?', true, false, InputScope::capture());
        SERVICE.with(|slot| {
            let service = slot.borrow();
            assert!(service.edit.is_empty());
            assert!(service.reset);
        });
        stop();
    }
    #[test]
    fn closing_discards_only_a_worker_with_an_acceptance_in_flight() {
        for accepting in [false, true] {
            let worker = sleeper();
            let held = worker.child.id();
            SERVICE.with(|slot| {
                *slot.borrow_mut() = Service {
                    client: Some(worker),
                    accepting,
                    ..Default::default()
                };
            });
            close();
            assert_eq!(alive(held), !accepting);
            SERVICE.with(|slot| {
                let s = slot.borrow();
                assert!(!s.accepting);
                assert_eq!(s.client.is_some(), !accepting);
            });
            stop();
        }
    }
    #[test]
    fn suggestions_start_afresh_after_outside_input_or_another_window() {
        // A click, a scroll or a key; then another app.
        for (activity, window) in [((5, true), 1), ((4, true), 2)] {
            for text in ["", "hel", "hello "] {
                let mut s = service(text);
                assert!(!s.observe((4, true), 1));
                let generation = s.generation;
                assert!(s.observe(activity, window));
                assert_ne!(s.generation, generation, "older replies are stale");
                assert!(s.last.is_none(), "the worker is asked at once");
                // First words with nothing typed, then completions as usual.
                assert_eq!(sent(&mut s), "$");
                s.stroke(key('w'), true, true);
                assert!(!s.observe(activity, window));
                assert_eq!(sent(&mut s), "w");
            }
        }
        // It ends a hold too.
        let mut s = service("hel");
        s.observe((4, true), 1);
        s.interrupt();
        assert_eq!(sent(&mut s), "|");
        s.observe((4, true), 2);
        assert_eq!(sent(&mut s), "$");
        // A moment with no window in front is not another window.
        let mut s = service("hel");
        s.observe((4, true), 1);
        assert!(!s.observe((4, true), 0) && !s.observe((4, true), 1));
        assert_eq!(sent(&mut s), "hel");
    }
    #[test]
    fn a_suggestion_for_the_place_left_is_not_typed() {
        let mut keyboard = Keyboard::new(false);
        keyboard.enable_predictions(true);
        let mut s = service("wa");
        s.sync_keyboard(&mut keyboard);
        let (generation, revision) = (s.generation, s.edit_revision);
        let ready = database::Status::Ready;
        s.received_suggestions(
            &mut keyboard,
            generation,
            revision,
            Some(test_batch()),
            ready,
        );
        assert_eq!(keyboard.displayed_prediction(), Some(1));
        s.observe((4, true), 1);
        s.accept = Some((1, 0));
        assert!(s.observe((5, true), 1));
        s.left_suggestions(&mut keyboard);
        assert_eq!(keyboard.displayed_prediction(), None);
        assert!(s.accept.is_none() && keyboard.error);
        // A reply made before the move is not shown.
        s.received_suggestions(
            &mut keyboard,
            generation,
            revision,
            Some(test_batch()),
            ready,
        );
        assert_eq!(keyboard.displayed_prediction(), None);
    }
    #[test]
    fn text_from_before_the_observer_came_back_is_lost() {
        // Inside a word, suggestions wait for the next one.
        for (text, edits) in [("hel", "|"), ("hello ", "$")] {
            let mut s = service(text);
            s.take_edits();
            assert!(!s.observe((5, false), 1));
            assert!(s.observe((6, true), 1));
            assert_eq!((s.known, s.held), (0, edits == "|"));
            assert_eq!(sent(&mut s), edits);
        }
        // With nothing typed, its first start changes nothing.
        let mut s = Service::default();
        assert!(!s.observe((0, false), 1) && !s.observe((1, true), 1));
        assert!(!s.reset);
    }
    #[test]
    fn moving_drops_a_capital_due_in_the_old_place() {
        let mut keyboard = Keyboard::new(false);
        keyboard.enable_predictions(true);
        keyboard.choose(Key::Character('.', '.'));
        assert!(keyboard.succeeded());
        assert!(keyboard.prediction_sentence_start());
        Service::default().left_suggestions(&mut keyboard);
        assert!(!keyboard.prediction_sentence_start());
    }
    #[test]
    fn a_choice_that_finds_typing_moved_is_refused_and_outdates_the_rest() {
        let mut s = service("wa");
        s.client = Some(sleeper());
        s.take_edits();
        // Captured in tests as window 1.
        s.target = Some(2);
        SERVICE.with(|slot| *slot.borrow_mut() = s);
        assert!(select(1, 0).is_err());
        SERVICE.with(|slot| {
            let mut s = slot.borrow_mut();
            assert!(s.outdated && s.accept.is_none());
            assert_eq!(sent(&mut s), "$");
        });
        stop();
    }
    #[test]
    fn a_suggestion_is_refused_until_the_worker_has_the_current_text() {
        for (stale, chosen) in [(false, true), (true, false)] {
            let mut s = service("wa");
            s.client = Some(sleeper());
            s.take_edits();
            if stale {
                s.typed(Edit::Append("t".into()));
            }
            SERVICE.with(|slot| *slot.borrow_mut() = s);
            assert_eq!(select(1, 0).is_ok(), chosen);
            // Chosen, or refused, the text typed so far is kept.
            SERVICE.with(|slot| assert!(slot.borrow().in_word()));
            stop();
        }
    }
    #[test]
    fn worker_replies_have_two_second_deadline() {
        let now = Instant::now();
        let mut service = Service {
            outstanding: Some(now - Duration::from_secs(7)),
            ..Default::default()
        };
        assert!(service.response_timed_out(now));
        service.outstanding = Some(now - Duration::from_secs(30));
        assert!(service.response_timed_out(now));
        service.outstanding = Some(now - Duration::from_secs(1));
        assert!(!service.response_timed_out(now));
        service.outstanding = Some(now - Duration::from_secs(2));
        assert!(service.response_timed_out(now));
        service.outstanding = None;
        assert!(!service.response_timed_out(now));
    }
    #[test]
    fn only_successful_supported_edits_enter_the_buffer() {
        stop();
        let stroke = Stroke {
            key: Key::Character('a', 'A'),
            modifiers: [false; 4],
            caps: false,
        };
        record(stroke, true, InputScope::capture());
        SERVICE.with(|s| {
            let s = s.borrow();
            assert_eq!(s.edit_revision, 1);
            assert!(matches!(&s.edit[0], Edit::Append(text) if text == "a"));
        });
        record(stroke, false, InputScope::capture());
        SERVICE.with(|s| {
            let mut s = s.borrow_mut();
            assert!(s.edit.is_empty());
            assert!(s.reset);
            assert!(matches!(s.take_edits()[0], Edit::Reset));
        });
        record(
            Stroke {
                key: Key::Named("ArrowLeft"),
                ..stroke
            },
            true,
            InputScope::capture(),
        );
        SERVICE.with(|s| assert!(s.borrow().reset));
        stop();
    }
    #[test]
    fn one_missed_deadline_replaces_the_worker_and_a_second_fails() {
        let mut keyboard = Keyboard::new(false);
        let mut service = Service {
            client: Some(sleeper()),
            outstanding: Some(Instant::now()),
            edit_revision: 1,
            edit: vec![Edit::Append("test".into())],
            ..Default::default()
        };
        let now = Instant::now();
        let held = service.client.as_ref().unwrap().child.id();
        assert!(alive(held));
        service.timed_out(&mut keyboard, now);
        assert!(service.client.is_none() && !alive(held));
        assert!(!service.failed && service.reset);
        assert!(service.edit.is_empty() && service.outstanding.is_none());
        assert!(!keyboard.error);
        // Whatever the replacement answers, a second miss soon after fails.
        service.received_suggestions(
            &mut keyboard,
            service.generation,
            1,
            Some(test_batch()),
            database::Status::Ready,
        );
        assert!(!keyboard.prediction_loading);
        service.client = Some(sleeper());
        let held = service.client.as_ref().unwrap().child.id();
        service.timed_out(&mut keyboard, now + RECOVERY - Duration::from_secs(1));
        assert!(service.client.is_none() && !alive(held));
        assert!(service.failed);

        // A stall long after the last one is recovered from again, but one
        // keyboard only gets so many replacements.
        let mut service = Service {
            recovered: Some(now),
            recoveries: 1,
            ..Default::default()
        };
        service.timed_out(&mut keyboard, now + RECOVERY);
        assert!(!service.failed && keyboard.prediction_loading);
        assert_eq!(service.recovered, Some(now + RECOVERY));
        assert_eq!(service.recoveries, RECOVERIES);
        service.timed_out(&mut keyboard, now + RECOVERY * 10);
        assert!(service.failed);
    }
    #[test]
    fn a_missed_deadline_fails_the_acceptance_waiting_on_it() {
        for (accepting, accept) in [(true, None), (false, Some((1, 0)))] {
            let mut keyboard = Keyboard::new(false);
            let mut service = Service {
                client: Some(sleeper()),
                outstanding: Some(Instant::now()),
                accepting,
                accept,
                ..Default::default()
            };
            service.timed_out(&mut keyboard, Instant::now());
            assert!(keyboard.error);
            assert!(!service.failed && !service.accepting && service.accept.is_none());
            assert!(service.client.is_none());
        }
    }
    fn key(c: char) -> Stroke {
        Stroke {
            key: Key::Character(c, c.to_ascii_uppercase()),
            modifiers: [false; 4],
            caps: false,
        }
    }
    fn named(name: &'static str) -> Stroke {
        Stroke {
            key: Key::Named(name),
            ..key('a')
        }
    }
    fn test_batch() -> worker::Batch {
        worker::Batch {
            token: 1,
            words: crate::prediction::slots(["water"]),
        }
    }
    /// A keyboard that has chosen the first suggestion and waits for it.
    fn keyboard_awaiting_a_suggestion() -> Keyboard {
        let mut keyboard = Keyboard::new(false);
        keyboard.enable_predictions(true);
        keyboard.predictions(Some(test_batch()), false);
        assert!(keyboard.choose_prediction(0).is_some());
        assert!(keyboard.prediction_pending());
        keyboard
    }
    #[test]
    fn a_suggestion_that_cannot_be_typed_leaves_the_service_ready_for_the_next() {
        // What stops it before anything is typed: an older reply, a worker
        // that had no text for it, and a desktop scanning may not use.
        let cases: [(&str, u64, Option<&str>, bool); 3] = [
            ("an older reply", 16, Some("water "), true),
            ("no text", 17, None, true),
            ("not ready", 17, Some("water "), false),
        ];
        for (case, generation, text, ready) in cases {
            SERVICE.with(|slot| {
                *slot.borrow_mut() = Service {
                    generation: 17,
                    accepting: true,
                    last: Some(Instant::now()),
                    ..service("wa")
                };
            });
            assert!(inserting(), "{case}");
            let insertion = Insertion {
                generation,
                backspaces: 2,
                text: text.map(str::to_owned),
                started: (4, true),
                awaited: true,
            };
            let mut asked = false;
            let inserted = insertion.type_when(|| {
                asked = true;
                ready
            });
            assert_eq!(inserted.typed, None, "{case}");
            assert!(inserted.awaited, "{case}");
            // Only a current reply with text gets as far as asking.
            assert_eq!(asked, generation == 17 && text.is_some(), "{case}");
            assert!(!inserting(), "{case}");
            SERVICE.with(|slot| {
                let s = slot.borrow();
                // Replies to anything asked before this are now stale, and
                // the next query is not held back.
                assert_eq!(s.generation, 18, "{case}");
                assert_eq!(s.last, None, "{case}");
                // Nothing was typed, so the word is as it was but no longer
                // tracked for the suggestions that were showing.
                assert!(s.held, "{case}");
            });
        }
        stop();
    }
    /// A window and a count of outside activity that no test run reads from
    /// the machine.
    const WINDOW_TYPED_IN: crate::scan_keyboard::TypingContext =
        crate::scan_keyboard::TypingContext {
            foreground: 41,
            activity: u64::MAX - 6,
        };
    /// A word with a space after it, typed in `context`.
    fn typed_in(context: Option<crate::scan_keyboard::TypingContext>) -> Typed {
        Typed {
            trailing_space: true,
            contains_letter: true,
            context,
        }
    }
    #[test]
    fn the_keyboard_that_chose_a_suggestion_is_told_what_became_of_it() {
        stop();
        // Typed: the keyboard completes its choice and scans on.
        let mut keyboard = keyboard_awaiting_a_suggestion();
        Inserted {
            awaited: true,
            typed: Some(typed_in(Some(WINDOW_TYPED_IN))),
        }
        .apply(Some(&mut keyboard));
        assert!(!keyboard.prediction_pending());
        assert!(!keyboard.error);
        assert_eq!(keyboard.prediction_word(0), None);
        // The space after the word is the keyboard's where the typing was
        // checked, not wherever the caret is by the time it is told.
        assert_eq!(keyboard.owned_space(), Some(WINDOW_TYPED_IN));
        assert_ne!(keyboard_input_context(), Some(WINDOW_TYPED_IN));
        // Typed where nothing could vouch for it: the space is not kept.
        let mut keyboard = keyboard_awaiting_a_suggestion();
        Inserted {
            awaited: true,
            typed: Some(typed_in(None)),
        }
        .apply(Some(&mut keyboard));
        assert!(!keyboard.error);
        assert_eq!(keyboard.owned_space(), None);
        // A word with no space after it leaves none to own.
        let mut keyboard = keyboard_awaiting_a_suggestion();
        Inserted {
            awaited: true,
            typed: Some(Typed {
                trailing_space: false,
                ..typed_in(Some(WINDOW_TYPED_IN))
            }),
        }
        .apply(Some(&mut keyboard));
        assert_eq!(keyboard.owned_space(), None);
        // Not typed: it says so and waits for Select.
        let mut keyboard = keyboard_awaiting_a_suggestion();
        Inserted {
            awaited: true,
            typed: None,
        }
        .apply(Some(&mut keyboard));
        assert!(!keyboard.prediction_pending());
        assert!(keyboard.error);
        stop();
    }
    #[test]
    fn a_keyboard_put_in_place_while_a_suggestion_was_typed_is_told_nothing() {
        stop();
        for typed in [Some(typed_in(Some(WINDOW_TYPED_IN))), None] {
            // The keyboard polled was waiting. This one never chose anything.
            let mut keyboard = Keyboard::new(false);
            keyboard.enable_predictions(true);
            keyboard.predictions(Some(test_batch()), false);
            Inserted {
                awaited: true,
                typed,
            }
            .apply(Some(&mut keyboard));
            assert!(!keyboard.error, "{typed:?}");
            assert_eq!(keyboard.prediction_word(0), Some("water"), "{typed:?}");
            // With no keyboard at all there is no one to tell.
            Inserted {
                awaited: true,
                typed,
            }
            .apply(None);
        }
        // A reply for a suggestion no keyboard was waiting for is a failure
        // the keyboard showing is told of, as it was before.
        let mut keyboard = Keyboard::new(false);
        keyboard.enable_predictions(true);
        Inserted {
            awaited: false,
            typed: None,
        }
        .apply(Some(&mut keyboard));
        assert!(keyboard.error);
        stop();
    }
    #[test]
    fn returning_to_letters_requests_words_and_rejects_late_replies() {
        use crate::scan_keyboard::Page;
        let mut keyboard = Keyboard::new(false);
        keyboard.enable_predictions(true);
        let mut s = service("wa");
        s.sync_keyboard(&mut keyboard);
        for (hide, show) in [
            (
                vec![Key::Modifier(1), Key::Modifier(2)],
                vec![
                    Key::Modifier(1),
                    Key::Modifier(1),
                    Key::Modifier(2),
                    Key::Modifier(2),
                ],
            ),
            (
                vec![Key::Page(Page::Functions)],
                vec![Key::Page(Page::Letters)],
            ),
            (vec![Key::Dock], vec![Key::Back]),
        ] {
            let reply = |s: &mut Service, keyboard: &mut Keyboard, generation| {
                s.received_suggestions(
                    keyboard,
                    generation,
                    s.edit_revision,
                    Some(test_batch()),
                    database::Status::Ready,
                );
            };
            let visible = s.generation;
            reply(&mut s, &mut keyboard, visible);
            assert_eq!(keyboard.displayed_prediction(), Some(1));
            for key in hide {
                keyboard.choose(key);
                s.sync_keyboard(&mut keyboard);
            }
            let hidden = s.generation;
            reply(&mut s, &mut keyboard, hidden);
            assert_eq!(keyboard.displayed_prediction(), None);
            for key in show {
                s.last = Some(Instant::now());
                keyboard.choose(key);
                s.sync_keyboard(&mut keyboard);
            }
            assert!(s.last.is_none());
            reply(&mut s, &mut keyboard, hidden);
            assert_eq!(keyboard.displayed_prediction(), None);
        }
        assert_eq!(sent(&mut s), "wa");
    }
    #[test]
    fn moving_the_caret_or_dictating_invalidates_panel_words() {
        for change in [reset, dictation_toggled] {
            SERVICE.with(|slot| slot.borrow_mut().panel = true);
            change();
            SERVICE.with(|slot| assert!(slot.borrow().outdated));
            close();
        }
    }
    #[test]
    fn only_plain_panel_typing_contributes_to_predictions() {
        use crate::point_workflow::Request as Action;
        let press = |keys: &[&str]| Action::Press(crate::key_press::KeyPress::parse(keys).unwrap());
        assert!(panel_edit(&press(&["A"])).is_none());
        SERVICE.with(|slot| slot.borrow_mut().panel = true);
        let mut service = Service::default();
        for action in [
            press(&["Shift", "W"]),
            press(&["A"]),
            press(&["Backspace"]),
            Action::Text("ord".into()),
            press(&["Space"]),
        ] {
            service.typed(panel_edit(&action).unwrap());
        }
        assert_eq!(sent(&mut service), "Wa<ord ");
        assert!(panel_edit(&press(&["Ctrl", "A"])).is_none());
        assert!(panel_edit(&press(&["ArrowLeft"])).is_none());
        close();
        assert!(panel_edit(&press(&["A"])).is_none());
    }
    pub(super) fn service(text: &str) -> Service {
        let mut service = Service::default();
        // The observer runs before anything is typed.
        service.observe((4, true), 1);
        for c in text.chars() {
            service.stroke(key(c), true, true);
        }
        service
    }
    fn sent(service: &mut Service) -> String {
        service
            .take_edits()
            .into_iter()
            .map(|edit| match edit {
                Edit::Append(text) => text,
                Edit::Backspace => "<".into(),
                Edit::Reset => "|".into(),
                Edit::End => "$".into(),
            })
            .collect()
    }
    #[test]
    fn context_lost_inside_a_word_holds_suggestions_until_the_next_word() {
        let mut s = service("hel");
        s.interrupt();
        assert!(s.held);
        for c in "lo".chars() {
            s.stroke(key(c), true, true);
            assert!(s.held && s.edit.is_empty() && s.reset);
        }
        s.stroke(named("Backspace"), true, true);
        assert!(s.held);
        s.stroke(key(' '), true, true);
        assert!(!s.held);
        assert_eq!(sent(&mut s), "$");
        for c in "wa".chars() {
            s.stroke(key(c), true, true);
        }
        assert_eq!(sent(&mut s), "wa");

        // Punctuation ends the word too, with the space it removes ignored.
        let mut s = service("hel");
        s.interrupt();
        s.typed(Edit::Backspace);
        s.typed(Edit::Append(". ".into()));
        assert!(!s.held);
        assert_eq!(sent(&mut s), "$");
    }
    #[test]
    fn a_failed_suggestion_is_classified_with_focus_leaving_first() {
        use InsertFailure::*;
        assert_eq!(InsertFailure::classify(false, true), Untouched);
        assert_eq!(InsertFailure::classify(true, true), Changed);
        assert_eq!(InsertFailure::classify(false, false), Left);
        assert_eq!(InsertFailure::classify(true, false), Left);
    }
    #[test]
    fn a_suggestion_not_fully_typed_resets_context_by_where_it_stopped() {
        // Nothing typed after a space: suggestions carry on as before.
        let mut s = service("say ");
        s.insert_failed(InsertFailure::Untouched);
        assert!(!s.held);
        // Part of it typed after a space: the caret is now inside a word
        // that was never seen, so suggestions wait for the next one.
        let mut s = service("say ");
        s.insert_failed(InsertFailure::Changed);
        assert!(s.held && s.beyond);
        s.stroke(key(' '), true, true);
        assert!(!s.held);
        // Another window took focus: typing starts fresh there.
        let mut s = service("say hel");
        s.insert_failed(InsertFailure::Left);
        assert!(!s.held && !s.beyond);
        for c in "hi".chars() {
            s.stroke(key(c), true, true);
        }
        assert!(sent(&mut s).ends_with("hi"));
    }
    #[test]
    fn deleting_the_rest_of_the_word_releases_the_hold() {
        let mut s = service("say hel");
        s.interrupt();
        for _ in 0..2 {
            s.stroke(named("Backspace"), true, true);
            assert!(s.held);
        }
        s.stroke(named("Backspace"), true, true);
        assert!(!s.held);
        for c in "hello".chars() {
            s.stroke(key(c), true, true);
        }
        assert_eq!(sent(&mut s), "$hello");
    }
    #[test]
    fn deleting_into_text_the_worker_never_had_holds() {
        // Released by a space, which is then deleted: the caret is back
        // inside the word whose start the worker never saw.
        let mut s = service("hel");
        s.interrupt();
        s.stroke(key(' '), true, true);
        assert!(!s.held);
        s.stroke(named("Backspace"), true, true);
        assert!(s.held);
        s.stroke(key('l'), true, true);
        assert_eq!(sent(&mut s), "|");
        // Text that was there before the keyboard opened.
        let mut s = Service::default();
        s.stroke(named("Backspace"), true, true);
        assert!(s.held);
        // A space typed and deleted again leaves the caret where it was.
        for start in ["End", "Backspace"] {
            let mut s = service("");
            s.stroke(named(start), true, true);
            s.stroke(key(' '), true, true);
            assert!(!s.held);
            s.stroke(named("Backspace"), true, true);
            assert!(s.held, "{start}");
        }
        // Deleting what the worker has is an ordinary edit.
        let mut s = service("hello ");
        s.stroke(named("Backspace"), true, true);
        s.stroke(named("Backspace"), true, true);
        assert!(!s.held);
        assert_eq!(sent(&mut s), "hello <<");
    }
    #[test]
    fn context_lost_between_words_holds_nothing() {
        for text in ["", "hello ", "hello. ", "hello\n"] {
            let mut s = service(text);
            s.interrupt();
            assert!(!s.held, "{text:?}");
            s.stroke(key('w'), true, true);
            assert_eq!(sent(&mut s), "$w");
        }
    }
    #[test]
    fn only_a_loss_that_leaves_the_caret_nearby_holds() {
        let shortcut = |key: Stroke| Stroke {
            modifiers: [false, true, false, false],
            ..key
        };
        // A key that failed, whatever it was, and a replaced worker.
        for failed in [key('l'), named("Enter"), named("Tab"), shortcut(key('s'))] {
            let mut s = service("hel");
            s.stroke(failed, false, true);
            assert!(s.held && s.reset, "{failed:?}");
        }
        let mut s = service("hel");
        s.timed_out(&mut Keyboard::new(false), Instant::now());
        assert!(s.held && !s.failed);
        // A shortcut holds inside a word only.
        let mut s = service("hel");
        s.stroke(shortcut(key('s')), true, true);
        assert!(s.held);
        let mut s = service("hello ");
        s.stroke(shortcut(key('a')), true, true);
        assert!(!s.held && s.reset);
        assert_eq!(sent(&mut s), "$");
        // A navigation key lands in text never seen, so it always holds.
        for name in ["ArrowLeft", "ArrowUp", "Home", "End", "Delete"] {
            let mut s = service("hello ");
            s.stroke(named(name), true, true);
            assert!(s.held, "{name}");
            s.stroke(key(' '), true, true);
            assert!(!s.held);
        }
        // Another window, a new line and outside input hold nothing.
        let mut s = service("hel");
        s.stroke(key('l'), true, false);
        assert!(!s.held && s.reset && !s.in_word());
        // A new line or field finishes the text, so its last word is complete.
        for name in ["Enter", "Tab"] {
            let mut s = service("hel");
            s.stroke(named(name), true, true);
            assert!(!s.held && !s.in_word() && s.known == 0);
            assert!(matches!(s.edit.last(), Some(Edit::End)));
        }
        let mut s = service("hel");
        s.observe((4, true), 1);
        s.observe((4, true), 1);
        assert!(s.in_word());
        s.observe((5, true), 1);
        s.interrupt();
        assert!(!s.held);
        // Outside input also ends a hold: the caret may be anywhere now.
        let mut s = service("hel");
        s.observe((4, true), 1);
        s.interrupt();
        s.observe((5, true), 1);
        assert!(!s.held);
        // An observer that is not running cannot say anything happened,
        // and the epoch it starts again at is its own doing.
        let mut s = service("hel");
        s.observe((4, true), 1);
        s.interrupt();
        s.observe((5, false), 1);
        s.observe((6, true), 1);
        assert!(s.held);
        s.observe((7, true), 1);
        assert!(!s.held);
    }
    #[test]
    fn dictation_forgets_the_typed_text_and_holds_until_a_word_ends() {
        stop();
        let scope = InputScope::capture();
        for c in "Dear Jo".chars() {
            record(key(c), true, scope);
        }
        let generation = SERVICE.with(|slot| slot.borrow().generation);
        // Words are dictated after "Jo", out of sight.
        dictation_toggled();
        SERVICE.with(|slot| {
            let s = slot.borrow();
            assert!(s.held && s.reset && s.edit.is_empty());
            assert_eq!((s.known, s.shape.len()), (0, 0));
            assert_ne!(s.generation, generation, "older suggestions are stale");
            assert!(s.accept.is_none() && s.last.is_none());
        });
        // A letter typed now joins unseen text: nothing reaches the worker,
        // so no suggestion can delete what was dictated.
        record(key('e'), true, scope);
        SERVICE.with(|slot| {
            let s = slot.borrow();
            assert!(s.held && s.edit.is_empty() && s.known == 0);
        });
        // A space ends the word, and suggestions start afresh from there.
        record(key(' '), true, scope);
        record(key('t'), true, scope);
        SERVICE.with(|slot| {
            let s = slot.borrow();
            assert!(!s.held);
            assert_eq!(s.known, 1, "only what was typed after the space");
        });
        // Stopping dictation forgets again.
        dictation_toggled();
        SERVICE.with(|slot| assert!(slot.borrow().held && slot.borrow().known == 0));
        stop();
    }
    #[test]
    fn failed_punctuation_holds_inside_a_word() {
        stop();
        for c in "hel".chars() {
            record(key(c), true, InputScope::capture());
        }
        record_punctuation('.', false, false, InputScope::capture());
        SERVICE.with(|slot| {
            let s = slot.borrow();
            assert!(s.held && s.edit.is_empty() && s.reset);
        });
        stop();
    }
    #[test]
    fn retry_keeps_the_hold_and_discards_everything_else() {
        stop();
        SERVICE.with(|slot| *slot.borrow_mut() = service("say hel"));
        retry();
        SERVICE.with(|slot| {
            let s = slot.borrow();
            assert!(s.held && s.edit.is_empty() && s.reset);
            assert_eq!((s.generation, s.known, s.shape.len()), (0, 0, 7));
        });
        retry();
        SERVICE.with(|slot| assert!(slot.borrow().held));
        stop();
        SERVICE.with(|slot| {
            let s = slot.borrow();
            assert!(!s.held && s.shape.is_empty());
        });
    }
    #[test]
    fn the_word_shape_holds_no_text_and_stays_bounded() {
        let mut s = service("it's 4pm");
        assert_eq!(s.shape, [true, true, true, true, false, true, true, true]);
        s.typed(Edit::Append("a ".repeat(400)));
        assert_eq!(s.shape.len(), 512);
        assert_eq!(s.known, 512);
        // What slid off the start is remembered as the text underneath.
        assert!(!s.beyond);
        s.typed(Edit::Append("b".into()));
        assert!(s.beyond);
    }
    #[test]
    fn invalid_edit_acknowledgements_fail_closed() {
        let mut service = Service {
            edit_revision: 3,
            acknowledged_revision: 2,
            ..Default::default()
        };
        let mut keyboard = Keyboard::new(false);
        service.received_suggestions(&mut keyboard, 0, 4, None, database::Status::Ready);
        assert!(service.failed);
    }

    #[test]
    fn runtime_resolution_supports_transferred_bundles_and_unbundled_development() {
        let root = std::env::temp_dir().join(format!("switchify-runtime-{}", std::process::id()));
        let bundled = root.join("bundled");
        let source = root.join("source");
        for folder in [&bundled, &source] {
            std::fs::create_dir_all(folder).unwrap();
            std::fs::write(folder.join("manifest.json"), "{}").unwrap();
        }
        assert_eq!(
            runtime_resource(Ok(bundled.clone()), Some(source.clone())),
            Ok(bundled.clone())
        );
        assert_eq!(
            runtime_resource(Ok(bundled.clone()), None),
            Ok(bundled.clone())
        );
        std::fs::remove_file(bundled.join("manifest.json")).unwrap();
        assert_eq!(
            runtime_resource(Ok(bundled.clone()), Some(source.clone())),
            Ok(source.clone())
        );
        assert_eq!(
            runtime_resource(Err(()), Some(source.clone())),
            Ok(source.clone())
        );
        // A folder without a manifest is not a runtime.
        assert_eq!(runtime_resource(Ok(bundled), None), Err(()));
        assert_eq!(runtime_resource(Ok(root.clone()), None), Err(()));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn a_connecting_worker_is_not_sent_requests_until_it_connects() {
        let (connected, pending) = mpsc::sync_channel(1);
        let mut input = Input {
            pipe: None,
            pending: Some(pending),
        };
        assert!(!input.ready());
        let path = std::env::temp_dir().join(format!("switchify-input-{}", std::process::id()));
        connected
            .send(std::fs::File::create(&path).unwrap())
            .unwrap();
        assert!(input.ready());
        assert!(input.write_all(b"ok").is_ok());
        drop(input);
        std::fs::remove_file(path).unwrap();

        // A worker that never connected: ready, so the write fails at once.
        let (connected, pending) = mpsc::sync_channel::<std::fs::File>(1);
        let mut input = Input {
            pipe: None,
            pending: Some(pending),
        };
        drop(connected);
        assert!(input.ready());
        assert!(input.write_all(b"x").is_err());
    }
    #[test]
    fn cancellation_kills_and_reaps_a_blocked_worker() {
        let mut client = sleeper();
        let start = Instant::now();
        assert!(client
            .replies
            .recv_timeout(Duration::from_millis(100))
            .is_err());
        client.terminate();
        assert!(client.child.try_wait().unwrap().is_some());
        assert!(start.elapsed() < Duration::from_secs(3));
    }
    #[test]
    fn terminating_a_worker_also_ends_what_it_started() {
        // A grandchild that inherited the worker's output pipe, as the
        // TextSlinger runtime does. Killing only the worker would leave the
        // reader waiting for EOF until the grandchild exits.
        #[cfg(target_os = "windows")]
        let command = {
            let mut c = Command::new("cmd.exe");
            // Silent, so the reader keeps waiting rather than failing on output.
            c.args([
                "/C",
                "powershell.exe -NoProfile -NonInteractive -Command Start-Sleep -Seconds 30",
            ]);
            c
        };
        #[cfg(target_os = "macos")]
        let command = {
            let mut c = Command::new("/bin/sh");
            c.args(["-c", "/bin/sleep 30; :"]);
            c
        };
        let mut client = Client::spawn(command).expect("fake worker starts");
        std::thread::sleep(Duration::from_millis(500));
        let start = Instant::now();
        client.terminate();
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "terminate waited {:?} for the grandchild",
            start.elapsed()
        );
    }
    fn sleeper() -> Client {
        #[cfg(target_os = "windows")]
        let mut command = {
            let mut c = Command::new("powershell.exe");
            c.args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "Start-Sleep -Seconds 60",
            ]);
            c
        };
        #[cfg(target_os = "macos")]
        let mut command = {
            let mut c = Command::new("/bin/sleep");
            c.arg("60");
            c
        };
        command.stdin(Stdio::piped());
        Client::spawn(command).expect("fake worker starts")
    }
    #[test]
    fn a_waiting_spare_worker_is_adopted_by_the_next_keyboard() {
        let mut slot = Some(sleeper());
        let id = slot.as_ref().unwrap().child.id();
        let mut client = adopt(&mut slot).unwrap();
        assert!(slot.is_none());
        assert_eq!(client.child.id(), id);
        assert!(client.child.try_wait().unwrap().is_none());
    }
    #[test]
    fn a_spare_worker_that_exited_is_not_adopted() {
        let mut slot = Some(sleeper());
        let child = &mut slot.as_mut().unwrap().child;
        child.kill().unwrap();
        wait_for_exit(child);
        assert!(adopt(&mut slot).is_none());
    }
    /// Waits until the worker has exited, without reaping it.
    fn wait_for_exit(child: &mut Process) {
        let until = Instant::now() + Duration::from_secs(5);
        while !child.exited().unwrap() {
            assert!(Instant::now() < until, "the worker did not exit");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    #[test]
    fn terminating_again_does_nothing() {
        let mut client = sleeper();
        client.terminate();
        assert!(client.ended);
        assert!(client.child.try_wait().unwrap().is_some());
        // A second run would join and clear this reader; one that returns
        // at once, as `Drop` needs after an explicit call, leaves it.
        client.reader = Some(std::thread::spawn(|| ()));
        client.terminate();
        let reader = client.reader.take();
        assert!(reader.is_some());
        reader.unwrap().join().unwrap();
    }
    /// Whether any process, a zombie included, has this pid.
    #[cfg(target_os = "macos")]
    fn pid_taken(pid: u32) -> bool {
        let output = Command::new("/bin/ps")
            .args(["-o", "pid=", "-p", &pid.to_string()])
            .output()
            .unwrap();
        String::from_utf8_lossy(&output.stdout).trim() == pid.to_string()
    }
    #[cfg(target_os = "macos")]
    #[test]
    fn an_exited_worker_keeps_its_group_id_until_terminated() {
        let mut client = sleeper();
        let pid = client.child.id();
        client.child.kill().unwrap();
        wait_for_exit(&mut client.child);
        // Checking again still finds it exited: the first check did not reap it.
        assert!(client.child.exited().unwrap());
        assert!(pid_taken(pid), "the exited worker still holds its pid");
        client.terminate();
        assert!(client.child.try_wait().unwrap().is_some());
    }
    /// Whether the fake worker with this id is running. The image name is
    /// matched too, so a reused id on another program does not count.
    fn alive(pid: u32) -> bool {
        #[cfg(target_os = "windows")]
        let (output, image) = (
            Command::new("tasklist")
                .args(["/NH", "/FI", &format!("PID eq {pid}")])
                .output(),
            "powershell",
        );
        #[cfg(target_os = "macos")]
        let (output, image) = (
            Command::new("/bin/ps")
                .args(["-o", "pid=", "-o", "comm=", "-p", &pid.to_string()])
                .output(),
            "sleep",
        );
        let listed = String::from_utf8_lossy(&output.unwrap().stdout).to_lowercase();
        listed.contains(image) && listed.split_whitespace().any(|w| w == pid.to_string())
    }
    pub(crate) fn assert_resumes_prediction(pause: impl FnOnce()) {
        let held = worker_with_unfinished_word();
        SERVICE.with(|slot| {
            slot.borrow_mut().accept = Some((1, 0));
            slot.borrow_mut().sync_keyboard(&mut Keyboard::new(false));
            slot.borrow_mut().outstanding = Some(Instant::now() - Duration::from_secs(5));
        });
        pause();
        SERVICE.with(|slot| {
            let mut s = slot.borrow_mut();
            let old_generation = s.generation;
            s.sync_keyboard(&mut Keyboard::new(false));
            assert_ne!(s.generation, old_generation);
            assert!(!s.response_timed_out(Instant::now()));
            assert!(alive(held));
            assert!(s.accept.is_none());
            assert!(s.in_word());
            s.stroke(named("Enter"), true, true);
            assert_eq!(sent(&mut s), "hel$");
            assert!(!s.in_word());
        });
        stop();
        assert!(!alive(held));
    }
    #[test]
    fn closing_keeps_the_worker_and_unfinished_word_until_enter() {
        assert_resumes_prediction(|| {
            // Both the close request and the polls between opens call close.
            close();
            close();
        });
    }
    #[test]
    fn closing_without_a_working_worker_starts_no_spare_and_stop_kills_one() {
        stop();
        SERVICE.with(|slot| {
            *slot.borrow_mut() = Service {
                failed: true,
                generation: 4,
                ..Default::default()
            };
        });
        close();
        SERVICE.with(|slot| assert_eq!(slot.borrow().generation, 0));
        SPARE.with(|slot| assert!(slot.borrow().is_none()));
        // Closing again keeps a spare that is waiting; ending prediction kills it.
        SPARE.with(|slot| *slot.borrow_mut() = Some(sleeper()));
        close();
        SPARE.with(|slot| assert!(slot.borrow().is_some()));
        stop();
        SPARE.with(|slot| assert!(slot.borrow().is_none()));
    }
    #[test]
    fn bounded_private_frames_reject_invalid_lengths() {
        assert!(
            worker::receive::<Request>(&mut std::io::Cursor::new(u32::MAX.to_le_bytes())).is_err()
        );
        assert!(worker::receive::<Request>(&mut std::io::Cursor::new([0u8; 4])).is_err());
    }

    #[test]
    fn each_scan_session_preloads_again() {
        PRELOADED.with(|p| p.set(true));
        SPARE.with(|slot| *slot.borrow_mut() = Some(sleeper()));
        stop();
        assert!(!PRELOADED.with(std::cell::Cell::get));
        SPARE.with(|slot| assert!(slot.borrow().is_none()));
    }

    #[test]
    fn words_learned_by_an_earlier_version_are_deleted_with_their_journals() {
        let dir = std::env::temp_dir().join(format!("switchify-learned-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("personal.sqlite");
        let files = ["", "-journal", "-wal", "-shm", ".forget"].map(|suffix| {
            let file = PathBuf::from(format!("{}{suffix}", path.display()));
            std::fs::write(&file, b"learned").unwrap();
            file
        });
        assert!(delete_learned_words_at(&path));
        assert!(files.iter().all(|file| !file.exists()));
        // Nothing left to delete is not a failure.
        assert!(delete_learned_words_at(&path));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
