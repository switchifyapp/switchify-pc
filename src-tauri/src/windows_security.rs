use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Security::{GetTokenInformation, TokenUIAccess, TOKEN_QUERY};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

pub fn has_ui_access() -> bool {
    ui_access_from_result(query_ui_access())
}

fn ui_access_from_result(result: windows::core::Result<bool>) -> bool {
    result.unwrap_or(false)
}

fn query_ui_access() -> windows::core::Result<bool> {
    let mut token = HANDLE::default();
    // SAFETY: GetCurrentProcess returns a pseudo-handle that needs no closing, and
    // `token` is a live local that receives the token, closed below.
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)? };
    let result = (|| {
        let mut enabled = 0u32;
        let mut returned = 0u32;
        // SAFETY: `token` is the token opened above and still open. The buffer is
        // `enabled`, a live `u32`, and its size is passed, which is the size TokenUIAccess
        // writes.
        unsafe {
            GetTokenInformation(
                token,
                TokenUIAccess,
                Some((&raw mut enabled).cast()),
                std::mem::size_of::<u32>() as u32,
                &mut returned,
            )?;
        }
        Ok(enabled != 0)
    })();
    // SAFETY: `token` was opened above, is not used after this, and is closed once.
    let _ = unsafe { CloseHandle(token) };
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn querying_the_current_token_succeeds() {
        assert!(query_ui_access().is_ok());
    }

    #[test]
    fn token_results_fail_closed() {
        assert!(ui_access_from_result(Ok(true)));
        assert!(!ui_access_from_result(Ok(false)));
        assert!(!ui_access_from_result(Err(
            windows::core::Error::from_hresult(windows::core::HRESULT(0x80004005u32 as i32))
        )));
    }
}
