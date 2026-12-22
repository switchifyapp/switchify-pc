//! Word suggestions from TextSlinger, run by the bundled runtime.
//!
//! The worker starts the runtime's Python with `bridge.py` and talks to it
//! over private framed pipes (see `resources/textslinger/bridge.py`). The
//! child inherits the worker's containment: its Windows kill-on-close job, or
//! its macOS process group, so it never outlives the worker.
use super::worker::{receive, send};
use crate::prediction::{
    model::{Predict, Prediction},
    nearby::{correctable, KeyPosition},
};
use serde::Deserialize;
use std::{
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc,
    thread::JoinHandle,
    time::{Duration, Instant},
};

/// Loading imports Python and maps the model. A cold disk after a restart, or
/// an antivirus scan of the runtime's files, can make the first start slow.
const STARTUP: Duration = Duration::from_secs(90);
/// Within the worker's slow-call allowance and the parent's reply deadline.
const REPLY: Duration = Duration::from_millis(1200);

/// The bridge argument that keeps the neural model off.
pub(in crate::prediction) const NO_NEURAL: &str = "--no-neural";
/// The bridge argument that keeps the neural model for `more`.
pub(in crate::prediction) const NEURAL_ON_REQUEST: &str = "--neural-on-request";

/// The command that starts the bridge with the runtime in `runtime`.
pub(in crate::prediction) fn command(
    runtime: &Path,
    model: super::Model,
) -> Result<Vec<String>, ()> {
    #[derive(Deserialize)]
    struct Manifest {
        format_version: u32,
        python: String,
    }
    let manifest: Manifest =
        serde_json::from_slice(&std::fs::read(runtime.join("manifest.json")).map_err(|_| ())?)
            .map_err(|_| ())?;
    if manifest.format_version != 1 {
        return Err(());
    }
    let python = runtime.join(&manifest.python);
    let bridge: PathBuf = runtime.parent().ok_or(())?.join("bridge.py");
    // The interpreter must be inside the runtime, never a path the manifest
    // points elsewhere.
    let inside = python
        .canonicalize()
        .ok()
        .zip(runtime.canonicalize().ok())
        .is_some_and(|(python, runtime)| python.starts_with(runtime));
    if !inside || !bridge.is_file() {
        return Err(());
    }
    let text = |path: &Path| path.to_str().map(str::to_owned).ok_or(());
    let mut argv = vec![
        text(&python)?,
        // Isolated: no user site-packages or PYTHON* variables. No bytecode
        // is written, since the runtime may be in a read-only folder.
        "-I".into(),
        "-B".into(),
        text(&bridge)?,
        "--runtime".into(),
        text(runtime)?,
    ];
    match model {
        super::Model::Small => argv.push(NO_NEURAL.into()),
        super::Model::OnRequest => argv.push(NEURAL_ON_REQUEST.into()),
        super::Model::Automatic => {}
    }
    Ok(argv)
}

pub(in crate::prediction) struct TextSlinger {
    pub(in crate::prediction) child: Child,
    pub(in crate::prediction) input: Option<ChildStdin>,
    replies: mpsc::Receiver<Result<serde_json::Value, ()>>,
    reader: Option<JoinHandle<()>>,
    healthy: bool,
    sequence: u64,
    refinement: Option<Refinement>,
    /// Whether the neural model may answer `more`: it was started for that
    /// and has not stopped.
    on_request: bool,
    /// Whether the last `more` ran out of time.
    late: bool,
}

struct Refinement {
    prefix: String,
    corrections: bool,
}

impl TextSlinger {
    /// Starts the bridge and waits until it has loaded the model.
    pub(in crate::prediction) fn launch(argv: &[String]) -> Result<Self, ()> {
        Self::launch_within(argv, STARTUP)
    }

    pub(in crate::prediction) fn launch_within(
        argv: &[String],
        startup: Duration,
    ) -> Result<Self, ()> {
        let mut command = Command::new(argv.first().filter(|arg| !arg.is_empty()).ok_or(())?);
        command.args(&argv[1..]);
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000); // CREATE_NO_WINDOW
        }
        // Tests start many bridges at once on a busy machine: their verdict
        // that the neural model is too slow must not reach the app's bridges,
        // and the test of the neural model checks that it works, not its speed.
        #[cfg(test)]
        command
            .env(
                "SWITCHIFY_NEURAL_SLOW_MARKER",
                std::env::temp_dir().join(format!(
                    "switchify-test-neural-too-slow-{}",
                    std::process::id()
                )),
            )
            .env("SWITCHIFY_NEURAL_SPEED_SECONDS", "10")
            .env("SWITCHIFY_NEURAL_LOAD_SECONDS", "170");
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| ())?;
        let input = child.stdin.take();
        let Some(mut output) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(());
        };
        let (tx, replies) = mpsc::sync_channel(1);
        let reader = std::thread::spawn(move || loop {
            let result = receive::<serde_json::Value>(&mut output);
            let failed = result.is_err();
            if tx.send(result).is_err() || failed {
                break;
            }
        });
        let mut adapter = Self {
            child,
            input,
            replies,
            reader: Some(reader),
            healthy: true,
            sequence: 0,
            refinement: None,
            on_request: argv.iter().any(|arg| arg == NEURAL_ON_REQUEST),
            late: false,
        };
        match adapter.reply(startup) {
            Ok(ready) if ready == serde_json::json!({"ready": true}) => Ok(adapter),
            _ => {
                adapter.healthy = false;
                Err(())
            }
        }
    }

    pub(in crate::prediction) fn reply(
        &mut self,
        deadline: Duration,
    ) -> Result<serde_json::Value, ()> {
        self.replies.recv_timeout(deadline).map_err(|_| ())?
    }

    fn query(
        &mut self,
        before: &str,
        prefix: &str,
        keys: &[KeyPosition],
    ) -> Result<Prediction, ()> {
        if !self.healthy {
            return Err(());
        }
        self.next_sequence()?;
        let mut request = serde_json::json!({"id": self.sequence, "before": before, "prefix": prefix, "refine": true});
        // Keys only matter when the bridge may correct this prefix.
        let corrections = !keys.is_empty() && correctable(prefix);
        if corrections {
            request["keys"] = serde_json::to_value(keys).map_err(|_| ())?;
        }
        let mut value = self.exchange(&request)?;
        if let Some(pending) = value
            .as_object_mut()
            .and_then(|reply| reply.remove("pending"))
        {
            if pending != true {
                return Err(());
            }
            self.refinement = Some(Refinement {
                prefix: prefix.to_owned(),
                corrections,
            });
        }
        prediction_reply(value, self.sequence, prefix, corrections)
    }

    fn next_sequence(&mut self) -> Result<(), ()> {
        self.sequence = self.sequence.checked_add(1).ok_or(())?;
        Ok(())
    }

    /// Whether the neural model is ready. Once it cannot run or has stopped,
    /// it is not asked about again.
    fn neural_ready(&mut self) -> Result<bool, ()> {
        let status = self.exchange(&serde_json::json!({"neural": true}))?;
        match status.get("neural").and_then(serde_json::Value::as_str) {
            Some("ready") => Ok(true),
            Some("loading") => Ok(false),
            Some("absent" | "unsupported" | "unavailable") => {
                self.on_request = false;
                Ok(false)
            }
            _ => Err(()),
        }
    }

    /// Asks for words other than `shown`, and whether any may follow.
    fn ask_more(&mut self, before: &str, prefix: &str, shown: &[String]) -> Result<bool, ()> {
        self.next_sequence()?;
        let value = self.exchange(&serde_json::json!({
            "id": self.sequence, "before": before, "prefix": prefix, "more": shown
        }))?;
        if self.noted_late(&value) || value == serde_json::json!({"id": self.sequence, "words": []})
        {
            return Ok(false);
        }
        if value != serde_json::json!({"id": self.sequence, "words": [], "pending": true}) {
            return Err(());
        }
        self.refinement = Some(Refinement {
            prefix: prefix.to_owned(),
            corrections: false,
        });
        Ok(true)
    }

    /// Whether a reply says the neural model ran out of time.
    fn noted_late(&mut self, value: &serde_json::Value) -> bool {
        self.late = *value == serde_json::json!({"id": self.sequence, "late": true});
        self.late
    }

    /// The answer of an exchange. A failed one makes the bridge unusable, so
    /// a late reply never answers another request.
    fn checked(&mut self, answer: Result<bool, ()>) -> bool {
        self.healthy &= answer.is_ok();
        answer.unwrap_or(false)
    }

    fn exchange(&mut self, request: &serde_json::Value) -> Result<serde_json::Value, ()> {
        send(self.input.as_mut().ok_or(())?, request)?;
        self.reply(REPLY)
    }

    fn poll_refinement(&mut self, pending: Refinement) -> Result<Option<Prediction>, ()> {
        let value = self.exchange(&serde_json::json!({"poll": self.sequence}))?;
        if value == serde_json::json!({"id": self.sequence, "pending": true}) {
            self.refinement = Some(pending);
            return Ok(None);
        }
        if self.noted_late(&value) {
            return Ok(None);
        }
        let prediction =
            prediction_reply(value, self.sequence, &pending.prefix, pending.corrections)?;
        Ok(prediction.words[0].is_some().then_some(prediction))
    }
}

/// Checks a reply against the request it answers. Words of anything but
/// ASCII letters and apostrophes are dropped, and so are words that do not
/// complete the prefix, compared without regard to case, unless `corrections`
/// allows a word that replaces it; anything else in the reply makes it
/// invalid. A completion may differ in case from what was typed, as "I" for
/// "i": accepting it restores the capital.
pub(in crate::prediction) fn prediction_reply(
    value: serde_json::Value,
    sequence: u64,
    prefix: &str,
    corrections: bool,
) -> Result<Prediction, ()> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Reply {
        id: u64,
        words: Vec<String>,
    }
    let reply: Reply = serde_json::from_value(value).map_err(|_| ())?;
    if reply.id != sequence || reply.words.len() > super::SLOTS {
        return Err(());
    }
    let prefix = prefix.to_lowercase();
    let mut words = reply.words.into_iter().filter(|word| {
        !word.is_empty()
            && word.len() <= 128
            && word.chars().all(|c| c.is_ascii_alphabetic() || c == '\'')
            && (corrections || word.to_ascii_lowercase().starts_with(&prefix))
    });
    Ok(Prediction {
        words: std::array::from_fn(|_| words.next()),
    })
}

impl Predict for TextSlinger {
    fn predict(&mut self, before: &str, prefix: &str) -> Result<Prediction, ()> {
        self.predict_near(before, prefix, &[])
    }
    fn predict_near(
        &mut self,
        before: &str,
        prefix: &str,
        keys: &[KeyPosition],
    ) -> Result<Prediction, ()> {
        self.reset();
        let result = self.query(before, prefix, keys);
        // Never let a late response answer another request after a timeout.
        self.healthy &= result.is_ok();
        result
    }

    fn pending(&self) -> bool {
        self.healthy && self.refinement.is_some()
    }

    fn reset(&mut self) {
        self.refinement = None;
    }

    fn offers_more(&mut self) -> bool {
        if !self.healthy || !self.on_request {
            return false;
        }
        let ready = self.neural_ready();
        self.checked(ready)
    }

    fn more(&mut self, before: &str, prefix: &str, shown: &[String]) -> bool {
        if !self.offers_more() {
            return false;
        }
        self.reset();
        let asked = self.ask_more(before, prefix, shown);
        self.checked(asked)
    }

    fn more_was_late(&self) -> bool {
        self.late
    }

    fn poll(&mut self) -> Option<Prediction> {
        let pending = self.refinement.take()?;
        match self.poll_refinement(pending) {
            Ok(prediction) => prediction,
            Err(()) => {
                self.healthy = false;
                None
            }
        }
    }
}

impl Drop for TextSlinger {
    fn drop(&mut self) {
        if self.healthy {
            if let Some(mut input) = self.input.take() {
                let _ = send(&mut input, &serde_json::json!({"shutdown": true}));
            }
            let until = Instant::now() + Duration::from_secs(2);
            while self.child.try_wait().ok().flatten().is_none() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        // A failed query has already used up to 1.2 seconds of the parent's
        // reply deadline, so an unhealthy helper is not given time to stop.
        drop(self.input.take());
        let _ = self.child.kill();
        let _ = self.child.wait();
        // Drop the receiving end first: a reader blocked delivering a reply
        // nobody will read then fails its send and exits instead of hanging.
        let (_, closed) = mpsc::sync_channel(0);
        drop(std::mem::replace(&mut self.replies, closed));
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}
