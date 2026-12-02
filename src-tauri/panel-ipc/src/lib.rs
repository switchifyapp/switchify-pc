//! What Switchify PC and its `switchify` command-line tool share about how
//! they talk: the protocol version, the size limits, the framing, the
//! failure codes, and where each finds the other (a per-user named pipe on
//! Windows, a socket in the user's private temporary folder on macOS). Both
//! sides use this crate, so neither can drift from the other.

/// Raised when a request or reply changes in a way an older tool would
/// misread. The tool reports it with `switchify status`.
pub const PROTOCOL: u32 = 1;

/// Largest request frame. A full panel is a few tens of kilobytes.
pub const MAX_REQUEST: usize = 1024 * 1024;

/// Largest reply frame the tool reads. A full set of panels is well under a
/// megabyte.
pub const MAX_REPLY: usize = 64 * 1024 * 1024;

/// `bytes` as one frame: a big-endian length, then the bytes. `None` when
/// they are too many for the length to say.
pub fn frame(bytes: &[u8]) -> Option<Vec<u8>> {
    let length = u32::try_from(bytes.len()).ok()?;
    let mut out = Vec::with_capacity(bytes.len() + 4);
    out.extend_from_slice(&length.to_be_bytes());
    out.extend_from_slice(bytes);
    Some(out)
}

/// How many bytes follow a frame's length header.
pub fn frame_length(header: [u8; 4]) -> usize {
    u32::from_be_bytes(header) as usize
}

/// Why a request failed, as the app names it in a reply and the tool maps
/// it to an exit code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Code {
    BadRequest,
    NotAllowed,
    Invalid,
    NotFound,
    Conflict,
    Failed,
}

impl Code {
    pub const ALL: [Self; 6] = [
        Self::BadRequest,
        Self::NotAllowed,
        Self::Invalid,
        Self::NotFound,
        Self::Conflict,
        Self::Failed,
    ];

    /// The name a reply carries.
    pub fn name(self) -> &'static str {
        match self {
            Self::BadRequest => "badRequest",
            Self::NotAllowed => "notAllowed",
            Self::Invalid => "invalid",
            Self::NotFound => "notFound",
            Self::Conflict => "conflict",
            Self::Failed => "failed",
        }
    }

    /// The code a reply names, if this build knows it.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|code| code.name() == name)
    }
}

#[cfg(windows)]
pub mod windows {
    //! The pipe, and the users behind it.
    use std::io;
    use std::os::windows::io::{AsRawHandle, BorrowedHandle};
    use windows_sys::Win32::{
        Foundation::{CloseHandle, LocalFree},
        Security::{
            Authorization::{ConvertSidToStringSidW, GetSecurityInfo, SE_KERNEL_OBJECT},
            GetTokenInformation, TokenUser, OWNER_SECURITY_INFORMATION, PSID, TOKEN_QUERY,
            TOKEN_USER,
        },
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    };

    /// The pipe's name for a user, by their security identifier. Other users
    /// cannot open it; the name only keeps users apart.
    pub fn pipe_name(sid: &str) -> String {
        format!(r"\\.\pipe\com.enaboapps.switchify.pc.panels.{sid}")
    }

    /// The security identifier of the user this process runs as.
    pub fn current_user_sid() -> io::Result<String> {
        // SAFETY: GetCurrentProcess has no preconditions, and its pseudo
        // handle is valid for the life of the process and needs no closing.
        user_of(unsafe { BorrowedHandle::borrow_raw(GetCurrentProcess()) })
    }

    /// The security identifier of the user a process runs as.
    pub fn user_of(process: BorrowedHandle<'_>) -> io::Result<String> {
        let mut token = std::ptr::null_mut();
        // SAFETY: `process` is an open process handle for the call; `token`
        // is a writable out pointer.
        if unsafe { OpenProcessToken(process.as_raw_handle(), TOKEN_QUERY, &mut token) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let token = Token(token);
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

    /// The user who owns a kernel object such as a pipe, as SID text. For a
    /// pipe instance this is the owner its first instance set. Read from the
    /// object itself, so it works across integrity levels.
    pub fn owner_of(object: BorrowedHandle<'_>) -> Option<String> {
        let mut owner: PSID = std::ptr::null_mut();
        let mut descriptor = std::ptr::null_mut();
        // SAFETY: `object` is open for the call; the out pointers are
        // writable and the descriptor is freed below.
        let status = unsafe {
            GetSecurityInfo(
                object.as_raw_handle(),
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

    /// A token handle, closed when dropped.
    struct Token(windows_sys::Win32::Foundation::HANDLE);
    impl Drop for Token {
        fn drop(&mut self) {
            // SAFETY: the token was opened by OpenProcessToken and is closed once.
            unsafe { CloseHandle(self.0) };
        }
    }
}

#[cfg(target_os = "macos")]
pub mod macos {
    //! The socket.
    use std::io;
    use std::path::PathBuf;

    /// The socket's file name in the user's private temporary folder.
    pub const SOCKET_NAME: &str = "com.enaboapps.switchify.pc.panels.sock";

    /// Where the socket lives: the user's private temporary folder, which
    /// the system makes for each user and no one else can write to. Found
    /// through the system, not the environment, and short, so the path stays
    /// inside a socket path's 104 bytes.
    pub fn socket_path() -> io::Result<PathBuf> {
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
            return Err(io::Error::other("no private temporary folder"));
        }
        // The length counts the terminating zero.
        buffer.truncate(length - 1);
        Ok(PathBuf::from(std::ffi::OsString::from_vec(buffer)).join(SOCKET_NAME))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_is_a_length_then_the_bytes() {
        let framed = frame(b"{}").unwrap();
        assert_eq!(framed, [0, 0, 0, 2, b'{', b'}']);
        assert_eq!(
            frame_length([framed[0], framed[1], framed[2], framed[3]]),
            2
        );
        assert_eq!(frame_length(u32::MAX.to_be_bytes()), u32::MAX as usize);
    }

    #[test]
    fn every_code_has_one_name_that_reads_back() {
        let names: std::collections::HashSet<_> =
            Code::ALL.iter().map(|code| code.name()).collect();
        assert_eq!(names.len(), Code::ALL.len());
        for code in Code::ALL {
            assert_eq!(Code::from_name(code.name()), Some(code));
        }
        assert_eq!(Code::from_name("somethingNew"), None);
    }

    #[cfg(windows)]
    #[test]
    fn the_pipe_is_named_for_this_user() {
        let sid = windows::current_user_sid().unwrap();
        assert!(sid.starts_with("S-1-"));
        assert_eq!(
            windows::pipe_name(&sid),
            format!(r"\\.\pipe\com.enaboapps.switchify.pc.panels.{sid}")
        );
    }
}
