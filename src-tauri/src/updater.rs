use std::{
    future::Future,
    pin::Pin,
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use tauri_plugin_updater::Update;
use tokio::sync::{watch, Notify};

type DownloadFuture<'a> = Pin<Box<dyn Future<Output = Result<Vec<u8>, String>> + Send + 'a>>;

pub trait UpdateArtifact: Clone + Send + Sync + 'static {
    fn version(&self) -> &str;
    fn download<'a>(
        &'a self,
        on_chunk: Box<dyn FnMut(usize, Option<u64>) + Send + 'a>,
    ) -> DownloadFuture<'a>;
    fn install(&self, bytes: &[u8]) -> Result<(), String>;
}

impl UpdateArtifact for Update {
    fn version(&self) -> &str {
        &self.version
    }

    fn download<'a>(
        &'a self,
        on_chunk: Box<dyn FnMut(usize, Option<u64>) + Send + 'a>,
    ) -> DownloadFuture<'a> {
        Box::pin(async move {
            Update::download(self, on_chunk, || {})
                .await
                .map_err(|error| error.to_string())
        })
    }

    fn install(&self, bytes: &[u8]) -> Result<(), String> {
        Update::install(self, bytes).map_err(|error| error.to_string())
    }
}

/// Which releases this install is offered. Stable is offered stable releases
/// only; Pre-release is offered release candidates as well.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum UpdateChannel {
    Stable,
    Prerelease,
}

/// The update feed files the release workflow publishes, by channel. See
/// `scripts/update-channel.mjs`.
const STABLE_FEED: &str = "latest.json";
const PRERELEASE_FEED: &str = "prerelease.json";

impl UpdateChannel {
    /// The channel a build belongs to when the user has not chosen one: a
    /// pre-release build follows pre-releases, a stable build stable ones.
    pub fn of_build(version: &semver::Version) -> Self {
        if version.pre.is_empty() {
            Self::Stable
        } else {
            Self::Prerelease
        }
    }

    /// The channel the user chose, or else the build's own.
    pub fn effective(chosen: Option<Self>, running: &semver::Version) -> Self {
        chosen.unwrap_or_else(|| Self::of_build(running))
    }

    fn feed(self) -> &'static str {
        match self {
            Self::Stable => STABLE_FEED,
            Self::Prerelease => PRERELEASE_FEED,
        }
    }
}

/// Reads a saved channel leniently. A value this build does not know, such
/// as a channel saved by a newer build, reads as no choice rather than
/// failing the whole settings load. The same holds for a save from the
/// window, which only ever offers the known channels.
pub fn deserialize_channel<'de, D>(deserializer: D) -> Result<Option<UpdateChannel>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(value.and_then(|value| serde_json::from_value(value).ok()))
}

/// The feed URL for `channel`, made from the feed this build was configured
/// with. Only a release feed (one ending in a channel's file name) is
/// switched; any other configured feed is a custom one and is left alone.
pub fn channel_endpoint(configured: &str, channel: UpdateChannel) -> Option<String> {
    let (base, file) = configured.rsplit_once('/')?;
    (file == STABLE_FEED || file == PRERELEASE_FEED).then(|| format!("{base}/{}", channel.feed()))
}

/// Whether an install on `channel` may install the version a feed offers.
/// The stable channel never installs a pre-release, whatever the feed holds.
/// Otherwise the offered version must be newer than the running one, which is
/// the updater's own rule, so leaving pre-releases never downgrades.
pub fn accepts_update(
    channel: UpdateChannel,
    current: &semver::Version,
    offered: &semver::Version,
) -> bool {
    if channel == UpdateChannel::Stable && !offered.pre.is_empty() {
        return false;
    }
    offered > current
}

#[derive(Debug, PartialEq, Eq)]
pub enum DownloadResult {
    Complete(Result<Vec<u8>, String>),
    Cancelled,
}

pub async fn download_with_cancel<U, F>(
    update: &U,
    mut cancel_receiver: watch::Receiver<bool>,
    on_chunk: F,
) -> DownloadResult
where
    U: UpdateArtifact,
    F: FnMut(usize, Option<u64>) + Send,
{
    let mut download = update.download(Box::new(on_chunk));
    tokio::select! {
        result = &mut download => DownloadResult::Complete(result),
        changed = cancel_receiver.changed() => {
            if changed.is_ok() && *cancel_receiver.borrow() {
                DownloadResult::Cancelled
            } else {
                DownloadResult::Complete(download.await)
            }
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum UpdateStatus {
    Unconfigured,
    Idle,
    Checking,
    Available,
    Downloading,
    ReadyToInstall,
    Applying,
    Current,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum RetryAction {
    Check,
    Download,
    Install,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UpdateView {
    pub status: UpdateStatus,
    pub version: Option<String>,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub error: Option<String>,
    pub retry_action: Option<RetryAction>,
}

impl Default for UpdateView {
    fn default() -> Self {
        Self::unconfigured()
    }
}

impl UpdateView {
    pub fn unconfigured() -> Self {
        Self::new(UpdateStatus::Unconfigured)
    }

    pub fn idle() -> Self {
        Self::new(UpdateStatus::Idle)
    }

    pub fn checking() -> Self {
        Self::new(UpdateStatus::Checking)
    }

    pub fn current() -> Self {
        Self::new(UpdateStatus::Current)
    }

    pub fn available(version: String) -> Self {
        Self {
            status: UpdateStatus::Available,
            version: Some(version),
            ..Self::new(UpdateStatus::Available)
        }
    }

    pub fn downloading(version: String) -> Self {
        Self {
            status: UpdateStatus::Downloading,
            version: Some(version),
            ..Self::new(UpdateStatus::Downloading)
        }
    }

    pub fn ready(version: String, downloaded_bytes: u64, total_bytes: Option<u64>) -> Self {
        Self {
            status: UpdateStatus::ReadyToInstall,
            version: Some(version),
            downloaded_bytes,
            total_bytes,
            error: None,
            retry_action: None,
        }
    }

    pub fn applying(version: String, downloaded_bytes: u64, total_bytes: Option<u64>) -> Self {
        Self {
            status: UpdateStatus::Applying,
            version: Some(version),
            downloaded_bytes,
            total_bytes,
            error: None,
            retry_action: None,
        }
    }

    pub fn failed(version: Option<String>, error: String, retry_action: RetryAction) -> Self {
        Self {
            status: UpdateStatus::Failed,
            version,
            downloaded_bytes: 0,
            total_bytes: None,
            error: Some(error),
            retry_action: Some(retry_action),
        }
    }

    pub fn cancelled(version: String) -> Self {
        Self {
            status: UpdateStatus::Cancelled,
            version: Some(version),
            downloaded_bytes: 0,
            total_bytes: None,
            error: None,
            retry_action: Some(RetryAction::Download),
        }
    }

    fn new(status: UpdateStatus) -> Self {
        Self {
            status,
            version: None,
            downloaded_bytes: 0,
            total_bytes: None,
            error: None,
            retry_action: None,
        }
    }
}

/// Tauri event carrying download progress. Progress travels on this small
/// event instead of the full `AppState` so a large download cannot flood
/// state emission, the tray and the webview.
pub const PROGRESS_EVENT: &str = "update-progress";

/// Minimum spacing between progress events.
pub const PROGRESS_INTERVAL: Duration = Duration::from_millis(250);

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProgress {
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
}

impl UpdateProgress {
    fn percent(&self) -> Option<u64> {
        self.total_bytes
            .filter(|total| *total > 0)
            .map(|total| (self.downloaded_bytes.min(total) * 100) / total)
    }

    fn complete(&self) -> bool {
        self.total_bytes
            .is_some_and(|total| total > 0 && self.downloaded_bytes >= total)
    }
}

/// Byte counter shared with the download callback without touching the
/// application state mutex. A total of zero means the size is unknown.
#[derive(Debug, Default)]
pub struct ProgressCounter {
    downloaded: AtomicU64,
    total: AtomicU64,
}

impl ProgressCounter {
    pub fn add(&self, chunk: usize, total: Option<u64>) -> UpdateProgress {
        if let Some(total) = total {
            self.total.store(total, Ordering::Relaxed);
        }
        self.downloaded.fetch_add(chunk as u64, Ordering::Relaxed);
        self.current()
    }

    pub fn current(&self) -> UpdateProgress {
        let total = self.total.load(Ordering::Relaxed);
        UpdateProgress {
            downloaded_bytes: self.downloaded.load(Ordering::Relaxed),
            total_bytes: (total > 0).then_some(total),
        }
    }
}

/// Decides which progress samples are worth emitting. After the first sample,
/// one is emitted only when the interval has elapsed since the last emission
/// and, when the total is known, the whole percentage has changed, so
/// whichever gate is less frequent wins. The completing sample is always
/// emitted, once, so the bar finishes promptly.
#[derive(Debug)]
pub struct ProgressThrottle {
    interval: Duration,
    last_at: Option<Instant>,
    last_percent: Option<u64>,
    finished: bool,
}

impl Default for ProgressThrottle {
    fn default() -> Self {
        Self::new(PROGRESS_INTERVAL)
    }
}

impl ProgressThrottle {
    pub fn new(interval: Duration) -> Self {
        Self {
            interval,
            last_at: None,
            last_percent: None,
            finished: false,
        }
    }

    pub fn observe(&mut self, now: Instant, progress: UpdateProgress) -> bool {
        if self.finished {
            return false;
        }
        let percent = progress.percent();
        let emit = if progress.complete() {
            self.finished = true;
            true
        } else {
            match self.last_at {
                None => true,
                Some(last) => {
                    now.saturating_duration_since(last) >= self.interval
                        && (percent.is_none() || percent != self.last_percent)
                }
            }
        };
        if emit {
            self.last_at = Some(now);
            self.last_percent = percent;
        }
        emit
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    Check,
    Download,
    Install,
}

#[derive(Default)]
struct RuntimeData<U> {
    active: Option<Operation>,
    available: Option<U>,
    downloaded: Option<Vec<u8>>,
    cancel_download: Option<watch::Sender<bool>>,
    /// A check for a new channel is waiting to run.
    channel_check_pending: bool,
}

/// The second field wakes callers waiting for an operation to finish.
pub struct UpdateManager<U = Update>(Mutex<RuntimeData<U>>, Notify);

impl<U> Default for UpdateManager<U> {
    fn default() -> Self {
        Self(
            Mutex::new(RuntimeData {
                active: None,
                available: None,
                downloaded: None,
                cancel_download: None,
                channel_check_pending: false,
            }),
            Notify::new(),
        )
    }
}

impl<U: Clone> UpdateManager<U> {
    pub fn begin(&self, operation: Operation) -> bool {
        let mut data = self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if data.active.is_some() {
            return false;
        }
        data.active = Some(operation);
        true
    }

    pub fn finish(&self, operation: Operation) {
        let mut data = self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if data.active == Some(operation) {
            data.active = None;
        }
        if operation == Operation::Download {
            data.cancel_download = None;
        }
        drop(data);
        self.1.notify_waiters();
    }

    /// Begins `operation`, first waiting out a check in progress. A check can
    /// run unannounced over a download waiting to install, so a press of
    /// Install or Check during it is carried out once it ends, not dropped.
    /// Returns false if another kind of operation is active.
    pub async fn begin_after_check(&self, operation: Operation) -> bool {
        self.begin_waiting(operation, |active| active == Operation::Check)
            .await
    }

    /// Begins `operation` once nothing else is running, whatever it is. A
    /// check after a channel change runs even when a download held the gate,
    /// so what the download leaves behind is checked against the new channel.
    pub async fn begin_when_idle(&self, operation: Operation) -> bool {
        self.begin_waiting(operation, |_| true).await
    }

    /// Begins `operation`, waiting out an active operation `wait_out` accepts.
    /// Returns false if one it does not accept is active.
    async fn begin_waiting(
        &self,
        operation: Operation,
        wait_out: impl Fn(Operation) -> bool,
    ) -> bool {
        loop {
            let finished = self.1.notified();
            tokio::pin!(finished);
            finished.as_mut().enable();
            {
                let mut data = self
                    .0
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                match data.active {
                    None => {
                        data.active = Some(operation);
                        return true;
                    }
                    Some(active) if wait_out(active) => {}
                    Some(_) => return false,
                }
            }
            finished.await;
        }
    }

    pub fn available(&self) -> Option<U> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .available
            .clone()
    }

    pub fn store_download(&self, bytes: Vec<u8>) {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .downloaded = Some(bytes);
    }

    pub fn take_download(&self) -> Option<Vec<u8>> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .downloaded
            .take()
    }

    /// The size of the stored download, if one is waiting to install.
    pub fn download_len(&self) -> Option<u64> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .downloaded
            .as_ref()
            .map(|bytes| bytes.len() as u64)
    }

    pub fn set_download_cancel(&self, sender: watch::Sender<bool>) {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .cancel_download = Some(sender);
    }

    /// Asks for a check of a new channel. Returns false when one is already
    /// waiting, so switching channels again and again queues one check.
    pub fn request_channel_check(&self) -> bool {
        let mut data = self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        !std::mem::replace(&mut data.channel_check_pending, true)
    }

    /// Called by every check once it holds the gate, since it reads the
    /// channel as it is now. Returns whether a channel check was waiting; a
    /// channel check that finds none waiting was covered by an earlier one.
    pub fn take_channel_check(&self) -> bool {
        std::mem::take(
            &mut self
                .0
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .channel_check_pending,
        )
    }

    pub fn cancel_download(&self) -> bool {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .cancel_download
            .as_ref()
            .is_some_and(|sender| sender.send(true).is_ok())
    }
}

impl<U: UpdateArtifact> UpdateManager<U> {
    /// Records what a check found. A download of the same version stays, with
    /// the update it was verified against, so it can still be installed. A
    /// different version, or none, discards it so an outdated download is
    /// never installed. Returns whether a stored download was kept.
    pub fn offer(&self, update: Option<U>) -> bool {
        let mut data = self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let same_version = match (&data.available, &update) {
            (Some(current), Some(offered)) => current.version() == offered.version(),
            _ => false,
        };
        if same_version && data.downloaded.is_some() {
            return true;
        }
        data.available = update;
        data.downloaded = None;
        false
    }

    /// Drops the update found, and any download of it, unless `keep` accepts
    /// its version. Returns whether one was dropped.
    pub fn discard_unless(&self, keep: impl FnOnce(&str) -> bool) -> bool {
        let mut data = self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if data
            .available
            .as_ref()
            .is_none_or(|update| keep(update.version()))
        {
            return false;
        }
        data.available = None;
        data.downloaded = None;
        true
    }
}

/// Whether an update `channel` would offer may stay found or downloaded. A
/// version that does not parse is never kept.
pub fn channel_keeps(channel: UpdateChannel, current: &semver::Version, offered: &str) -> bool {
    semver::Version::parse(offered).is_ok_and(|offered| accepts_update(channel, current, &offered))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use tokio::sync::Notify;

    use super::*;

    fn v(text: &str) -> semver::Version {
        semver::Version::parse(text).unwrap()
    }

    /// With no channel chosen, as every install was before channels.
    fn accepts(current: &str, offered: &str) -> bool {
        let current = v(current);
        accepts_update(UpdateChannel::of_build(&current), &current, &v(offered))
    }

    #[test]
    fn a_stable_build_never_installs_a_pre_release() {
        assert!(!accepts("1.0.0", "1.0.1-rc.1"));
        assert!(!accepts("1.0.0", "2.0.0-beta.1"));
        assert!(accepts("1.0.0", "1.0.1"));
        assert!(accepts("1.0.0", "2.0.0"));
    }

    #[test]
    fn a_pre_release_build_installs_anything_newer() {
        assert!(accepts("1.0.0-rc.32", "1.0.0-rc.33"));
        assert!(accepts("1.0.0-rc.32", "1.0.0"));
        assert!(accepts("1.0.0-rc.32", "1.0.1-rc.1"));
    }

    #[test]
    fn no_build_installs_the_same_or_an_older_version() {
        assert!(!accepts("1.0.0", "1.0.0"));
        assert!(!accepts("1.0.0", "0.10.0"));
        assert!(!accepts("1.0.0-rc.32", "1.0.0-rc.32"));
        assert!(!accepts("1.0.0-rc.32", "1.0.0-rc.31"));
        assert!(!accepts("1.0.1", "1.0.1-rc.1"));
    }

    #[test]
    fn a_stable_build_on_the_pre_release_channel_installs_release_candidates() {
        let current = v("1.25.1");
        let channel = UpdateChannel::Prerelease;
        assert!(accepts_update(channel, &current, &v("1.26.0-rc.1")));
        assert!(accepts_update(channel, &current, &v("1.26.0")));
        assert!(!accepts_update(channel, &current, &v("1.25.1-rc.9")));
    }

    #[test]
    fn a_pre_release_build_on_the_stable_channel_waits_for_a_newer_stable_release() {
        let current = v("1.26.0-rc.1");
        let channel = UpdateChannel::Stable;
        assert!(!accepts_update(channel, &current, &v("1.26.0-rc.2")));
        assert!(!accepts_update(channel, &current, &v("1.25.1")));
        assert!(accepts_update(channel, &current, &v("1.26.0")));
    }

    #[test]
    fn an_unchosen_channel_follows_the_build() {
        use UpdateChannel::{Prerelease, Stable};
        assert_eq!(UpdateChannel::effective(None, &v("1.0.0")), Stable);
        assert_eq!(UpdateChannel::effective(None, &v("1.0.0-rc.1")), Prerelease);
        assert_eq!(
            UpdateChannel::effective(Some(Stable), &v("1.0.0-rc.1")),
            Stable
        );
        assert_eq!(
            UpdateChannel::effective(Some(Prerelease), &v("1.0.0")),
            Prerelease
        );
    }

    #[test]
    fn the_channel_picks_the_release_feed() {
        let base = "https://raw.githubusercontent.com/switchifyapp/switchify-pc/update-feed";
        let stable = format!("{base}/latest.json");
        let prerelease = format!("{base}/prerelease.json");
        for configured in [&stable, &prerelease] {
            assert_eq!(
                channel_endpoint(configured, UpdateChannel::Stable).as_ref(),
                Some(&stable)
            );
            assert_eq!(
                channel_endpoint(configured, UpdateChannel::Prerelease).as_ref(),
                Some(&prerelease)
            );
        }
    }

    #[test]
    fn a_custom_feed_is_left_alone() {
        assert_eq!(
            channel_endpoint("https://example.com/feed.json", UpdateChannel::Stable),
            None
        );
        assert_eq!(
            channel_endpoint("no-slash", UpdateChannel::Prerelease),
            None
        );
    }

    #[test]
    fn a_saved_channel_reads_leniently() {
        #[derive(Deserialize)]
        struct Saved {
            #[serde(default, deserialize_with = "deserialize_channel")]
            channel: Option<UpdateChannel>,
        }
        let read = |json: &str| serde_json::from_str::<Saved>(json).unwrap().channel;
        assert_eq!(read(r#"{}"#), None);
        assert_eq!(read(r#"{"channel":null}"#), None);
        assert_eq!(read(r#"{"channel":"stable"}"#), Some(UpdateChannel::Stable));
        assert_eq!(
            read(r#"{"channel":"prerelease"}"#),
            Some(UpdateChannel::Prerelease)
        );
        assert_eq!(read(r#"{"channel":"nightly"}"#), None);
        assert_eq!(read(r#"{"channel":7}"#), None);
    }

    #[derive(Clone)]
    struct FakeUpdate {
        version: String,
        chunks: Vec<Vec<u8>>,
        download_error: Option<String>,
        gate: Option<Arc<Notify>>,
    }

    impl FakeUpdate {
        fn successful(chunks: Vec<Vec<u8>>) -> Self {
            Self {
                version: "2.0.0".into(),
                chunks,
                download_error: None,
                gate: None,
            }
        }
    }

    impl UpdateArtifact for FakeUpdate {
        fn version(&self) -> &str {
            &self.version
        }

        fn download<'a>(
            &'a self,
            mut on_chunk: Box<dyn FnMut(usize, Option<u64>) + Send + 'a>,
        ) -> DownloadFuture<'a> {
            Box::pin(async move {
                if let Some(gate) = &self.gate {
                    gate.notified().await;
                }
                if let Some(error) = &self.download_error {
                    return Err(error.clone());
                }
                let total = self.chunks.iter().map(Vec::len).sum::<usize>() as u64;
                let mut bytes = Vec::new();
                for chunk in &self.chunks {
                    on_chunk(chunk.len(), Some(total));
                    bytes.extend_from_slice(chunk);
                }
                Ok(bytes)
            })
        }

        fn install(&self, _bytes: &[u8]) -> Result<(), String> {
            Ok(())
        }
    }

    fn progress(downloaded_bytes: u64, total_bytes: Option<u64>) -> UpdateProgress {
        UpdateProgress {
            downloaded_bytes,
            total_bytes,
        }
    }

    #[test]
    fn progress_counter_accumulates_outside_the_state() {
        let counter = ProgressCounter::default();
        assert_eq!(counter.current(), progress(0, None));
        assert_eq!(counter.add(25, Some(100)), progress(25, Some(100)));
        assert_eq!(counter.add(30, None), progress(55, Some(100)));
    }

    #[test]
    fn throttle_waits_for_the_interval_even_when_the_percent_changes() {
        let start = Instant::now();
        let ms = |value| start + Duration::from_millis(value);
        let mut throttle = ProgressThrottle::default();
        assert!(throttle.observe(ms(0), progress(1, Some(100))));
        assert!(!throttle.observe(ms(100), progress(20, Some(100))));
        assert!(!throttle.observe(ms(249), progress(40, Some(100))));
        assert!(throttle.observe(ms(250), progress(41, Some(100))));
        assert!(!throttle.observe(ms(300), progress(60, Some(100))));
    }

    #[test]
    fn throttle_waits_for_a_whole_percent_even_after_the_interval() {
        let start = Instant::now();
        let ms = |value| start + Duration::from_millis(value);
        let total = Some(10_000);
        let mut throttle = ProgressThrottle::default();
        assert!(throttle.observe(ms(0), progress(100, total)));
        assert!(!throttle.observe(ms(1_000), progress(150, total)));
        assert!(!throttle.observe(ms(2_000), progress(199, total)));
        assert!(throttle.observe(ms(3_000), progress(200, total)));
        assert!(!throttle.observe(ms(4_000), progress(250, total)));
    }

    #[test]
    fn throttle_flushes_completion_once_regardless_of_timing() {
        let start = Instant::now();
        let ms = |value| start + Duration::from_millis(value);
        let mut throttle = ProgressThrottle::default();
        assert!(throttle.observe(ms(0), progress(99, Some(100))));
        assert!(throttle.observe(ms(10), progress(100, Some(100))));
        assert!(!throttle.observe(ms(1_000), progress(100, Some(100))));
    }

    #[test]
    fn throttle_uses_time_alone_when_the_total_is_unknown() {
        let start = Instant::now();
        let ms = |value| start + Duration::from_millis(value);
        let mut throttle = ProgressThrottle::default();
        assert!(throttle.observe(ms(0), progress(10, None)));
        assert!(!throttle.observe(ms(200), progress(20, None)));
        assert!(throttle.observe(ms(250), progress(20, None)));
        assert!(throttle.observe(ms(500), progress(30, None)));
        assert!(!throttle.observe(ms(600), progress(40, None)));
    }

    #[test]
    fn throttle_bounds_events_for_a_large_download() {
        let start = Instant::now();
        let total = 155 * 1024 * 1024_u64;
        let chunk = 16 * 1024_u64;
        let mut throttle = ProgressThrottle::default();
        let (mut downloaded, mut emitted, mut elapsed) = (0, 0, 0);
        while downloaded < total {
            downloaded = (downloaded + chunk).min(total);
            elapsed += 1;
            if throttle.observe(
                start + Duration::from_millis(elapsed),
                progress(downloaded, Some(total)),
            ) {
                emitted += 1;
            }
        }
        assert!(emitted > 1);
        assert!(emitted <= 101, "emitted {emitted} progress events");
    }

    #[tokio::test]
    async fn fake_download_emits_throttled_progress_and_final_count() {
        let update = FakeUpdate::successful(vec![vec![0; 10]; 50]);
        let (_cancel, receiver) = watch::channel(false);
        let counter = Arc::new(ProgressCounter::default());
        let events = Arc::new(Mutex::new(Vec::new()));
        let (chunk_counter, chunk_events) = (counter.clone(), events.clone());
        let start = Instant::now();
        let mut throttle = ProgressThrottle::default();
        let result = download_with_cancel(&update, receiver, move |chunk, total| {
            let sample = chunk_counter.add(chunk, total);
            // Every chunk arrives at the same injected instant, so only the
            // first and the completing samples pass.
            if throttle.observe(start, sample) {
                chunk_events
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .push(sample);
            }
        })
        .await;
        assert!(matches!(result, DownloadResult::Complete(Ok(bytes)) if bytes.len() == 500));
        assert_eq!(counter.current(), progress(500, Some(500)));
        assert_eq!(
            *events
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
            vec![progress(10, Some(500)), progress(500, Some(500))]
        );
    }

    #[test]
    fn progress_event_is_small_and_camel_cased() {
        assert_eq!(PROGRESS_EVENT, "update-progress");
        assert_eq!(
            serde_json::to_value(progress(5, Some(10))).unwrap(),
            serde_json::json!({ "downloadedBytes": 5, "totalBytes": 10 })
        );
    }

    #[test]
    fn transitions_expose_progress_retry_and_cancellation() {
        assert_eq!(
            UpdateView::ready("2.0.0".into(), 100, Some(100)).status,
            UpdateStatus::ReadyToInstall
        );
        assert_eq!(
            UpdateView::cancelled("2.0.0".into()).retry_action,
            Some(RetryAction::Download)
        );
        assert_eq!(
            UpdateView::failed(None, "offline".into(), RetryAction::Check).retry_action,
            Some(RetryAction::Check)
        );
    }

    #[test]
    fn operation_gate_deduplicates_concurrent_work() {
        let manager = UpdateManager::<FakeUpdate>::default();
        assert!(manager.begin(Operation::Check));
        assert!(!manager.begin(Operation::Check));
        assert!(!manager.begin(Operation::Install));
        manager.finish(Operation::Check);
        assert!(manager.begin(Operation::Install));
        manager.store_download(vec![1, 2, 3]);
        assert_eq!(manager.download_len(), Some(3));
    }

    fn versioned(version: &str) -> FakeUpdate {
        FakeUpdate {
            version: version.into(),
            ..FakeUpdate::successful(Vec::new())
        }
    }

    #[test]
    fn a_check_keeps_a_download_of_the_same_version() {
        let manager = UpdateManager::<FakeUpdate>::default();
        manager.offer(Some(versioned("2.0.0")));
        manager.store_download(vec![1, 2, 3]);
        assert!(manager.offer(Some(versioned("2.0.0"))));
        assert_eq!(manager.download_len(), Some(3));
        assert_eq!(manager.available().unwrap().version(), "2.0.0");
    }

    #[test]
    fn a_newer_release_discards_an_outdated_download() {
        let manager = UpdateManager::<FakeUpdate>::default();
        manager.offer(Some(versioned("2.0.0")));
        manager.store_download(vec![1, 2, 3]);
        assert!(!manager.offer(Some(versioned("2.0.1"))));
        assert_eq!(manager.download_len(), None);
        assert_eq!(manager.available().unwrap().version(), "2.0.1");
    }

    #[test]
    fn a_withdrawn_release_discards_its_download() {
        let manager = UpdateManager::<FakeUpdate>::default();
        manager.offer(Some(versioned("2.0.0")));
        manager.store_download(vec![1, 2, 3]);
        assert!(!manager.offer(None));
        assert_eq!(manager.download_len(), None);
        assert!(manager.available().is_none());
    }

    #[test]
    fn leaving_pre_releases_drops_a_waiting_release_candidate() {
        let manager = UpdateManager::<FakeUpdate>::default();
        manager.offer(Some(versioned("2.0.0-rc.1")));
        manager.store_download(vec![1, 2, 3]);
        let current = v("1.0.0");
        assert!(!manager.discard_unless(|offered| channel_keeps(
            UpdateChannel::Prerelease,
            &current,
            offered
        )));
        assert_eq!(manager.download_len(), Some(3));
        assert!(manager.discard_unless(|offered| channel_keeps(
            UpdateChannel::Stable,
            &current,
            offered
        )));
        assert_eq!(manager.download_len(), None);
        assert!(manager.available().is_none());
        // Nothing left to drop.
        assert!(!manager.discard_unless(|_| false));
    }

    #[test]
    fn a_download_finishing_after_leaving_pre_releases_leaves_nothing_to_install() {
        let manager = UpdateManager::<FakeUpdate>::default();
        manager.offer(Some(versioned("2.0.0-rc.1")));
        assert!(manager.begin(Operation::Download));
        // The user chooses Stable mid-download; the download drops the
        // update when it ends, before the channel check gets the gate.
        let current = v("1.0.0");
        assert!(manager.discard_unless(|offered| channel_keeps(
            UpdateChannel::Stable,
            &current,
            offered
        )));
        manager.finish(Operation::Download);
        assert!(manager.available().is_none());
        assert_eq!(manager.download_len(), None);
        assert!(manager.take_download().is_none());
    }

    #[test]
    fn the_stable_channel_keeps_a_waiting_stable_release() {
        let manager = UpdateManager::<FakeUpdate>::default();
        manager.offer(Some(versioned("2.0.0")));
        manager.store_download(vec![1, 2, 3]);
        let current = v("2.0.0-rc.1");
        assert!(!manager.discard_unless(|offered| channel_keeps(
            UpdateChannel::Stable,
            &current,
            offered
        )));
        assert_eq!(manager.download_len(), Some(3));
    }

    #[test]
    fn an_unreadable_version_is_never_kept() {
        assert!(!channel_keeps(
            UpdateChannel::Prerelease,
            &v("1.0.0"),
            "not a version"
        ));
    }

    #[test]
    fn an_offer_without_a_download_replaces_the_available_update() {
        let manager = UpdateManager::<FakeUpdate>::default();
        manager.offer(Some(versioned("2.0.0")));
        assert!(!manager.offer(Some(versioned("2.0.0"))));
        assert_eq!(manager.available().unwrap().version(), "2.0.0");
        assert_eq!(manager.download_len(), None);
    }

    #[tokio::test]
    async fn an_install_waits_out_a_check_instead_of_being_dropped() {
        let manager = Arc::new(UpdateManager::<FakeUpdate>::default());
        assert!(manager.begin(Operation::Check));
        let waiting = tokio::spawn({
            let manager = manager.clone();
            async move { manager.begin_after_check(Operation::Install).await }
        });
        tokio::task::yield_now().await;
        assert!(!waiting.is_finished());
        manager.finish(Operation::Check);
        assert!(waiting.await.unwrap());
        assert!(!manager.begin(Operation::Check));
    }

    #[tokio::test]
    async fn waiting_to_begin_gives_way_to_a_download() {
        let manager = UpdateManager::<FakeUpdate>::default();
        assert!(manager.begin(Operation::Download));
        assert!(!manager.begin_after_check(Operation::Install).await);
        manager.finish(Operation::Download);
        assert!(manager.begin_after_check(Operation::Install).await);
    }

    #[tokio::test]
    async fn a_check_after_a_channel_change_waits_out_a_download() {
        let manager = Arc::new(UpdateManager::<FakeUpdate>::default());
        manager.offer(Some(versioned("2.0.0-rc.1")));
        assert!(manager.begin(Operation::Download));
        let waiting = tokio::spawn({
            let manager = manager.clone();
            async move { manager.begin_when_idle(Operation::Check).await }
        });
        tokio::task::yield_now().await;
        assert!(!waiting.is_finished());
        // The download stores its bytes just as the channel changes.
        manager.store_download(vec![1, 2, 3]);
        manager.finish(Operation::Download);
        assert!(waiting.await.unwrap());
        // The check then holds the gate and drops what Stable would not offer.
        assert!(!manager.begin(Operation::Install));
        let current = v("1.0.0");
        assert!(manager.discard_unless(|offered| channel_keeps(
            UpdateChannel::Stable,
            &current,
            offered
        )));
        manager.finish(Operation::Check);
        assert!(manager.take_download().is_none());
    }

    #[test]
    fn switching_channels_again_and_again_queues_one_check() {
        let manager = UpdateManager::<FakeUpdate>::default();
        assert!(manager.begin(Operation::Download));
        assert!(manager.request_channel_check());
        assert!(!manager.request_channel_check());
        assert!(!manager.request_channel_check());
        manager.finish(Operation::Download);
        // The waiting channel check takes the gate and runs.
        assert!(manager.begin(Operation::Check));
        assert!(manager.take_channel_check());
        manager.finish(Operation::Check);
        // The next change asks again.
        assert!(manager.request_channel_check());
    }

    #[test]
    fn a_check_that_reads_the_new_channel_covers_a_waiting_channel_check() {
        let manager = UpdateManager::<FakeUpdate>::default();
        assert!(manager.begin(Operation::Download));
        assert!(manager.request_channel_check());
        manager.finish(Operation::Download);
        // The download's own recheck takes the gate first and clears it.
        assert!(manager.begin(Operation::Check));
        assert!(manager.take_channel_check());
        manager.finish(Operation::Check);
        // So the channel check finds nothing left to do.
        assert!(manager.begin(Operation::Check));
        assert!(!manager.take_channel_check());
        manager.finish(Operation::Check);
    }

    #[tokio::test]
    async fn a_check_after_a_channel_change_waits_out_an_install_and_a_check() {
        let manager = Arc::new(UpdateManager::<FakeUpdate>::default());
        assert!(manager.begin(Operation::Install));
        let waiting = tokio::spawn({
            let manager = manager.clone();
            async move { manager.begin_when_idle(Operation::Check).await }
        });
        tokio::task::yield_now().await;
        assert!(!waiting.is_finished());
        manager.finish(Operation::Install);
        assert!(manager.begin(Operation::Check));
        tokio::task::yield_now().await;
        assert!(!waiting.is_finished());
        manager.finish(Operation::Check);
        assert!(waiting.await.unwrap());
    }

    #[tokio::test]
    async fn cancellation_signal_is_one_shot_and_non_blocking() {
        let manager = UpdateManager::<FakeUpdate>::default();
        let (sender, mut receiver) = watch::channel(false);
        manager.set_download_cancel(sender);
        assert!(manager.cancel_download());
        receiver.changed().await.unwrap();
        assert!(*receiver.borrow());
        manager.finish(Operation::Download);
        assert!(!manager.cancel_download());
    }

    #[tokio::test]
    async fn download_failures_complete_with_the_error() {
        let mut update = FakeUpdate::successful(Vec::new());
        update.download_error = Some("network unavailable".into());
        let (_cancel, receiver) = watch::channel(false);
        assert_eq!(
            download_with_cancel(&update, receiver, |_, _| {}).await,
            DownloadResult::Complete(Err("network unavailable".into()))
        );
    }

    #[tokio::test]
    async fn cancellation_drops_an_incomplete_fake_download() {
        let gate = Arc::new(Notify::new());
        let mut update = FakeUpdate::successful(vec![vec![1]]);
        update.gate = Some(gate);
        let (cancel, receiver) = watch::channel(false);
        let download = download_with_cancel(&update, receiver, |_, _| {});
        tokio::pin!(download);
        tokio::select! {
            result = &mut download => panic!("download finished before cancellation: {result:?}"),
            () = tokio::task::yield_now() => {}
        }
        cancel.send(true).unwrap();
        assert_eq!(download.await, DownloadResult::Cancelled);
    }
}
