//! `switchify`: reads and changes the panels of Switchify PC on this
//! computer, and pauses and resumes switch listening, for scripts and AI
//! agents. It asks the running app, which checks every change exactly as its
//! own panel editor does. The user turns this on in Switchify PC's settings (Settings, Other apps).
//!
//! Results are JSON on stdout. A failure is JSON on stderr, and the exit code
//! says what kind it was (see `HELP`).
use serde_json::{json, Value};
use std::io::{self, IsTerminal, Read, Write};
use std::time::Duration;

use switchify_panel_ipc::{frame, frame_length, Code, MAX_REPLY, MAX_REQUEST, PROTOCOL};
/// Maximum wait for each of the app reply and output delivery.
const WAIT: Duration = Duration::from_secs(60);

const HELP: &str = r#"switchify - change Switchify PC panels and pause switch listening from the
command line

Switchify PC must be running. Panels, abbreviations and listening need
"Let other apps edit my panels" (Settings, Other apps). Status, reference
and validation work without it. Results are JSON on stdout. Failures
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
  switchify abbreviations list
  switchify abbreviations get <shortcut>
  switchify abbreviations create <shortcut> [--file <text.json>]
  switchify abbreviations update <shortcut> --if-version <n> [--file <text.json>]
  switchify abbreviations delete <shortcut> --if-version <n>
  switchify extras list              Keyboard and mouse extra tiles
  switchify extras get <target>
  switchify extras set <target> --if-revision <token> [--file <extras.json>]
  switchify extras validate [--file <extras.json>]
  switchify menus list                The built-in menus that can be rearranged
  switchify menus get <kind>
  switchify menus set <kind> --if-version <n> [--file <panel.json>]
  switchify menus reset <kind> --if-version <n>
  switchify listening status          Is switch listening paused?
  switchify listening pause [--for <seconds>]
  switchify listening resume

  Without --file, or with --file -, JSON is read from stdin.

ABBREVIATIONS
  Create and update take a JSON string such as "Be right back".
  Use the version from get for update and delete. Abbreviations need
  the same permission as panels. Shortcuts and full text sync when signed in.

LISTENING
  While listening is paused, switches work as normal keys in other apps and
  do not scan. pause lasts until listening resume, Resume listening in the
  app, or a restart. With --for it also ends by itself, after 1 to 3600
  seconds. A new pause replaces the one before. Each command returns
  {paused, resumesAtMs}; resumesAtMs is null without a timer. A phone that is
  running scanning keeps going until its session ends.

VERSIONS
  Every panel and menu has a version that rises each time it is saved.
  update, delete, menus set and menus reset need --if-version with the version you read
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

EXTRA TILES
  extras get keyboard (or mouse) returns {target, name, revision, extras}.
  Edit extras, keeping both rows and columns, then extras set with
  --if-revision set to the token you read. Different saved tiles cause exit 7.
  Rows go above the last row of keys; columns go beside the keys.
  The built-in keys stay. No Back or Close tile is needed in extra tiles.
  Send {"rows":[],"columns":[]} to remove all extra tiles.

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
    fn from_code(name: &str) -> Self {
        match Code::from_name(name) {
            Some(Code::BadRequest) => Self::Usage,
            Some(Code::NotAllowed) => Self::NotAllowed,
            Some(Code::Invalid) => Self::Invalid,
            Some(Code::NotFound) => Self::NotFound,
            Some(Code::Conflict) => Self::Conflict,
            Some(Code::Failed) | None => Self::Failed,
        }
    }
    /// The name an error carries: the app's own for failures it also
    /// reports, and this tool's for the ones only it finds.
    fn code(self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::Usage => "usage",
            Self::NotRunning => "notRunning",
            Self::Failed => Code::Failed.name(),
            Self::NotAllowed => Code::NotAllowed.name(),
            Self::Invalid => Code::Invalid.name(),
            Self::NotFound => Code::NotFound.name(),
            Self::Conflict => Code::Conflict.name(),
        }
    }
}

/// A failure this tool found itself, before or instead of the app.
#[derive(Debug, PartialEq, Eq)]
struct Problem {
    exit: Exit,
    message: String,
}

impl Problem {
    /// The error as the tool prints it.
    fn to_json(&self) -> Value {
        json!({ "code": self.exit.code(), "message": self.message })
    }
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

/// A flag's value as a whole number; `example` is one that would do.
fn whole_number(flag: &str, text: &str, example: u32) -> Result<u32, Problem> {
    text.parse().map_err(|_| {
        problem(
            Exit::Usage,
            format!("{flag} needs a whole number, such as {example}."),
        )
    })
}

/// Reads the command line, without the program name.
fn parse(args: &[String]) -> Result<Command, Problem> {
    let mut words = Vec::new();
    let mut file = None;
    let mut if_version = None;
    let mut if_revision = None;
    let mut pause_seconds = None;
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
            "--if-revision" => if_revision = Some(value("--if-revision")?),
            "--if-version" => {
                if_version = Some(whole_number("--if-version", &value("--if-version")?, 3)?);
            }
            "--for" => pause_seconds = Some(whole_number("--for", &value("--for")?, 300)?),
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
        ["abbreviations", "list"] => ask(json!({"op":"abbreviations","action":{"kind":"list"}})),
        ["abbreviations", kind @ ("get" | "create" | "update" | "delete"), shortcut] => {
            let mut action = json!({"kind":kind,"shortcut":shortcut});
            if matches!(*kind, "update" | "delete") {
                action["ifVersion"] = json!(needs_version(if_version.take())?);
            }
            Command::Ask {
                request: json!({"op":"abbreviations","action":action}),
                panel: matches!(*kind, "create" | "update").then(|| source(file.take())),
            }
        }
        ["listening", kind @ ("status" | "pause" | "resume")] => {
            let mut action = json!({ "kind": kind });
            if *kind == "pause" {
                if let Some(seconds) = pause_seconds.take() {
                    action["resumeAfterSeconds"] = json!(seconds);
                }
            }
            ask(json!({ "op": "listening", "action": action }))
        }
        ["extras", "list"] => ask(json!({ "op": "listExtras" })),
        ["extras", "get", target] => ask(json!({ "op": "getExtras", "target": target })),
        ["extras", "set", target] => Command::Ask {
            request: json!({ "op": "setExtras", "target": target, "ifRevision": if_revision.take().filter(|s: &String| !s.is_empty()).ok_or_else(|| problem(Exit::Usage, "Add --if-revision with the revision from extras get."))? }),
            panel: Some(source(file.take())),
        },
        ["extras", "validate"] => Command::Ask {
            request: json!({ "op": "validateExtras" }),
            panel: Some(source(file.take())),
        },
        ["menus", "list"] => ask(json!({ "op": "listMenus" })),
        ["menus", "get", kind] => ask(json!({ "op": "getMenu", "kind": kind })),
        ["menus", "set", kind] => Command::Ask {
            request: json!({ "op": "setMenu", "kind": kind, "ifVersion": needs_version(if_version.take())? }),
            panel: Some(source(file.take())),
        },
        ["menus", "reset", kind] => ask(
            json!({ "op": "resetMenu", "kind": kind, "ifVersion": needs_version(if_version.take())? }),
        ),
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
    if if_revision.is_some() {
        return Err(problem(
            Exit::Usage,
            "--if-revision is only for extras set.",
        ));
    }
    if pause_seconds.is_some() {
        return Err(problem(Exit::Usage, "--for is only for listening pause."));
    }
    if file.is_some() {
        return Err(problem(
            Exit::Usage,
            "--file is only for commands that take JSON.",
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

/// Reads input and checks it is JSON.
fn read_input(
    source: &Source,
    stdin: &mut dyn Read,
    stdin_is_terminal: bool,
) -> Result<Value, Problem> {
    let mut bytes = Vec::new();
    let read = match source {
        Source::Stdin if stdin_is_terminal => {
            return Err(problem(
                Exit::Usage,
                "Give the JSON with --file <file.json>, or pipe it in.",
            ))
        }
        Source::Stdin => stdin
            .take(MAX_REQUEST as u64 + 1)
            .read_to_end(&mut bytes)
            .map(|_| ()),
        Source::File(path) => std::fs::File::open(path)
            .and_then(|file| file.take(MAX_REQUEST as u64 + 1).read_to_end(&mut bytes))
            .map(|_| ()),
    };
    read.map_err(|error| problem(Exit::Usage, format!("Could not read the input: {error}")))?;
    if bytes.len() > MAX_REQUEST {
        return Err(problem(
            Exit::Usage,
            format!("The input is larger than {}.", size_limit()),
        ));
    }
    // A file saved by Notepad may start with a byte order mark.
    let text = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
    serde_json::from_slice(text)
        .map_err(|error| problem(Exit::Usage, format!("The input is not JSON: {error}")))
}

/// The largest request the app reads, as people say it.
fn size_limit() -> String {
    format!("{} MB", MAX_REQUEST / (1024 * 1024))
}

/// Sends one request frame and reads the reply frame.
fn exchange<S: Read + Write>(stream: &mut S, request: &[u8]) -> io::Result<Vec<u8>> {
    let framed = frame(request).ok_or_else(|| io::Error::other("request too large"))?;
    stream.write_all(&framed)?;
    stream.flush()?;
    let mut header = [0u8; 4];
    stream.read_exact(&mut header)?;
    let size = frame_length(header);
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
    use std::os::windows::{
        fs::OpenOptionsExt,
        io::{AsHandle, AsRawHandle, FromRawHandle, OwnedHandle},
    };
    use switchify_panel_ipc::windows::{current_user_sid, owner_of, pipe_name, user_of};
    use windows_sys::Win32::{
        Foundation::ERROR_PIPE_BUSY,
        Storage::FileSystem::SECURITY_IDENTIFICATION,
        System::{
            Pipes::GetNamedPipeServerProcessId,
            Threading::{
                OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
                PROCESS_QUERY_LIMITED_INFORMATION,
            },
        },
    };

    /// Whether this user made the pipe, so a tool never sends a panel to a
    /// pipe another user made under this user's name. Changing a pipe's
    /// owner to someone else takes an administrator. Falls back to the user
    /// the serving process runs as.
    fn served_by(pipe: &std::fs::File, user: &str) -> bool {
        let owned = owner_of(pipe.as_handle()).is_some_and(|owner| owner == user)
            || server(pipe).is_some_and(|process| {
                user_of(process.as_handle()).is_ok_and(|owner| owner == user)
            });
        owned && served_by_the_app_beside(pipe)
    }

    /// The process serving the pipe.
    fn server(pipe: &std::fs::File) -> Option<OwnedHandle> {
        let mut pid = 0;
        // SAFETY: the pipe handle is open for the call; `pid` is writable.
        if unsafe { GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut pid) } == 0 {
            return None;
        }
        // SAFETY: opening a process by id has no preconditions; a null
        // result is checked before the handle is owned.
        let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        // SAFETY: a non-null handle from OpenProcess is valid and ours to close.
        (!process.is_null()).then(|| unsafe { OwnedHandle::from_raw_handle(process) })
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
                process.as_raw_handle(),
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
        // SAFETY: the handle came from CreateNamedPipeW and nothing else owns it.
        let server = unsafe { OwnedHandle::from_raw_handle(server) };
        let client = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .security_qos_flags(SECURITY_IDENTIFICATION)
            .open(&name)
            .unwrap();
        let me = current_user_sid().unwrap();
        // Run elevated, as CI runners are, an administrator's new objects
        // belong to the Administrators group; the process check covers that.
        let owner = owner_of(client.as_handle()).expect("the pipe has an owner");
        assert!(owner == me || owner == "S-1-5-32-544", "{owner}");
        assert!(served_by(&client, &me));
        assert!(!served_by(&client, "S-1-5-21-0-0-0-1001"));
        drop(client);
        drop(server);
    }

    pub(super) fn connect() -> Result<std::fs::File, Problem> {
        let user = current_user_sid()
            .map_err(|_| problem(Exit::Failed, "Could not tell which user this is."))?;
        let name = pipe_name(&user);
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

    pub(super) fn connect() -> Result<UnixStream, Problem> {
        use std::os::unix::fs::{FileTypeExt, MetadataExt};
        let path = switchify_panel_ipc::macos::socket_path().map_err(|_| {
            problem(
                Exit::Failed,
                "Could not find your private temporary folder.",
            )
        })?;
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
    let failure = |problem: Problem| (problem.exit, problem.to_json());
    let bytes = serde_json::to_vec(request).expect("a request is JSON");
    // The app reads at most this much; say so here rather than have it
    // hang up part way through.
    if bytes.len() > MAX_REQUEST {
        return Err(failure(problem(
            Exit::Usage,
            format!(
                "The request is larger than {}. Make the panel smaller.",
                size_limit()
            ),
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
    // stderr may share the same full pipe as stdout. Never let a diagnostic
    // prevent the watchdog (or an ordinary failure) from ending the process.
    let diagnostic = json!({ "error": error });
    let (sent, delivery) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = sent.send(writeln!(io::stderr(), "{diagnostic}"));
    });
    let _ = delivery.recv_timeout(Duration::from_secs(1));
}

fn write_line(mut writer: impl Write, text: &str) -> io::Result<()> {
    writeln!(writer, "{text}")?;
    writer.flush()
}

// Stdout silently accepts invalid handles. Use a File for redirected output
// so a missing or read-only destination cannot turn into a successful write.
#[cfg(windows)]
fn redirected_stdout(stdout: &io::Stdout) -> io::Result<std::fs::File> {
    use std::os::windows::io::{AsHandle, AsRawHandle};
    let raw = stdout.as_raw_handle();
    if raw.is_null() || raw == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
        return Err(io::Error::other("No output handle."));
    }
    stdout
        .as_handle()
        .try_clone_to_owned()
        .map(std::fs::File::from)
}

#[cfg(target_os = "macos")]
fn redirected_stdout(stdout: &io::Stdout) -> io::Result<std::fs::File> {
    use std::os::fd::AsFd;
    stdout.as_fd().try_clone_to_owned().map(std::fs::File::from)
}

fn with_timeout<T>(limit: Duration, message: &'static str, action: impl FnOnce() -> T) -> T {
    let (finished, waiting) = std::sync::mpsc::channel::<()>();
    let watchdog = std::thread::spawn(move || {
        if let Err(std::sync::mpsc::RecvTimeoutError::Timeout) = waiting.recv_timeout(limit) {
            print_error(&problem(Exit::Failed, message).to_json());
            std::process::exit(Exit::Failed as i32);
        }
    });
    let result = action();
    drop(finished);
    // Once the deadline wins, a late write cannot race the diagnostic to exit 0.
    if watchdog.join().is_err() {
        std::process::exit(Exit::Failed as i32);
    }
    result
}

fn output(text: &str) -> Exit {
    output_with_timeout(text, WAIT)
}

fn output_with_timeout(text: &str, limit: Duration) -> Exit {
    with_timeout(
        limit,
        "Command output timed out. Check saved changes before retrying.",
        || deliver(text),
    )
}

fn deliver(text: &str) -> Exit {
    let stdout = io::stdout();
    let result = if cfg!(windows) && stdout.is_terminal() {
        // Keep Rust's Unicode console handling on Windows.
        write_line(stdout, text)
    } else {
        redirected_stdout(&stdout).and_then(|file| write_line(file, text))
    };
    if result.is_err() {
        print_error(
            &problem(
                Exit::Failed,
                "Could not write command output. Check saved changes before retrying.",
            )
            .to_json(),
        );
        return Exit::Failed;
    }
    Exit::Done
}

fn run(args: &[String]) -> Exit {
    let command = match parse(args) {
        Ok(command) => command,
        Err(problem) => {
            print_error(&problem.to_json());
            return problem.exit;
        }
    };
    let (mut request, panel) = match command {
        Command::Help => return output(HELP.trim_end()),
        Command::Version => {
            return output(&format!(
                "switchify {} (protocol {PROTOCOL})",
                env!("CARGO_PKG_VERSION")
            ))
        }
        Command::Ask { request, panel } => (request, panel),
    };
    if let Some(source) = panel {
        let stdin = io::stdin();
        let terminal = stdin.is_terminal();
        match read_input(&source, &mut stdin.lock(), terminal) {
            Ok(panel) => match request["op"].as_str() {
                Some("setExtras" | "validateExtras") => request["extras"] = panel,
                Some("abbreviations") => request["action"]["text"] = panel,
                _ => request["panel"] = panel,
            },
            Err(problem) => {
                print_error(&problem.to_json());
                return problem.exit;
            }
        }
    }
    let result = with_timeout(
        WAIT,
        "Switchify PC did not answer in time. Check saved changes before retrying.",
        || ask(&request),
    );
    match result {
        Ok(result) => {
            let text = serde_json::to_string_pretty(&result).expect("a result is JSON");
            output(&text)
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

    use std::process::Stdio;
    use std::time::Instant;

    const CHILD: &str = "SWITCHIFY_TEST_UNREAD_PIPE";

    const LATE_READER: &str = "late-reader";
    const TEST_WAIT: Duration = Duration::from_millis(200);

    #[test]
    fn unread_pipe_times_out() {
        if let Ok(mode) = std::env::var(CHILD) {
            // Hold stderr so the watchdog cannot finish its diagnostic immediately.
            let _blocked = (mode == LATE_READER).then(|| io::stderr().lock());
            let text = "x".repeat(4 * 1024 * 1024);
            std::process::exit(output_with_timeout(&text, TEST_WAIT) as i32);
        }

        // Leave stdout open and unread. Bound the test even if the watchdog breaks.
        let separate = run_with_unread_pipe(Stdio::piped(), Stdio::piped(), "separate");
        let error: Value = serde_json::from_slice(&separate.stderr).unwrap();
        assert_eq!(error["error"]["code"], "failed");
        assert!(error["error"]["message"]
            .as_str()
            .unwrap()
            .contains("output timed out"));

        let (_reader, writer) = io::pipe().unwrap();
        run_with_unread_pipe(writer.try_clone().unwrap().into(), writer.into(), "shared");
        run_with_unread_pipe(Stdio::piped(), Stdio::piped(), LATE_READER);
    }

    fn run_with_unread_pipe(stdout: Stdio, stderr: Stdio, mode: &str) -> std::process::Output {
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "tests::unread_pipe_times_out", "--nocapture"])
            .env(CHILD, mode)
            .stdout(stdout)
            .stderr(stderr)
            .spawn()
            .unwrap();
        let reader = (mode == LATE_READER).then(|| {
            let mut pipe = child.stdout.take().unwrap();
            std::thread::spawn(move || {
                // Wait for the large write to begin, then unblock it after expiry.
                pipe.read_exact(&mut [0; 1024]).unwrap();
                std::thread::sleep(TEST_WAIT * 2);
                io::copy(&mut pipe, &mut io::sink()).unwrap()
            })
        });
        let start = Instant::now();
        while child.try_wait().unwrap().is_none() {
            if start.elapsed() > Duration::from_secs(10) {
                child.kill().unwrap();
                child.wait().unwrap();
                panic!("CLI stalled on an unread pipe");
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let result = child.wait_with_output().unwrap();
        if let Some(reader) = reader {
            assert!(reader.join().unwrap() > 1024 * 1024);
        }
        assert_eq!(result.status.code(), Some(1));
        result
    }

    #[test]
    fn output_requires_a_successful_write_and_flush() {
        let mut bytes = Vec::new();
        write_line(&mut bytes, "{}").unwrap();
        assert_eq!(bytes, b"{}\n");
        assert!(write_line(&mut [0u8; 1][..], "{}").is_err());
        let buffered = io::BufWriter::new(&mut [][..]);
        assert!(write_line(buffered, "{}").is_err());
    }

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
        assert!(usage("menus reset editing").contains("--if-version"));
        assert_eq!(
            request("menus reset editing --if-version 4"),
            json!({ "op": "resetMenu", "kind": "editing", "ifVersion": 4 })
        );
    }

    #[test]
    fn abbreviation_commands_require_versions_for_existing_entries() {
        for kind in ["get", "create", "delete", "update"] {
            let mut args = format!("abbreviations {kind} brb");
            if matches!(kind, "delete" | "update") {
                assert!(usage(&args).contains("--if-version"));
                args.push_str(" --if-version 2");
                assert_eq!(request(&args)["action"]["ifVersion"], 2);
            }
            assert_eq!(request(&args)["action"]["shortcut"], "brb");
        }
        assert_eq!(request("abbreviations list")["action"]["kind"], "list");
    }
    #[test]
    fn extras_commands_require_a_revision_and_use_the_existing_input_sources() {
        assert_eq!(request("extras list"), json!({"op":"listExtras"}));
        assert_eq!(
            request("extras get keyboard"),
            json!({"op":"getExtras","target":"keyboard"})
        );
        assert_eq!(
            request("extras set mouse --if-revision abc --file extras.json"),
            json!({"op":"setExtras","target":"mouse","ifRevision":"abc"})
        );
        assert_eq!(request("extras validate"), json!({"op":"validateExtras"}));
        assert!(usage("extras set keyboard").contains("--if-revision"));
        assert!(usage("extras get keyboard --if-revision abc").contains("--if-revision"));
        assert!(usage("extras set keyboard --if-version 1").contains("--if-revision"));
        for (command, source) in [
            (
                "extras set keyboard --if-revision abc --file extras.json",
                Source::File("extras.json".into()),
            ),
            ("extras validate --file -", Source::Stdin),
        ] {
            assert!(
                matches!(parse(&args(command)).unwrap(), Command::Ask {panel: Some(got), ..} if got == source)
            );
        }
    }

    #[test]
    fn listening_commands_take_a_time_only_for_a_pause() {
        for kind in ["status", "pause", "resume"] {
            assert_eq!(
                request(&format!("listening {kind}")),
                json!({"op":"listening","action":{"kind":kind}})
            );
        }
        assert_eq!(
            request("listening pause --for 90"),
            json!({"op":"listening","action":{"kind":"pause","resumeAfterSeconds":90}})
        );
        assert!(usage("listening pause --for soon").contains("--for needs a whole number"));
        assert!(usage("listening pause --for").contains("needs a value"));
        assert!(usage("listening resume --for 90").contains("--for is only"));
        assert!(usage("status --for 90").contains("--for is only"));
        assert!(usage("listening").contains("Unknown command"));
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
            |bytes: &[u8], terminal: bool| read_input(&Source::Stdin, &mut &bytes[..], terminal);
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
        let large = vec![b' '; MAX_REQUEST + 1];
        assert!(read(&large, false).unwrap_err().message.contains("larger"));
        let missing = read_input(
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
        frame(bytes).unwrap()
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
