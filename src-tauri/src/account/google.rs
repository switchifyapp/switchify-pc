use super::{Account, AccountView, Config, Response, SessionSource};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use reqwest::Url;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;

const FAILED: &str = "Could not sign in with Google. Try again or use an email code.";
const WAIT: Duration = Duration::from_secs(300);

impl Account {
    pub(crate) async fn sign_in_with_google(
        &self,
        notify: impl FnOnce(&AccountView),
        open: impl FnOnce(String) -> Result<(), String> + Send + 'static,
    ) -> Result<AccountView, String> {
        let config = self.config()?;
        let (cancel, mut cancelled) = tokio::sync::oneshot::channel();
        let pending = {
            let mut data = self.signed_out().await?;
            if data.pending_email.is_some() {
                return Err("Finish or cancel email sign-in first.".into());
            }
            data.google_error = None;
            data.google_cancel = Some(cancel);
            self.view_of(&data)
        };
        notify(&pending);
        let result = tokio::select! {
            _ = &mut cancelled => return Ok(self.current_view().await),
            result = timeout(WAIT, self.google_exchange(config, open)) =>
                result.unwrap_or_else(|_| Err("Google sign-in timed out. Try again.".into())),
        };
        let mut data = self.lock(false).await;
        // A cancellation can win the lock after the HTTP response arrives.
        // Never clear a newer attempt or save a cancelled session.
        if cancelled.try_recv() != Err(tokio::sync::oneshot::error::TryRecvError::Empty) {
            return Ok(self.view_of(&data));
        }
        data.google_cancel = None;
        let error = match result {
            Ok(response) if (200..300).contains(&response.status) => {
                return self
                    .save_sign_in(data, &response.body, SessionSource::Google)
                    .await;
            }
            Ok(_) => FAILED.into(),
            Err(error) => error,
        };
        // The initiating Account page may have unmounted while the browser was open.
        data.google_error = Some(error.clone());
        Err(error)
    }

    async fn google_exchange(
        &self,
        config: &Config,
        open: impl FnOnce(String) -> Result<(), String> + Send + 'static,
    ) -> Result<Response, String> {
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .await
            .map_err(|_| FAILED)?;
        let address = listener.local_addr().map_err(|_| FAILED)?;
        let path = format!("/switchify/{}", random_value());
        let verifier = random_value();
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let mut url =
            Url::parse(&format!("{}/auth/v1/authorize", config.url)).map_err(|_| FAILED)?;
        url.query_pairs_mut()
            .append_pair("provider", "google")
            .append_pair("redirect_to", &format!("http://{address}{path}"))
            .append_pair("code_challenge", &challenge)
            .append_pair("code_challenge_method", "s256")
            .append_pair("prompt", "select_account");
        tokio::task::spawn_blocking(move || open(url.into()))
            .await
            .map_err(|_| FAILED)??;
        let code = wait_for_code(listener, &path).await?;
        self.transport
            .post(
                config,
                "/auth/v1/token?grant_type=pkce",
                None,
                json!({"auth_code": code, "code_verifier": verifier}),
            )
            .await
    }
}

fn random_value() -> String {
    URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>())
}

async fn wait_for_code(listener: TcpListener, path: &str) -> Result<String, String> {
    loop {
        let (mut stream, _) = listener.accept().await.map_err(|_| FAILED)?;
        // Browsers can open speculative connections before the redirect.
        let Ok(Some(result)) = timeout(Duration::from_secs(2), callback(&mut stream, path)).await
        else {
            continue;
        };
        return result;
    }
}

async fn callback(stream: &mut TcpStream, path: &str) -> Option<Result<String, String>> {
    let mut reader = BufReader::new(stream.take(16384));
    let mut line = String::new();
    reader.read_line(&mut line).await.ok()?;
    let target = line.strip_prefix("GET ")?.strip_suffix(" HTTP/1.1\r\n")?;
    let (received, query) = target.split_once('?')?;
    if received != path {
        return None;
    }
    let url = Url::parse(&format!("http://localhost/?{query}")).ok()?;
    let result = if url
        .query_pairs()
        .any(|(key, _)| key == "error" || key == "error_code")
    {
        Err("Google sign-in was cancelled or declined.".into())
    } else {
        let (_, code) = url
            .query_pairs()
            .find(|(key, value)| key == "code" && !value.is_empty())?;
        Ok(code.into_owned())
    };
    loop {
        line.clear();
        if reader.read_line(&mut line).await.ok()? == 0 {
            return None;
        }
        if line == "\r\n" {
            break;
        }
    }
    // The browser may already have closed. The code exchange still matters.
    let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\nReturn to Switchify PC to check your sign-in. You can close this tab.").await;
    Some(result)
}
