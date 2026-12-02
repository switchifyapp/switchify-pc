//! `switchify`: reads and changes the panels of Switchify PC on this
//! computer, for scripts and AI agents. It asks the running app, which
//! checks every change exactly as its own panel editor does. The user turns
//! this on in Switchify PC's settings (Settings, Other apps).
//!
//! Results are JSON on stdout. A failure is JSON on stderr, and the exit code
//! says what kind it was (see `HELP`).
use serde_json::{json, Value};
use std::io::{self, IsTerminal, Read, Write};
use std::time::Duration;

/// The request and reply format this tool speaks; `switchify status` shows
/// the app's.
const PROTOCOL: u32 = 1;
/// Largest reply read. A full set of panels is well under a megabyte.
const MAX_REPLY: usize = 64 * 1024 * 1024;
/// Largest panel file read, the same as the app accepts.
const MAX_INPUT: usize = 1024 * 1024;
/// How long to wait for the app before giving up.
const WAIT: Duration = Duration::from_secs(60);

const HELP: &str = r#"switchify - read and change Switchify PC panels from the command line

Switchify PC must be running, and "Let other apps edit my panels" must be on
in Switchify PC (Settings, Other apps). Results are JSON on stdout. Failures
are JSON on stderr: {"error":{"code":"...","message":"..."}}.

USAGE
  switchify status                    Is the app running, and are edits allowed?
  switchify reference                 Limits, the panel shape, every tile action,
                                      key names, tile colours and menus
  switchify panels list               Every panel, in full
  switchify panels get <id>
  switchify panels create [--file <panel.json>]
  switchify panels update <id> --if-version <n> [--file <panel.json>]
  switchify panels delete <id> --if-version <n>
  switchify panels validate [--file <panel.json>]
  switchify menus list                The built-in menus that can be rearranged
  switchify menus get <kind>
  switchify menus set <kind> --if-version <n> [--file <panel.json>]
  switchify menus reset <kind> [--if-version <n>]

  Without --file, or with --file -, the panel is read from stdin.

VERSIONS
  Every panel and menu has a version that rises each time it is saved.
  update, delete and menus set need --if-version with the version you read
  (a menu as shipped is version 0). If anything changed it since, the change
  is refused with exit code 7 and the current version; read it again, then
  make your change.

A PANEL
  {"name": "Morning", "description": "Email and news",
   "rows": [[{"label": "Copy", "action": {"type": "command", "command": "copy"}},
             {"action": {"type": "text", "text": "Thank you"}, "span": 2}],
            [{"action": {"type": "back"}}, {"action": {"type": "close"}}]]}
  A new panel gets an id. A tile without a label gets its action's usual
  label; without a span it is one tile wide. Every panel needs a Back or
  Close tile. Run switchify reference for every action.

  Key presses list their keys in order, modifiers first:
    {"type": "key", "keys": ["Ctrl", "Enter"]}
  To open another of your panels, use the id that panels create or panels
  list returned (the id panels validate shows is only a placeholder):
    {"type": "openCustomPanel", "id": "<id from panels create>"}
  So create the panel being opened first, then the one that opens it.

MENUS
  menus get returns {kind, name, version, rearranged, panel, default}.
  Edit panel (its rows) and send it to menus set, with --if-version set to
  the outer version (0 while the menu is as shipped). The version inside
  panel is ignored.

EXIT CODES
  0 done              4 not allowed (turn the setting on)
  1 failed            5 invalid panel or menu (the message says why)
  2 bad usage         6 not found
  3 app not running   7 changed since read (see VERSIONS)
"#;

/// What went wrong, as the exit code and the error's `code` say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Exit {
    Done = 0,
    Failed = 1,
    Usage = 2,
    NotRunning = 3,
    NotAllowed = 4,
    Invalid = 5,
    NotFound = 6,
    Conflict = 7,
}

impl Exit {
    /// The exit code for a failure the app reported.
    fn from_code(code: &str) -> Self {
        match code {
            "badRequest" => Self::Usage,
            "notAllowed" => Self::NotAllowed,
            "invalid" => Self::Invalid,
            "notFound" => Self::NotFound,
            "conflict" => Self::Conflict,
            _ => Self::Failed,
        }
    }
    fn code(self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Usage => "usage",
            Self::NotRunning => "notRunning",
            Self::NotAllowed => "notAllowed",
            Self::Invalid => "invalid",
            Self::NotFound => "notFound",
            Self::Conflict => "conflict",
        }
    }
}

/// A failure this tool found itself, before or instead of the app.
#[derive(Debug, PartialEq, Eq)]
struct Problem {
    exit: Exit,
    message: String,
}

fn problem(exit: Exit, message: impl Into<String>) -> Problem {
    Problem {
        exit,
        message: message.into(),
    }
}

/// Where a panel comes from.
#[derive(Debug, PartialEq, Eq)]
enum Source {
    Stdin,
    File(String),
}

#[derive(Debug, PartialEq)]
enum Command {
    Help,
    Version,
    /// A request for the app; `panel` fills in its `panel` field.
    Ask {
        request: Value,
        panel: Option<Source>,
    },
}

/// Reads the command line, without the program name.
fn parse(args: &[String]) -> Result<Command, Problem> {
    let mut words = Vec::new();
    let mut file = None;
    let mut if_version = None;
    let mut rest = args.iter();
    let mut options = true;
    while let Some(arg) = rest.next() {
        // After --, every argument is a word, such as an id that starts with -.
        if !options || arg == "--" {
            if options {
                options = false;
            } else {
                words.push(arg.as_str());
            }
            continue;
        }
        let (flag, inline) = match arg.split_once('=') {
            Some((flag, value)) if flag.starts_with("--") => (flag, Some(value.to_string())),
            _ => (arg.as_str(), None),
        };
        let mut value = |name: &str| {
            inline
                .clone()
                .or_else(|| rest.next().cloned())
                .ok_or_else(|| problem(Exit::Usage, format!("{name} needs a value.")))
        };
        match flag {
            "-h" | "--help" => return Ok(Command::Help),
            "-V" | "--version" => return Ok(Command::Version),
            "-f" | "--file" => file = Some(value("--file")?),
            "--if-version" => {
                let text = value("--if-version")?;
                if_version = Some(text.parse::<u32>().map_err(|_| {
                    problem(Exit::Usage, "--if-version needs a whole number, such as 3.")
                })?);
            }
            _ if flag.starts_with('-') && flag.len() > 1 => {
                return Err(problem(
                    Exit::Usage,
                    format!("Unknown option {flag}. Run switchify --help."),
                ))
            }
            _ => words.push(arg.as_str()),
        }
    }
    let needs_version = |if_version: Option<u32>| {
        if_version.ok_or_else(|| {
            problem(
                Exit::Usage,
                "Add --if-version with the version you read, so a change made since is not lost.",
            )
        })
    };
    let source = |file: Option<String>| match file.as_deref() {
        None | Some("-") => Source::Stdin,
        Some(path) => Source::File(path.into()),
    };
    let ask = |request: Value| Command::Ask {
        request,
        panel: None,
    };
    let command = match words.as_slice() {
        [] | ["help"] => return Ok(Command::Help),
        ["version"] => return Ok(Command::Version),
        ["status"] => ask(json!({ "op": "status" })),
        ["reference"] | ["panels", "schema"] => ask(json!({ "op": "reference" })),
        ["panels", "list"] => ask(json!({ "op": "listPanels" })),
        ["panels", "get", id] => ask(json!({ "op": "getPanel", "id": id })),
        ["panels", "create"] => Command::Ask {
            request: json!({ "op": "createPanel" }),
            panel: Some(source(file.take())),
        },
        ["panels", "update", id] => Command::Ask {
            request: json!({ "op": "updatePanel", "id": id, "ifVersion": needs_version(if_version.take())? }),
            panel: Some(source(file.take())),
        },
        ["panels", "delete", id] => ask(
            json!({ "op": "deletePanel", "id": id, "ifVersion": needs_version(if_version.take())? }),
        ),
        ["panels", "validate"] => Command::Ask {
            request: json!({ "op": "validatePanel" }),
            panel: Some(source(file.take())),
        },
        ["menus", "list"] => ask(json!({ "op": "listMenus" })),
        ["menus", "get", kind] => ask(json!({ "op": "getMenu", "kind": kind })),
        ["menus", "set", kind] => Command::Ask {
            request: json!({ "op": "setMenu", "kind": kind, "ifVersion": needs_version(if_version.take())? }),
            panel: Some(source(file.take())),
        },
        ["menus", "reset", kind] => {
            let mut request = json!({ "op": "resetMenu", "kind": kind });
            if let Some(version) = if_version.take() {
                request["ifVersion"] = json!(version);
            }
            ask(request)
        }
        _ => {
            return Err(problem(
                Exit::Usage,
                format!(
                    "Unknown command: {}. Run switchify --help.",
                    words.join(" ")
                ),
            ))
        }
    };
    if file.is_some() {
        return Err(problem(
            Exit::Usage,
            "--file is only for commands that take a panel.",
        ));
    }
    if if_version.is_some() {
        return Err(problem(
            Exit::Usage,
            "--if-version is only for update, delete, menus set and menus reset.",
        ));
    }
    Ok(command)
}

/// Reads a panel and checks it is JSON.
fn read_panel(
    source: &Source,
    stdin: &mut dyn Read,
    stdin_is_terminal: bool,
) -> Result<Value, Problem> {
    let mut bytes = Vec::new();
    let read = match source {
        Source::Stdin if stdin_is_terminal => {
            return Err(problem(
                Exit::Usage,
                "Give the panel with --file <panel.json>, or pipe it in.",
            ))
        }
        Source::Stdin => stdin
            .take(MAX_INPUT as u64 + 1)
            .read_to_end(&mut bytes)
            .map(|_| ()),
        Source::File(path) => std::fs::File::open(path)
            .and_then(|file| file.take(MAX_INPUT as u64 + 1).read_to_end(&mut bytes))
            .map(|_| ()),
    };
    read.map_err(|error| problem(Exit::Usage, format!("Could not read the panel: {error}")))?;
    if bytes.len() > MAX_INPUT {
        return Err(problem(Exit::Usage, "The panel is larger than 1 MB."));
    }
    // A file saved by Notepad may start with a byte order mark.
    let text = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
    serde_json::from_slice(text)
        .map_err(|error| problem(Exit::Usage, format!("The panel is not JSON: {error}")))
}

/// Sends one request frame and reads the reply frame.
fn exchange<S: Read + Write>(stream: &mut S, request: &[u8]) -> io::Result<Vec<u8>> {
    let size = u32::try_from(request.len()).map_err(|_| io::Error::other("request too large"))?;
    let mut frame = size.to_be_bytes().to_vec();
    frame.extend_from_slice(request);
    stream.write_all(&frame)?;
    stream.flush()?;
    let mut size = [0u8; 4];
    stream.read_exact(&mut size)?;
    let size = u32::from_be_bytes(size) as usize;
    if size > MAX_REPLY {
        return Err(io::Error::other("reply too large"));
    }
    let mut reply = vec![0u8; size];
    stream.read_exact(&mut reply)?;
    Ok(reply)
}

/// What the app said: its result, or its failure.
fn outcome(reply: &[u8]) -> Result<Value, (Exit, Value)> {
    let reply: Value = serde_json::from_slice(reply).map_err(|_| {
        (
            Exit::Failed,
            json!({ "code": "failed", "message": "Switchify PC sent a reply this tool cannot read. Update the tool or the app." }),
        )
    })?;
    if reply["ok"] == true {
        return Ok(reply["result"].clone());
    }
    let error = reply["error"].clone();
    let exit = Exit::from_code(error["code"].as_str().unwrap_or(""));
    Err((exit, error))
}

const NOT_RUNNING: &str = "Switchify PC is not running. Open it, then try again.";

#[cfg(windows)]
mod transport {
    use super::*;
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows_sys::Win32::{
        Foundation::{CloseHandle, LocalFree, ERROR_PIPE_BUSY, HANDLE},
        Security::{
            Authorization::{ConvertSidToStringSidW, GetSecurityInfo, SE_KERNEL_OBJECT},
            GetTokenInformation, TokenUser, OWNER_SECURITY_INFORMATION, PSID, TOKEN_QUERY,
            TOKEN_USER,
        },
        Storage::FileSystem::SECURITY_IDENTIFICATION,
        System::{
            Pipes::GetNamedPipeServerProcessId,
            Threading::{
                GetCurrentProcess, OpenProcess, OpenProcessToken, QueryFullProcessImageNameW,
                PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
            },
        },
    };

    struct Owned(HANDLE);
    impl Drop for Owned {
        fn drop(&mut self) {
            // SAFETY: the handle was opened by this module and is closed once.
            unsafe { CloseHandle(self.0) };
        }
    }

    /// The security identifier of the user a process runs as.
    fn user_of(process: HANDLE) -> io::Result<String> {
        let mut token = std::ptr::null_mut();
        // SAFETY: `process` is an open process handle; `token` is a writable
        // out pointer.
        if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let token = Owned(token);
        let mut size = 0;
        // SAFETY: a null buffer of length 0 only asks for the size needed.
        unsafe { GetTokenInformation(token.0, TokenUser, std::ptr::null_mut(), 0, &mut size) };
        // u64 storage keeps TOKEN_USER aligned.
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
        // SAFETY: `buffer` holds at least `size` bytes and stays alive while read.
        if unsafe {
            GetTokenInformation(
                token.0,
                TokenUser,
                buffer.as_mut_ptr().cast(),
                size,
                &mut size,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the call succeeded, so `buffer` starts with an aligned
        // TOKEN_USER whose SID points inside `buffer`, which is still alive.
        unsafe { sid_text((*(buffer.as_ptr() as *const TOKEN_USER)).User.Sid) }
    }

    /// A security identifier as text, such as `S-1-5-21-...`.
    ///
    /// # Safety
    /// `sid` must point to a valid SID for the length of the call.
    unsafe fn sid_text(sid: PSID) -> io::Result<String> {
        let mut text = std::ptr::null_mut();
        // SAFETY: `sid` is valid by this function's contract; `text` is a
        // writable out pointer.
        if unsafe { ConvertSidToStringSidW(sid, &mut text) } == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: on success `text` is a zero-terminated UTF-16 string the
        // system allocated, read up to its terminator and then freed once.
        unsafe {
            let length = (0..).take_while(|&i| *text.add(i) != 0).count();
            let owned = String::from_utf16_lossy(std::slice::from_raw_parts(text, length));
            LocalFree(text.cast());
            Ok(owned)
        }
    }

    /// The user who owns the pipe: whoever created it. Read from the pipe
    /// itself, so it works when the app runs above this tool's integrity
    /// level, as the installed app does with UIAccess.
    fn pipe_owner(pipe: &std::fs::File) -> Option<String> {
        let mut owner: PSID = std::ptr::null_mut();
        let mut descriptor = std::ptr::null_mut();
        // SAFETY: the pipe handle is open for the call; the out pointers are
        // writable and the descriptor is freed below.
        let status = unsafe {
            GetSecurityInfo(
                pipe.as_raw_handle(),
                SE_KERNEL_OBJECT,
                OWNER_SECURITY_INFORMATION,
                &mut owner,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut descriptor,
            )
        };
        if status != 0 {
            return None;
        }
        // SAFETY: `owner` points into `descriptor`, which is still alive.
        let text = unsafe { sid_text(owner) }.ok();
        // SAFETY: `descriptor` was allocated by GetSecurityInfo and is freed once.
        unsafe { LocalFree(descriptor) };
        text
    }

    /// Whether this user made the pipe, so a tool never sends a panel to a
    /// pipe another user made under this user's name. Changing a pipe's
    /// owner to someone else takes an administrator. Falls back to the
    /// user the serving process runs as.
    fn served_by(pipe: &std::fs::File, user: &str) -> bool {
        let owned = pipe_owner(pipe).is_some_and(|owner| owner == user)
            || server(pipe)
                .is_some_and(|process| user_of(process.0).is_ok_and(|owner| owner == user));
        owned && served_by_the_app_beside(pipe)
    }

    /// This process, by its pseudo handle.
    fn current_process() -> HANDLE {
        // SAFETY: GetCurrentProcess has no preconditions and its pseudo
        // handle needs no closing.
        unsafe { GetCurrentProcess() }
    }

    /// The process serving the pipe.
    fn server(pipe: &std::fs::File) -> Option<Owned> {
        let mut pid = 0;
        // SAFETY: the pipe handle is open for the call; `pid` is writable.
        if unsafe { GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut pid) } == 0 {
            return None;
        }
        // SAFETY: opening a process by id has no preconditions; a null
        // result is checked below.
        let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        (!process.is_null()).then(|| Owned(process))
    }

    /// When this tool is installed beside Switchify PC, the pipe must be
    /// served by that very program, so another program of this user's that
    /// made an instance of the pipe is never sent a panel. Development
    /// builds, kept apart from the app, skip this.
    fn served_by_the_app_beside(pipe: &std::fs::File) -> bool {
        let Some(app) = std::env::current_exe()
            .ok()
            .and_then(|tool| Some(tool.parent()?.join("switchify-pc.exe")))
            .filter(|app| app.is_file())
        else {
            return true;
        };
        let Some(process) = server(pipe) else {
            return false;
        };
        let mut path = vec![0u16; 32_768];
        let mut length = path.len() as u32;
        // SAFETY: `path` is writable for `length` units and the process
        // handle is open for the call.
        if unsafe {
            QueryFullProcessImageNameW(
                process.0,
                PROCESS_NAME_WIN32,
                path.as_mut_ptr(),
                &mut length,
            )
        } == 0
        {
            return false;
        }
        let image = std::path::PathBuf::from(String::from_utf16_lossy(&path[..length as usize]));
        same_file(&image, &app)
    }

    /// Two paths name the same file, compared as Windows compares paths.
    fn same_file(a: &std::path::Path, b: &std::path::Path) -> bool {
        match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
            (Ok(a), Ok(b)) => {
                a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
            }
            _ => false,
        }
    }

    #[cfg(test)]
    #[test]
    fn a_pipe_this_user_made_is_recognised_by_its_owner() {
        use windows_sys::Win32::{
            Foundation::INVALID_HANDLE_VALUE,
            Storage::FileSystem::PIPE_ACCESS_DUPLEX,
            System::Pipes::{CreateNamedPipeW, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE},
        };
        let name = format!(
            r"\\.\pipe\switchify-cli-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
        // SAFETY: `wide` is a zero-terminated name; null security takes the default.
        let server = unsafe {
            CreateNamedPipeW(
                wide.as_ptr(),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                4096,
                4096,
                0,
                std::ptr::null(),
            )
        };
        assert_ne!(server, INVALID_HANDLE_VALUE);
        let server = Owned(server);
        let client = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .security_qos_flags(SECURITY_IDENTIFICATION)
            .open(&name)
            .unwrap();
        let me = user_of(current_process()).unwrap();
        assert!(me.starts_with("S-1-"));
        // Run elevated, as CI runners are, an administrator's new objects
        // belong to the Administrators group; the process check covers that.
        let owner = pipe_owner(&client).expect("the pipe has an owner");
        assert!(owner == me || owner == "S-1-5-32-544", "{owner}");
        assert!(served_by(&client, &me));
        assert!(!served_by(&client, "S-1-5-21-0-0-0-1001"));
        drop(client);
        drop(server);
    }

    pub(super) fn connect() -> Result<std::fs::File, Problem> {
        let user = user_of(current_process())
            .map_err(|_| problem(Exit::Failed, "Could not tell which user this is."))?;
        let name = format!(r"\\.\pipe\com.enaboapps.switchify.pc.panels.{user}");
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        loop {
            // The server may identify this tool but not act as it.
            match std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .security_qos_flags(SECURITY_IDENTIFICATION)
                .open(&name)
            {
                Ok(pipe) if served_by(&pipe, &user) => return Ok(pipe),
                Ok(_) => {
                    return Err(problem(
                        Exit::Failed,
                        "Something other than Switchify PC is answering. Restart your computer, then try again.",
                    ))
                }
                Err(error)
                    if error.raw_os_error() == Some(ERROR_PIPE_BUSY as i32)
                        && std::time::Instant::now() < deadline =>
                {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    return Err(problem(Exit::NotRunning, NOT_RUNNING))
                }
                Err(error) => {
                    return Err(problem(
                        Exit::Failed,
                        format!("Could not reach Switchify PC: {error}"),
                    ))
                }
            }
        }
    }
}

#[cfg(target_os = "macos")]
mod transport {
    use super::*;
    use std::os::unix::net::UnixStream;

    /// The socket in the user's private temporary folder, as the app makes
    /// it. Found through the system, not the environment.
    fn socket_path() -> Result<std::path::PathBuf, Problem> {
        use std::os::unix::ffi::OsStringExt;
        let mut buffer = vec![0u8; 1024];
        // SAFETY: the buffer is writable for its whole length.
        let length = unsafe {
            libc::confstr(
                libc::_CS_DARWIN_USER_TEMP_DIR,
                buffer.as_mut_ptr().cast(),
                buffer.len(),
            )
        };
        if length == 0 || length > buffer.len() {
            return Err(problem(
                Exit::Failed,
                "Could not find your private temporary folder.",
            ));
        }
        buffer.truncate(length - 1);
        Ok(
            std::path::PathBuf::from(std::ffi::OsString::from_vec(buffer))
                .join("com.enaboapps.switchify.pc.panels.sock"),
        )
    }

    pub(super) fn connect() -> Result<UnixStream, Problem> {
        use std::os::unix::fs::{FileTypeExt, MetadataExt};
        let path = socket_path()?;
        // Only a socket this user owns: nothing is sent anywhere else.
        if let Ok(meta) = std::fs::symlink_metadata(&path) {
            // SAFETY: geteuid has no preconditions.
            if !meta.file_type().is_socket() || meta.uid() != unsafe { libc::geteuid() } {
                return Err(problem(
                    Exit::Failed,
                    "Something other than Switchify PC has its socket. Restart your computer, then try again.",
                ));
            }
        }
        UnixStream::connect(path).map_err(|error| match error.kind() {
            io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused => {
                problem(Exit::NotRunning, NOT_RUNNING)
            }
            _ => problem(
                Exit::Failed,
                format!("Could not reach Switchify PC: {error}"),
            ),
        })
    }
}

/// Asks the app and returns its result, or the exit code and error to show.
fn ask(request: &Value) -> Result<Value, (Exit, Value)> {
    let failure = |problem: Problem| {
        (
            problem.exit,
            json!({ "code": problem.exit.code(), "message": problem.message }),
        )
    };
    let bytes = serde_json::to_vec(request).expect("a request is JSON");
    // The app reads at most this much; say so here rather than have it
    // hang up part way through.
    if bytes.len() > MAX_INPUT {
        return Err(failure(problem(
            Exit::Usage,
            "The request is larger than 1 MB. Make the panel smaller.",
        )));
    }
    let mut stream = transport::connect().map_err(failure)?;
    let reply = exchange(&mut stream, &bytes).map_err(|error| {
        failure(problem(
            Exit::Failed,
            format!("Switchify PC stopped answering: {error}"),
        ))
    })?;
    outcome(&reply)
}

fn print_error(error: &Value) {
    let _ = writeln!(io::stderr(), "{}", json!({ "error": error }));
}

fn run(args: &[String]) -> Exit {
    let command = match parse(args) {
        Ok(command) => command,
        Err(problem) => {
            print_error(&json!({ "code": problem.exit.code(), "message": problem.message }));
            return problem.exit;
        }
    };
    let (mut request, panel) = match command {
        Command::Help => {
            print!("{HELP}");
            return Exit::Done;
        }
        Command::Version => {
            println!(
                "switchify {} (protocol {PROTOCOL})",
                env!("CARGO_PKG_VERSION")
            );
            return Exit::Done;
        }
        Command::Ask { request, panel } => (request, panel),
    };
    if let Some(source) = panel {
        let stdin = io::stdin();
        let terminal = stdin.is_terminal();
        match read_panel(&source, &mut stdin.lock(), terminal) {
            Ok(panel) => request["panel"] = panel,
            Err(problem) => {
                print_error(&json!({ "code": problem.exit.code(), "message": problem.message }));
                return problem.exit;
            }
        }
    }
    // Never wait on the app for ever.
    std::thread::spawn(|| {
        std::thread::sleep(WAIT);
        print_error(
            &json!({ "code": "failed", "message": "Switchify PC did not answer in time." }),
        );
        std::process::exit(Exit::Failed as i32);
    });
    match ask(&request) {
        Ok(result) => {
            let text = serde_json::to_string_pretty(&result).expect("a result is JSON");
            let _ = writeln!(io::stdout(), "{text}");
            Exit::Done
        }
        Err((exit, error)) => {
            print_error(&error);
            exit
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(run(&args) as i32);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_string).collect()
    }

    fn request(line: &str) -> Value {
        match parse(&args(line)).unwrap() {
            Command::Ask { request, .. } => request,
            other => panic!("{other:?}"),
        }
    }

    fn usage(line: &str) -> String {
        let problem = parse(&args(line)).unwrap_err();
        assert_eq!(problem.exit, Exit::Usage, "{line}");
        problem.message
    }

    #[test]
    fn each_command_becomes_its_request() {
        assert_eq!(request("status"), json!({ "op": "status" }));
        assert_eq!(request("reference"), json!({ "op": "reference" }));
        assert_eq!(request("panels schema"), json!({ "op": "reference" }));
        assert_eq!(request("panels list"), json!({ "op": "listPanels" }));
        assert_eq!(
            request("panels get abc"),
            json!({ "op": "getPanel", "id": "abc" })
        );
        assert_eq!(
            request("panels get -- -abc"),
            json!({ "op": "getPanel", "id": "-abc" })
        );
        assert_eq!(
            request("panels delete --if-version 2 -- -abc"),
            json!({ "op": "deletePanel", "id": "-abc", "ifVersion": 2 })
        );
        assert_eq!(request("panels create"), json!({ "op": "createPanel" }));
        assert_eq!(
            request("panels update abc --if-version 3"),
            json!({ "op": "updatePanel", "id": "abc", "ifVersion": 3 })
        );
        assert_eq!(
            request("panels delete abc --if-version=2"),
            json!({ "op": "deletePanel", "id": "abc", "ifVersion": 2 })
        );
        assert_eq!(request("panels validate"), json!({ "op": "validatePanel" }));
        assert_eq!(request("menus list"), json!({ "op": "listMenus" }));
        assert_eq!(
            request("menus get editing"),
            json!({ "op": "getMenu", "kind": "editing" })
        );
        assert_eq!(
            request("menus set editing --if-version 0"),
            json!({ "op": "setMenu", "kind": "editing", "ifVersion": 0 })
        );
        assert_eq!(
            request("menus reset editing"),
            json!({ "op": "resetMenu", "kind": "editing" })
        );
        assert_eq!(
            request("menus reset editing --if-version 4"),
            json!({ "op": "resetMenu", "kind": "editing", "ifVersion": 4 })
        );
    }

    #[test]
    fn panels_come_from_a_file_or_stdin() {
        let source = |line: &str| match parse(&args(line)).unwrap() {
            Command::Ask { panel, .. } => panel,
            other => panic!("{other:?}"),
        };
        assert_eq!(source("panels create"), Some(Source::Stdin));
        assert_eq!(source("panels create --file -"), Some(Source::Stdin));
        assert_eq!(
            source("panels create -f p.json"),
            Some(Source::File("p.json".into()))
        );
        assert_eq!(
            source("panels update a --file=p.json --if-version 1"),
            Some(Source::File("p.json".into()))
        );
        assert_eq!(source("panels list"), None);
    }

    #[test]
    fn help_and_version_win_wherever_they_are() {
        assert_eq!(parse(&[]).unwrap(), Command::Help);
        assert_eq!(parse(&args("help")).unwrap(), Command::Help);
        assert_eq!(parse(&args("panels list --help")).unwrap(), Command::Help);
        assert_eq!(parse(&args("-V")).unwrap(), Command::Version);
    }

    #[test]
    fn mistakes_are_usage_errors_that_say_what_to_do() {
        assert!(usage("panels update abc").contains("--if-version"));
        assert!(usage("panels delete abc").contains("--if-version"));
        assert!(usage("menus set editing").contains("--if-version"));
        assert!(usage("panels delete abc --if-version three").contains("whole number"));
        assert!(usage("panels delete abc --if-version -1").contains("whole number"));
        assert!(usage("panels get").contains("Unknown command"));
        assert!(usage("panels list --file x").contains("--file"));
        assert!(usage("panels get a --if-version 1").contains("--if-version"));
        assert!(usage("panels list --force").contains("Unknown option"));
        assert!(usage("panels create --file").contains("needs a value"));
        assert!(usage("launch").contains("Unknown command"));
    }

    #[test]
    fn panels_are_read_as_json_with_limits() {
        let read =
            |bytes: &[u8], terminal: bool| read_panel(&Source::Stdin, &mut &bytes[..], terminal);
        assert_eq!(
            read(br#"{"name":"A"}"#, false).unwrap(),
            json!({ "name": "A" })
        );
        assert_eq!(
            read(b"\xEF\xBB\xBF{\"name\":\"A\"}", false).unwrap(),
            json!({ "name": "A" })
        );
        assert_eq!(read(b"{nope", false).unwrap_err().exit, Exit::Usage);
        assert!(read(b"{}", true).unwrap_err().message.contains("--file"));
        let large = vec![b' '; MAX_INPUT + 1];
        assert!(read(&large, false).unwrap_err().message.contains("larger"));
        let missing = read_panel(
            &Source::File("no/such/file.json".into()),
            &mut &b""[..],
            false,
        );
        assert_eq!(missing.unwrap_err().exit, Exit::Usage);
    }

    /// One side of a connection: what the app will send back, and what the
    /// tool wrote.
    struct Fake {
        reply: io::Cursor<Vec<u8>>,
        sent: Vec<u8>,
    }
    impl Read for Fake {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.reply.read(buf)
        }
    }
    impl Write for Fake {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.sent.extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn framed(bytes: &[u8]) -> Vec<u8> {
        let mut out = (bytes.len() as u32).to_be_bytes().to_vec();
        out.extend_from_slice(bytes);
        out
    }

    #[test]
    fn a_request_is_one_frame_and_so_is_its_reply() {
        let mut fake = Fake {
            reply: io::Cursor::new(framed(br#"{"ok":true,"result":[]}"#)),
            sent: Vec::new(),
        };
        let reply = exchange(&mut fake, br#"{"op":"listPanels"}"#).unwrap();
        assert_eq!(fake.sent, framed(br#"{"op":"listPanels"}"#));
        assert_eq!(outcome(&reply).unwrap(), json!([]));
        let mut cut = Fake {
            reply: io::Cursor::new(vec![0, 0, 0, 9, b'{']),
            sent: Vec::new(),
        };
        assert!(exchange(&mut cut, b"{}").is_err());
        let mut huge = Fake {
            reply: io::Cursor::new(u32::MAX.to_be_bytes().to_vec()),
            sent: Vec::new(),
        };
        assert!(exchange(&mut huge, b"{}").is_err());
    }

    #[test]
    fn the_apps_failures_become_exit_codes() {
        for (code, exit) in [
            ("badRequest", Exit::Usage),
            ("notAllowed", Exit::NotAllowed),
            ("invalid", Exit::Invalid),
            ("notFound", Exit::NotFound),
            ("conflict", Exit::Conflict),
            ("failed", Exit::Failed),
            ("somethingNew", Exit::Failed),
        ] {
            let reply = json!({ "ok": false, "error": { "code": code, "message": "m", "currentVersion": 2 } });
            let (got, error) = outcome(reply.to_string().as_bytes()).unwrap_err();
            assert_eq!(got, exit, "{code}");
            assert_eq!(error["currentVersion"], 2);
        }
        assert_eq!(outcome(b"garbage").unwrap_err().0, Exit::Failed);
        assert_eq!(
            [
                Exit::Done,
                Exit::Failed,
                Exit::Usage,
                Exit::NotRunning,
                Exit::NotAllowed,
                Exit::Invalid,
                Exit::NotFound,
                Exit::Conflict
            ]
            .map(|exit| exit as i32),
            [0, 1, 2, 3, 4, 5, 6, 7]
        );
    }
}
