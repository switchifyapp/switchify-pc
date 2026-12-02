//! Starts a worker copy of this executable and connects to it.
//!
//! Release builds carry a UIAccess manifest. Windows refuses to create a
//! UIAccess process with `CreateProcess` unless the caller is elevated
//! (`ERROR_ELEVATION_REQUIRED`), so on a standard account, or an
//! administrator account without elevation, a worker started that way
//! never runs. The Shell starts it through the AppInfo service instead,
//! which grants UIAccess without elevation.
//!
//! A Shell launch cannot hand the worker inherited pipes, so the worker
//! connects to two named pipes instead, one for each direction. Each pipe
//! has an unguessable name, one instance, refuses remote clients, only
//! lets the current user and SYSTEM open it, and is accepted only from the
//! process that was started. The worker accepts only pipes served by the
//! process named on its command line.
use std::{
    ffi::{OsStr, OsString},
    fs::File,
    io,
    os::windows::{
        ffi::OsStrExt,
        io::{FromRawHandle, RawHandle},
    },
    sync::{Arc, Condvar, Mutex},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{
        CloseHandle, DuplicateHandle, GetLastError, LocalFree, DUPLICATE_SAME_ACCESS,
        ERROR_PIPE_CONNECTED, ERROR_PIPE_LISTENING, FILETIME, GENERIC_READ, GENERIC_WRITE, HANDLE,
        INVALID_HANDLE_VALUE, STILL_ACTIVE, WAIT_OBJECT_0,
    },
    Security::{
        Authorization::{
            ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
            SDDL_REVISION_1,
        },
        GetTokenInformation, TokenUIAccess, TokenUser, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES,
        TOKEN_QUERY, TOKEN_USER,
    },
    Storage::FileSystem::{
        CreateFileW, FILE_FLAG_FIRST_PIPE_INSTANCE, OPEN_EXISTING, PIPE_ACCESS_DUPLEX,
        SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT,
    },
    System::{
        Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE},
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
            TH32CS_SNAPPROCESS,
        },
        Pipes::{
            ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeClientProcessId,
            GetNamedPipeServerProcessId, SetNamedPipeHandleState, PIPE_NOWAIT, PIPE_READMODE_BYTE,
            PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
        },
        Threading::{
            GetCurrentProcess, GetCurrentProcessId, GetExitCodeProcess, GetProcessId,
            GetProcessTimes, OpenProcess, OpenProcessToken, QueryFullProcessImageNameW,
            TerminateProcess, WaitForSingleObject, INFINITE, PROCESS_NAME_WIN32,
            PROCESS_QUERY_LIMITED_INFORMATION,
        },
    },
    UI::{
        Shell::{
            ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS,
            SEE_MASK_NOZONECHECKS, SEE_MASK_NO_CONSOLE, SHELLEXECUTEINFOW,
        },
        WindowsAndMessaging::SW_HIDE,
    },
};

/// Precedes the pipe name and the parent process id on a worker's command line.
pub const PIPE_ARG: &str = "--switchify-pipe";
const BUFFER: u32 = 64 * 1024;
/// Generous: at sign-in, security software may scan the exe before it runs.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// How long the Shell may take to start the worker. AppInfo checks the
/// exe's signature first, which security software can slow at sign-in.
const LAUNCH_TIMEOUT: Duration = Duration::from_secs(20);

/// A started worker process. Dropping it closes the handle but does not end
/// the process: the job it was placed in does that.
pub struct Worker {
    handle: HANDLE,
    id: u32,
}
// SAFETY: `handle` is a process handle, and Win32 process handles may be used and
// closed from any thread. `Worker` owns it exclusively and closes it once, in `Drop`.
unsafe impl Send for Worker {}
// SAFETY: every method takes `&self` and only passes the process handle to
// thread-safe kernel calls (wait, exit code, terminate, duplicate), so shared use is sound.
unsafe impl Sync for Worker {}
impl Worker {
    #[cfg_attr(
        not(test),
        allow(dead_code, reason = "only tests read the worker's process id")
    )]
    pub fn id(&self) -> u32 {
        self.id
    }
    /// The exit code once the worker has ended.
    pub fn try_wait(&self) -> io::Result<Option<u32>> {
        let mut code = 0;
        // SAFETY: `self.handle` is an open process handle owned by this `Worker`, and
        // `code` is a live local the call writes one `u32` into.
        if unsafe { GetExitCodeProcess(self.handle, &mut code) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok((code != STILL_ACTIVE as u32 || self.ended()).then_some(code))
    }
    fn ended(&self) -> bool {
        // SAFETY: `self.handle` is an open process handle owned by this `Worker`; a zero
        // timeout only polls its signalled state.
        unsafe { WaitForSingleObject(self.handle, 0) == WAIT_OBJECT_0 }
    }
    pub fn kill(&self) -> io::Result<()> {
        // SAFETY: `self.handle` is an open process handle owned by this `Worker`, opened by
        // the Shell with full access, which includes PROCESS_TERMINATE.
        if unsafe { TerminateProcess(self.handle, 1) } == 0 {
            let error = io::Error::last_os_error();
            if !self.ended() {
                return Err(error);
            }
        }
        Ok(())
    }
    /// A second handle to the same process, for a thread that waits on it
    /// while this one is used elsewhere.
    pub fn duplicate(&self) -> io::Result<Self> {
        let mut handle = std::ptr::null_mut();
        // SAFETY: GetCurrentProcess takes no arguments and returns a pseudo-handle that
        // needs no closing.
        let current = unsafe { GetCurrentProcess() };
        // SAFETY: `current` is this process's pseudo-handle, `self.handle` is an open handle
        // owned by this `Worker`, and `handle` is a live local that receives the duplicate,
        // which the returned `Worker` then owns and closes.
        if unsafe {
            DuplicateHandle(
                current,
                self.handle,
                current,
                &mut handle,
                0,
                0,
                DUPLICATE_SAME_ACCESS,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            handle,
            id: self.id,
        })
    }
    /// Kills a worker that will not be used, waiting a bounded time for it.
    fn end(&self) {
        let _ = self.kill();
        // SAFETY: `self.handle` is an open process handle owned by this `Worker`.
        unsafe { WaitForSingleObject(self.handle, 5000) };
    }
    pub fn wait(&self) -> io::Result<()> {
        // SAFETY: `self.handle` is an open process handle owned by this `Worker`.
        unsafe { WaitForSingleObject(self.handle, INFINITE) };
        Ok(())
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        // SAFETY: `self.handle` is the process handle this `Worker` owns; `Drop` runs once,
        // so it is closed exactly once.
        unsafe { CloseHandle(self.handle) };
    }
}

/// The parent's ends of a worker's pipes.
pub struct Pipes {
    /// Requests to the worker.
    pub to_worker: File,
    /// Replies from the worker.
    pub from_worker: File,
}

struct Owned(HANDLE);
// SAFETY: `Owned` holds a kernel handle (pipe, token or snapshot) that it alone
// owns; such handles may be used and closed from any thread.
unsafe impl Send for Owned {}
impl Owned {
    fn into_file(self) -> File {
        // SAFETY: `self.0` is an open pipe handle owned by `self`. `File` takes over that
        // ownership, and `forget` below stops `Owned` from closing it as well.
        let file = unsafe { File::from_raw_handle(self.0 as RawHandle) };
        std::mem::forget(self);
        file
    }
}
impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: `self.0` is a handle this `Owned` owns; `into_file` forgets `self` after
        // handing it to `File`, so it is closed at most once.
        unsafe { CloseHandle(self.0) };
    }
}

fn wide(value: &OsStr) -> Vec<u16> {
    value.encode_wide().chain(Some(0)).collect()
}

/// One argument quoted for `CommandLineToArgvW` and the C runtime.
fn quote(arg: &OsStr, out: &mut Vec<u16>) {
    let units: Vec<u16> = arg.encode_wide().collect();
    let plain = !units.is_empty()
        && !units
            .iter()
            .any(|&u| u == ' ' as u16 || u == '\t' as u16 || u == '"' as u16);
    if plain {
        out.extend_from_slice(&units);
        return;
    }
    out.push('"' as u16);
    let mut backslashes = 0;
    for &unit in &units {
        if unit == '\\' as u16 {
            backslashes += 1;
            continue;
        }
        let repeat = if unit == '"' as u16 {
            backslashes * 2 + 1
        } else {
            backslashes
        };
        out.extend(std::iter::repeat_n('\\' as u16, repeat));
        backslashes = 0;
        out.push(unit);
    }
    out.extend(std::iter::repeat_n('\\' as u16, backslashes * 2));
    out.push('"' as u16);
}

fn command_line(args: &[OsString]) -> Vec<u16> {
    let mut out = Vec::new();
    for (index, arg) in args.iter().enumerate() {
        if index > 0 {
            out.push(' ' as u16);
        }
        quote(arg, &mut out);
    }
    out.push(0);
    out
}

/// A security descriptor that lets only the current user and SYSTEM open
/// the pipe. The default one also lets everyone read, so another local
/// user could connect first and stop the worker from starting.
struct OwnerOnly(PSECURITY_DESCRIPTOR);
impl Drop for OwnerOnly {
    fn drop(&mut self) {
        // SAFETY: `self.0` is the descriptor that
        // ConvertStringSecurityDescriptorToSecurityDescriptorW allocated with
        // LocalAlloc; it is freed once, here.
        unsafe { LocalFree(self.0) };
    }
}
fn owner_only() -> io::Result<OwnerOnly> {
    // SAFETY: OpenProcessToken gets this process's pseudo-handle and a live out
    // pointer, and the token is closed by `Owned`. The first GetTokenInformation only
    // reports the size; the second gets a buffer of at least `size` bytes, held in u64s so
    // TOKEN_USER is aligned, and the reference to it is read only after that call succeeds.
    // ConvertSidToStringSidW returns a NUL-terminated string that is scanned up to its NUL,
    // copied, then freed with LocalFree once. `sddl` is NUL-terminated and outlives the
    // descriptor call, which writes into the live local `descriptor`.
    unsafe {
        let mut token = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(io::Error::last_os_error());
        }
        let token = Owned(token);
        let mut size = 0;
        GetTokenInformation(token.0, TokenUser, std::ptr::null_mut(), 0, &mut size);
        // u64 storage keeps TOKEN_USER aligned.
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
        if GetTokenInformation(
            token.0,
            TokenUser,
            buffer.as_mut_ptr().cast(),
            size,
            &mut size,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        let user = &*(buffer.as_ptr() as *const TOKEN_USER);
        let mut sid = std::ptr::null_mut();
        if ConvertSidToStringSidW(user.User.Sid, &mut sid) == 0 {
            return Err(io::Error::last_os_error());
        }
        let length = (0..).take_while(|&i| *sid.add(i) != 0).count();
        let sid_text = String::from_utf16_lossy(std::slice::from_raw_parts(sid, length));
        LocalFree(sid.cast());
        let sddl = wide(OsStr::new(&format!("D:P(A;;GA;;;{sid_text})(A;;GA;;;SY)")));
        let mut descriptor = std::ptr::null_mut();
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            std::ptr::null_mut(),
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(OwnerOnly(descriptor))
    }
}

/// Duplex even though each pipe carries one direction: switching an inbound
/// pipe to blocking needs write access to its attributes.
fn create_pipe(name: &OsStr) -> io::Result<Owned> {
    let security = owner_only()?;
    let attributes = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: security.0,
        bInheritHandle: 0,
    };
    let name = wide(name);
    // SAFETY: `name` is a NUL-terminated UTF-16 string, and `attributes` and the
    // descriptor it points to (`security`) are live locals for the whole call.
    let handle = unsafe {
        CreateNamedPipeW(
            name.as_ptr(),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_NOWAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            BUFFER,
            BUFFER,
            0,
            &attributes,
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    Ok(Owned(handle))
}

/// Waits for the worker to connect, then switches the pipe to blocking.
fn accept(pipe: &Owned, worker: &Worker, deadline: Instant) -> io::Result<()> {
    loop {
        // SAFETY: `pipe.0` is an open pipe handle that `pipe` owns. The pipe is not
        // overlapped, so the OVERLAPPED pointer may be null.
        let connected = unsafe { ConnectNamedPipe(pipe.0, std::ptr::null_mut()) } != 0;
        // SAFETY: GetLastError only reads this thread's last error value.
        let error = unsafe { GetLastError() };
        if connected || error == ERROR_PIPE_CONNECTED {
            break;
        }
        if error != ERROR_PIPE_LISTENING {
            return Err(io::Error::from_raw_os_error(error as i32));
        }
        if worker.ended() {
            return Err(io::Error::other("The worker ended before it connected."));
        }
        if Instant::now() >= deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "The worker did not connect.",
            ));
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let mut client = 0;
    // SAFETY: `pipe.0` is an open pipe handle that `pipe` owns, and `client` is a live
    // local the call writes one `u32` into.
    if unsafe { GetNamedPipeClientProcessId(pipe.0, &mut client) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if client != worker.id {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Another process connected to the worker pipe.",
        ));
    }
    let mode = PIPE_READMODE_BYTE | PIPE_WAIT;
    // SAFETY: `pipe.0` is an open pipe handle that `pipe` owns, `mode` is a live local,
    // and the collection count and timeout are null, as they must be on the server end of a
    // pipe, which this is.
    if unsafe { SetNamedPipeHandleState(pipe.0, &mode, std::ptr::null(), std::ptr::null()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

struct Com(bool);
impl Com {
    fn new() -> Self {
        // SAFETY: the reserved pointer must be null, and the apartment is released by
        // `Drop` on this same thread only when initialisation succeeded.
        let result = unsafe {
            CoInitializeEx(
                std::ptr::null(),
                (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
            )
        };
        Self(result >= 0)
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: `self.0` is true only when CoInitializeEx succeeded, and `Com` is
            // dropped on the thread that created it, so this balances that call.
            unsafe { CoUninitialize() };
        }
    }
}

/// Runs `work` on a thread of its own and waits up to `timeout` for it.
/// If it takes longer, the caller gets an error and whatever `work` later
/// produces is passed to `discard`.
fn on_own_thread<T: Send + 'static>(
    name: &str,
    timeout: Duration,
    work: impl FnOnce() -> io::Result<T> + Send + 'static,
    discard: impl FnOnce(T) + Send + 'static,
) -> io::Result<T> {
    struct State<T> {
        result: Option<io::Result<T>>,
        abandoned: bool,
    }
    let shared = Arc::new((
        Mutex::new(State {
            result: None,
            abandoned: false,
        }),
        Condvar::new(),
    ));
    let theirs = shared.clone();
    std::thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            let result = work();
            let (state, ready) = &*theirs;
            let mut state = state.lock().unwrap_or_else(|p| p.into_inner());
            if state.abandoned {
                drop(state);
                if let Ok(value) = result {
                    discard(value);
                }
                return;
            }
            state.result = Some(result);
            ready.notify_all();
        })?;
    let (state, ready) = &*shared;
    let state = state.lock().unwrap_or_else(|p| p.into_inner());
    let (mut state, _) = ready
        .wait_timeout_while(state, timeout, |state| state.result.is_none())
        .unwrap_or_else(|p| p.into_inner());
    match state.result.take() {
        Some(result) => result,
        None => {
            state.abandoned = true;
            Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "Windows did not start the worker.",
            ))
        }
    }
}

/// Starts the worker through the Shell on a thread of its own.
///
/// The caller may be the UI thread holding locks. Called there, a launch
/// through AppInfo never returned and left the new worker suspended
/// (#1549): the Shell can dispatch the calling thread's messages while it
/// waits, so a queued command can run inside the launch and block on a
/// lock the caller holds. A thread of its own has no windows, so nothing
/// runs there but the launch, and the caller gets an error rather than a
/// hang if Windows never answers.
fn shell_execute(executable: &OsStr, parameters: &[OsString]) -> io::Result<Worker> {
    let executable = executable.to_owned();
    let parameters = parameters.to_vec();
    on_own_thread(
        "switchify-worker-launch",
        LAUNCH_TIMEOUT,
        move || shell_execute_here(&executable, &parameters),
        |worker| worker.end(),
    )
}

fn shell_execute_here(executable: &OsStr, parameters: &[OsString]) -> io::Result<Worker> {
    let _com = Com::new();
    let file = wide(executable);
    let parameters = command_line(parameters);
    // SAFETY: SHELLEXECUTEINFOW is a plain C struct of integers and pointers, for
    // which all zeros is a valid value.
    let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
    // NO_CONSOLE: a debug (console) build's worker shares the app's console
    // instead of opening one. NOZONECHECKS: it is our own installed exe.
    info.fMask = SEE_MASK_NOCLOSEPROCESS
        | SEE_MASK_NOASYNC
        | SEE_MASK_FLAG_NO_UI
        | SEE_MASK_NO_CONSOLE
        | SEE_MASK_NOZONECHECKS;
    info.lpFile = file.as_ptr();
    info.lpParameters = parameters.as_ptr();
    info.nShow = SW_HIDE;
    // SAFETY: `info.cbSize` is set, and `file` and `parameters` are NUL-terminated
    // UTF-16 buffers that outlive the call. SEE_MASK_NOASYNC makes the call finish
    // before it returns.
    if unsafe { ShellExecuteExW(&mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if info.hProcess.is_null() {
        return Err(io::Error::other(
            "The Shell did not return the worker process.",
        ));
    }
    // SAFETY: `info.hProcess` is a non-null process handle that ShellExecuteExW
    // returned because of SEE_MASK_NOCLOSEPROCESS.
    let id = unsafe { GetProcessId(info.hProcess) };
    Ok(Worker {
        handle: info.hProcess,
        id,
    })
}

/// The parent's pipes before the worker has connected to them.
pub struct Pending {
    to_worker: Owned,
    from_worker: Owned,
}
impl Pending {
    /// Waits for `worker` to connect to both pipes, up to a few seconds,
    /// and gives up early if it ends. Nothing is read or written first.
    pub fn accept(self, worker: &Worker) -> io::Result<Pipes> {
        let deadline = Instant::now() + CONNECT_TIMEOUT;
        accept(&self.to_worker, worker, deadline)?;
        accept(&self.from_worker, worker, deadline)?;
        Ok(Pipes {
            to_worker: self.to_worker.into_file(),
            from_worker: self.from_worker.into_file(),
        })
    }
}

/// Starts this executable with `args`, then the pipe arguments, through the
/// Shell, without waiting for it to connect. `contain` runs on the new
/// process first, so a worker that cannot be placed in its job is ended
/// and never used.
pub fn start(
    args: &[OsString],
    contain: impl FnOnce(HANDLE) -> io::Result<()>,
) -> io::Result<(Worker, Pending)> {
    let executable = std::env::current_exe()?;
    let base = format!(r"\\.\pipe\switchify-worker-{}", uuid::Uuid::new_v4());
    let to_name = OsString::from(format!("{base}-in"));
    let from_name = OsString::from(format!("{base}-out"));
    let to_worker = create_pipe(&to_name)?;
    let from_worker = create_pipe(&from_name)?;
    let mut parameters = args.to_vec();
    parameters.extend([
        OsString::from(PIPE_ARG),
        OsString::from(base),
        // SAFETY: GetCurrentProcessId takes no arguments and cannot fail.
        OsString::from(unsafe { GetCurrentProcessId() }.to_string()),
    ]);
    let worker = shell_execute(executable.as_os_str(), &parameters)?;
    if let Err(error) = contain(worker.handle) {
        worker.end();
        return Err(error);
    }
    Ok((
        worker,
        Pending {
            to_worker,
            from_worker,
        },
    ))
}

/// [`start`], then waits for the worker to connect.
pub fn launch(
    args: &[OsString],
    contain: impl FnOnce(HANDLE) -> io::Result<()>,
) -> io::Result<(Worker, Pipes)> {
    let (worker, pending) = start(args, contain)?;
    match pending.accept(&worker) {
        Ok(pipes) => Ok((worker, pipes)),
        Err(error) => {
            worker.end();
            Err(error)
        }
    }
}

/// The worker's ends of its pipes: requests in, replies out.
pub struct WorkerPipes {
    pub input: File,
    pub output: File,
}

fn open(name: &OsStr, access: u32, parent: u32, creator: u32) -> io::Result<Owned> {
    let name = wide(name);
    // SAFETY: `name` is a NUL-terminated UTF-16 string that outlives the call; the
    // security attributes and template handle are optional and passed as null.
    let handle = unsafe {
        CreateFileW(
            name.as_ptr(),
            access,
            0,
            std::ptr::null(),
            OPEN_EXISTING,
            SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
            std::ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    let pipe = Owned(handle);
    let mut server = 0;
    // SAFETY: `pipe.0` is an open pipe handle that `pipe` owns, and `server` is a live
    // local the call writes one `u32` into.
    if unsafe { GetNamedPipeServerProcessId(pipe.0, &mut server) } == 0 {
        return Err(io::Error::last_os_error());
    }
    verify_server(server, parent, creator)?;
    Ok(pipe)
}

fn ui_access(process: HANDLE) -> io::Result<bool> {
    // SAFETY: `process` is a process handle the caller keeps open for this call, and the
    // token from OpenProcessToken is closed by `Owned`. GetTokenInformation writes one
    // `u32` for TokenUIAccess, and the buffer passed is `enabled`, a live `u32` whose size is
    // passed.
    unsafe {
        let mut token = std::ptr::null_mut();
        if OpenProcessToken(process, TOKEN_QUERY, &mut token) == 0 {
            return Err(io::Error::last_os_error());
        }
        let token = Owned(token);
        let mut enabled = 0u32;
        let mut size = 0;
        if GetTokenInformation(
            token.0,
            TokenUIAccess,
            (&mut enabled as *mut u32).cast(),
            std::mem::size_of::<u32>() as u32,
            &mut size,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(enabled != 0)
    }
}

/// The executable a process runs, as the kernel names it, so links,
/// junctions and substituted drives compare equal.
fn image(process: HANDLE) -> io::Result<String> {
    let mut image = vec![0u16; 32_768];
    let mut length = image.len() as u32;
    // SAFETY: `process` is a process handle the caller keeps open, and `length` holds
    // the size in UTF-16 units of `image`, which the call writes into.
    if unsafe {
        QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, image.as_mut_ptr(), &mut length)
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(String::from_utf16_lossy(&image[..length as usize]))
}

fn created(process: HANDLE) -> io::Result<u64> {
    let mut times = [FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    }; 4];
    let [creation, exit, kernel, user] = &mut times;
    // SAFETY: `process` is a process handle the caller keeps open, and the four
    // pointers are distinct, live FILETIME values.
    if unsafe { GetProcessTimes(process, creation, exit, kernel, user) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((u64::from(creation.dwHighDateTime) << 32) | u64::from(creation.dwLowDateTime))
}

/// The process that created this one. The Shell records its caller, also
/// when the AppInfo service creates a UIAccess process for it.
fn creator() -> io::Result<u32> {
    // SAFETY: the snapshot handle is checked against INVALID_HANDLE_VALUE and closed by
    // `Owned`. PROCESSENTRY32W is a plain C struct for which zeros are valid, and its
    // `dwSize` is set before Process32FirstW and Process32NextW write into it.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        let snapshot = Owned(snapshot);
        let me = GetCurrentProcessId();
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snapshot.0, &mut entry) != 0;
        while more {
            if entry.th32ProcessID == me {
                return Ok(entry.th32ParentProcessID);
            }
            more = Process32NextW(snapshot.0, &mut entry) != 0;
        }
        Err(io::ErrorKind::NotFound.into())
    }
}

/// Anyone can start this executable with a pipe name and a process id, and
/// the Shell gives that copy UIAccess. So a worker only serves the app that
/// created it: the pipe's server must be the process named on the command
/// line and this worker's creator, must have existed before this worker
/// (so a reused process id cannot pass), must run this same executable,
/// and must have UIAccess when this worker does. Another program cannot
/// arrange that without already controlling the app.
fn verify_server(server: u32, parent: u32, creator: u32) -> io::Result<()> {
    let refused = || {
        io::Error::new(
            io::ErrorKind::PermissionDenied,
            "The worker pipe is not served by the Switchify PC that started this worker.",
        )
    };
    if server != parent || server != creator {
        return Err(refused());
    }
    // SAFETY: OpenProcess takes only values and returns null on failure, which is
    // checked below.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, server) };
    if process.is_null() {
        return Err(io::Error::last_os_error());
    }
    let process = Owned(process);
    // SAFETY: GetCurrentProcess takes no arguments and returns a pseudo-handle that
    // needs no closing.
    let current = unsafe { GetCurrentProcess() };
    if created(process.0)? > created(current)? {
        return Err(refused());
    }
    if !image(process.0)?.eq_ignore_ascii_case(&image(current)?) {
        return Err(refused());
    }
    if ui_access(current)? && !ui_access(process.0)? {
        return Err(refused());
    }
    Ok(())
}

/// Splits the pipe arguments from the end of a worker's command line and
/// connects to them. `None` when the command line has no pipe arguments.
pub fn connect_from_args(args: &[OsString]) -> Option<(usize, io::Result<WorkerPipes>)> {
    let at = args.len().checked_sub(3)?;
    if args[at] != PIPE_ARG {
        return None;
    }
    let connect = || -> io::Result<WorkerPipes> {
        let base = args[at + 1].to_str().ok_or(io::ErrorKind::InvalidInput)?;
        if !base.starts_with(r"\\.\pipe\switchify-worker-") {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let parent: u32 = args[at + 2]
            .to_str()
            .and_then(|pid| pid.parse().ok())
            .ok_or(io::ErrorKind::InvalidInput)?;
        let creator = creator()?;
        let input = open(
            OsStr::new(&format!("{base}-in")),
            GENERIC_READ,
            parent,
            creator,
        )?;
        let output = open(
            OsStr::new(&format!("{base}-out")),
            GENERIC_WRITE,
            parent,
            creator,
        )?;
        Ok(WorkerPipes {
            input: input.into_file(),
            output: output.into_file(),
        })
    };
    Some((at, connect()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quoted(arg: &str) -> String {
        let mut out = Vec::new();
        quote(OsStr::new(arg), &mut out);
        String::from_utf16(&out).unwrap()
    }

    #[test]
    fn a_launch_runs_on_another_thread_and_returns_its_result() {
        let caller = std::thread::current().id();
        let ran_on = on_own_thread(
            "test-launch",
            Duration::from_secs(5),
            || Ok(std::thread::current().id()),
            |_| unreachable!(),
        )
        .unwrap();
        assert_ne!(ran_on, caller);
        let error = on_own_thread::<()>(
            "test-launch",
            Duration::from_secs(5),
            || Err(io::Error::other("refused")),
            |_| unreachable!(),
        )
        .unwrap_err();
        assert_eq!(error.to_string(), "refused");
    }

    #[test]
    fn a_launch_that_takes_too_long_is_abandoned_and_discarded() {
        let (release, wait) = std::sync::mpsc::channel::<()>();
        let (discarded, seen) = std::sync::mpsc::channel();
        let error = on_own_thread(
            "test-launch",
            Duration::from_millis(50),
            move || {
                let _ = wait.recv();
                Ok(7)
            },
            move |value| discarded.send(value).unwrap(),
        )
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        release.send(()).unwrap();
        assert_eq!(seen.recv_timeout(Duration::from_secs(5)).unwrap(), 7);
    }

    #[test]
    fn arguments_are_quoted_for_the_c_runtime() {
        assert_eq!(quoted("--switchify-pipe"), "--switchify-pipe");
        assert_eq!(quoted("[32,13]"), "[32,13]");
        assert_eq!(quoted(""), "\"\"");
        assert_eq!(
            quoted(r"C:\Program Files\Switchify PC\resources\textslinger\runtime"),
            r#""C:\Program Files\Switchify PC\resources\textslinger\runtime""#
        );
        assert_eq!(quoted(r"C:\a b\"), r#""C:\a b\\""#);
        assert_eq!(quoted(r#"say "hi""#), r#""say \"hi\"""#);
        assert_eq!(quoted(r#"a\"b"#), r#""a\\\"b""#);
    }

    #[test]
    fn command_lines_join_quoted_arguments() {
        let line = command_line(&[OsString::from("a b"), OsString::from("c")]);
        assert_eq!(
            String::from_utf16(&line[..line.len() - 1]).unwrap(),
            "\"a b\" c"
        );
    }

    #[test]
    fn pipe_arguments_are_found_only_at_the_end() {
        let args = |list: &[&str]| list.iter().map(OsString::from).collect::<Vec<_>>();
        assert!(connect_from_args(&args(&["app", "--x"])).is_none());
        assert!(connect_from_args(&args(&["app", PIPE_ARG, "name", "1", "extra"])).is_none());
        let (at, result) =
            connect_from_args(&args(&["app", "--x", PIPE_ARG, r"\\.\pipe\other", "1"])).unwrap();
        assert_eq!(at, 2);
        assert!(result.is_err());
        let (_, result) = connect_from_args(&args(&[
            "app",
            PIPE_ARG,
            r"\\.\pipe\switchify-worker-x",
            "not-a-pid",
        ]))
        .unwrap();
        assert!(result.is_err());
    }

    #[test]
    fn only_this_executable_may_serve_a_worker() {
        // SAFETY: GetCurrentProcessId takes no arguments and cannot fail.
        let me = unsafe { GetCurrentProcessId() };
        assert!(verify_server(me, me, me).is_ok());
        // Named on the command line but not the creator: a reused or chosen id.
        assert_eq!(
            verify_server(me, me, me + 1).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
        // Another program, as a process that started a copy of the app
        // with its own pipe and process id would be.
        let mut other = std::process::Command::new("cmd.exe")
            .args(["/C", "ping -n 5 127.0.0.1 >NUL"])
            .spawn()
            .unwrap();
        // Older than this process but another executable (the test
        // runner's creator, such as cargo): refused by the image check.
        let older = creator().unwrap();
        assert_eq!(
            verify_server(older, older, older).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
        // Started after this process: refused before its image is read.
        let id = other.id();
        let refused = verify_server(id, id, id);
        let _ = other.kill();
        let _ = other.wait();
        assert_eq!(refused.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    }

    #[test]
    fn a_pipe_from_another_server_is_refused() {
        // A pipe this process serves, opened as if this process were a
        // worker started by some other parent.
        let pipe = || {
            let name = format!(r"\\.\pipe\switchify-worker-test-{}", uuid::Uuid::new_v4());
            let server = create_pipe(OsStr::new(&name)).unwrap();
            (name, server)
        };
        // SAFETY: GetCurrentProcessId takes no arguments and cannot fail.
        let me = unsafe { GetCurrentProcessId() };
        let (name, _server) = pipe();
        let error = open(OsStr::new(&name), GENERIC_READ, me + 1, me)
            .err()
            .unwrap();
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        let (name, _server) = pipe();
        assert!(open(OsStr::new(&name), GENERIC_READ, me, me).is_ok());
    }
}
