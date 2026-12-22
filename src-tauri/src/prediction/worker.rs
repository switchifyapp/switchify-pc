use super::{
    activity, context,
    database::{Database, Status},
    nearby::{correctable, KeyPosition},
};
use crate::point_scan::KeyboardLayout;
use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Write},
    path::PathBuf,
};
use unicode_segmentation::UnicodeSegmentation;
pub const ARG: &str = "--switchify-prediction-worker";
pub const LIMIT: usize = 16384;

/// The keyboard's Shift as it applies to a suggestion. Once acts like it does
/// on a typed letter: it changes the first character only.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Shift {
    Off,
    Once,
    Locked,
}

#[derive(Clone, Serialize, Deserialize)]
pub enum Edit {
    Append(String),
    Backspace,
    Reset,
    /// Like `Reset`, after text that is finished, such as before Enter or
    /// Tab: its last word is complete.
    End,
}

// Each edit is scoped before injection begins. Queued edits from before an
// external activity or window change cannot become context for the new target.
#[derive(Clone, Serialize, Deserialize)]
pub struct RecordedEdit {
    pub edit: Edit,
    pub foreground: usize,
    pub time: u64,
}

// Private inherited-pipe payloads. Never log these or forward them to Tauri.
#[derive(Serialize, Deserialize)]
pub enum Request {
    Query {
        generation: u64,
        edits: Vec<RecordedEdit>,
        abbreviations: Option<(PathBuf, u64)>,
        displayed: Option<u64>,
        revision: u64,
        shift: Shift,
        caps: bool,
        /// The keyboard's pending automatic capital, the one place that decides
        /// a sentence start: it saw the punctuation, and whether the person
        /// cancelled the capital since.
        sentence_start: bool,
        /// The keyboard's letter layout, so a suggestion can correct a press
        /// that landed on a nearby key. `None` only completes.
        layout: Option<KeyboardLayout>,
    },
    /// Start loading the model now, before any text. Sent once the parent has
    /// contained the worker, so a spare worker is ready when the keyboard
    /// opens. It has no reply.
    Warm,
    Accept {
        generation: u64,
        token: u64,
        revision: u64,
        index: usize,
    },
    /// The person asked for words other than those shown. The replies to
    /// this and to later queries say when they have arrived.
    More { generation: u64, revision: u64 },
}
/// What asking the larger model for more words can do now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum More {
    /// The larger model is not used on request, or not ready.
    #[default]
    Unavailable,
    /// There is no text for it to read, or not a word it can complete.
    NothingToRead,
    Offered,
    /// Asked, and not answered yet.
    Finding,
    /// It has no words that have not been shown.
    Exhausted,
}
/// The most words asked to be left out, and so shown for one word being
/// typed. Keep in step with `MORE_LIMIT` in `resources/textslinger/bridge.py`.
const SEEN_LIMIT: usize = 100;
#[derive(Clone, Serialize, Deserialize)]
pub struct Batch {
    pub token: u64,
    pub refined: bool,
    pub words: [Option<String>; super::SLOTS],
}
#[derive(Serialize, Deserialize)]
pub enum Response {
    Suggestions {
        generation: u64,
        batch: Option<Batch>,
        revision: u64,
        tracking: bool,
        pending: bool,
        status: Status,
        more: More,
    },
    Insert {
        generation: u64,
        /// Characters to delete before typing `text`: the typed prefix, when
        /// accepting restores a capital the word has or replaces letters that
        /// landed on a nearby key. Never more than the owned prefix.
        backspaces: usize,
        text: Option<String>,
        foreground: Option<usize>,
    },
}
pub fn send<T: Serialize>(writer: &mut impl Write, value: &T) -> Result<(), ()> {
    let bytes = serde_json::to_vec(value).map_err(|_| ())?;
    if bytes.len() > LIMIT {
        return Err(());
    }
    writer
        .write_all(&(bytes.len() as u32).to_le_bytes())
        .map_err(|_| ())?;
    writer.write_all(&bytes).map_err(|_| ())?;
    writer.flush().map_err(|_| ())
}
pub fn receive<T: serde::de::DeserializeOwned>(reader: &mut impl Read) -> Result<T, ()> {
    let mut size = [0; 4];
    reader.read_exact(&mut size).map_err(|_| ())?;
    let size = u32::from_le_bytes(size) as usize;
    if size == 0 || size > LIMIT {
        return Err(());
    }
    let mut bytes = vec![0; size];
    reader.read_exact(&mut bytes).map_err(|_| ())?;
    serde_json::from_slice(&bytes).map_err(|_| ())
}
type Inserts = [Option<(usize, String)>; super::SLOTS];

/// The person's request for more words at this point in the text.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Asked {
    No,
    Waiting,
    NoneLeft,
}

pub struct Engine {
    abbreviations: crate::abbreviations::Book,
    abbreviation_revision: u64,
    retry_abbreviations: Option<(u64, std::time::Instant)>,
    database: Database,
    status: Status,
    foreground: fn() -> Result<usize, ()>,
    observe: fn() -> (u64, bool),
    last_activity: fn() -> u64,
    target: Option<usize>,
    activity: u64,
    tracked: bool,
    buffer: String,
    /// The buffer began where a new text is known to start: the keyboard
    /// had just opened, or Enter or Tab was pressed. Only then does an empty
    /// buffer offer the first words of a sentence. After any other clear the
    /// caret may sit inside or just after a word they would join.
    fresh: bool,
    clipped: bool,
    revision: u64,
    snapshot: Option<String>,
    batch: Option<Batch>,
    /// Per suggestion: how many typed characters to delete, then the text.
    inserts: Inserts,
    token: u64,
    case: (Shift, bool, bool),
    /// Where the letters of `layout` sit, worked out when it changes.
    layout: Option<KeyboardLayout>,
    keys: Vec<KeyPosition>,
    displayed: Option<(Batch, Inserts)>,
    generation: u64,
    /// Whether the larger model could read the text of the last query.
    readable: bool,
    asked: Asked,
    /// Every word shown since the text last changed, so asking for more never
    /// repeats one.
    seen: Vec<String>,
    /// Earlier pages for this context only, bounded by SEEN_LIMIT.
    earlier: Vec<(u64, Inserts)>,
}
impl Engine {
    pub fn new(database: Database, tracked: bool) -> Self {
        Self {
            database,
            status: Status::Loading,
            tracked,
            foreground: || crate::scan_host::foreground().map_err(|_| ()),
            observe: activity::snapshot,
            last_activity: activity::last_change,
            target: None,
            activity: 0,
            buffer: String::new(),
            fresh: true,
            clipped: false,
            revision: 0,
            snapshot: None,
            batch: None,
            inserts: Default::default(),
            token: 0,
            case: (Shift::Off, false, false),
            abbreviations: Default::default(),
            abbreviation_revision: 0,
            retry_abbreviations: None,
            layout: None,
            keys: Vec::new(),
            displayed: None,
            generation: 0,
            readable: false,
            asked: Asked::No,
            seen: Vec::new(),
            earlier: Vec::new(),
        }
    }
    fn clear(&mut self) {
        self.database.reset();
        self.readable = false;
        self.forget_seen();
        self.displayed = None;
        self.buffer.clear();
        self.fresh = false;
        self.clipped = false;
        self.snapshot = None;
        self.batch = None;
        self.inserts = Default::default();
    }
    fn forget_seen(&mut self) {
        self.asked = Asked::No;
        self.seen.clear();
        self.earlier.clear();
    }
    /// What the keyboard can offer for the text of the last query.
    fn more(&mut self) -> More {
        if self.asked == Asked::Waiting {
            More::Finding
        } else if !self.database.offers_more() {
            More::Unavailable
        } else if !self.readable {
            More::NothingToRead
        } else if self.asked == Asked::NoneLeft || self.seen.len() > SEEN_LIMIT {
            More::Exhausted
        } else {
            More::Offered
        }
    }
    /// Asks the larger model for words not shown yet. The words shown stay
    /// until its words arrive.
    fn ask_more(&mut self) {
        if !self
            .target
            .is_some_and(|target| self.stable(target, self.activity))
        {
            self.clear();
        } else if self.more() == More::Offered {
            let context = context::extract(&self.buffer, self.clipped);
            if self.database.more(&context, &self.seen) {
                self.asked = Asked::Waiting;
            } else {
                self.found_none();
            }
        }
    }
    /// The larger model gave no words: there are none left, unless it ran out
    /// of time, when it can be asked again.
    fn found_none(&mut self) {
        self.asked = if self.database.more_was_late() {
            Asked::No
        } else {
            Asked::NoneLeft
        };
    }
    fn stable(&self, target: usize, epoch: u64) -> bool {
        self.tracked && (self.observe)() == (epoch, true) && (self.foreground)() == Ok(target)
    }
    fn apply_edit(&mut self, edit: Edit) {
        match edit {
            Edit::Reset => self.clear(),
            Edit::End => {
                self.clear();
                self.fresh = true;
            }
            Edit::Append(text) => {
                if text.chars().count() > 512 {
                    self.clear();
                    return;
                }
                self.buffer.push_str(&text);
                while self.buffer.chars().count() > 512 {
                    let n = self.buffer.graphemes(true).next().unwrap().len();
                    self.buffer.drain(..n);
                    self.clipped = true;
                }
            }
            Edit::Backspace => {
                if let Some((start, _)) = self.buffer.grapheme_indices(true).next_back() {
                    self.buffer.truncate(start);
                } else {
                    self.clear();
                }
            }
        }
    }
    fn query(
        &mut self,
        edits: Vec<RecordedEdit>,
        revision: u64,
        shift: Shift,
        caps: bool,
        sentence_start: bool,
    ) -> Option<Batch> {
        if revision < self.revision || (revision == self.revision && !edits.is_empty()) {
            self.clear();
            return None;
        }
        self.revision = revision;
        let target = match (self.foreground)() {
            Ok(target) => target,
            Err(()) => {
                self.clear();
                self.target = None;
                return None;
            }
        };
        let (epoch, healthy) = (self.observe)();
        if self.target != Some(target) || self.activity != epoch {
            // The first query finds no target yet; nothing has been typed.
            let first = self.target.is_none() && self.fresh;
            self.clear();
            self.fresh = first;
        }
        self.target = Some(target);
        self.activity = epoch;
        if !self.tracked || !healthy || edits.len() > 512 {
            self.clear();
            return None;
        }
        let last_activity = (self.last_activity)();
        for recorded in edits {
            if recorded.foreground == target && recorded.time > last_activity {
                self.apply_edit(recorded.edit);
            } else {
                self.clear();
            }
        }
        if !self.stable(target, epoch) {
            self.clear();
            return None;
        }
        if self.buffer.is_empty() && !self.fresh {
            self.clear();
            return None;
        }
        self.status = self.database.status();
        let same = self.snapshot.as_ref() == Some(&self.buffer)
            && self.case == (shift, caps, sentence_start)
            && self.status != Status::Loading;
        let ctx = context::extract(&self.buffer, self.clipped);
        let (prediction, refined) = if same {
            match self.database.poll() {
                Some(prediction) => (prediction, true),
                None => {
                    if self.asked == Asked::Waiting && !self.database.pending() {
                        self.found_none();
                    }
                    return self.batch.clone();
                }
            }
        } else {
            self.database.reset();
            self.displayed = None;
            self.readable = ctx.readable();
            self.forget_seen();
            let (status, prediction) = self.database.predict(&ctx, &self.keys);
            self.status = status;
            (prediction, false)
        };
        let mut inserts = Inserts::default();
        let mut labels = std::array::from_fn(|_| None);
        // Each shown word takes the next free slot, so none leaves a gap.
        let mut index = 0;
        // Keep the saved spelling even when the keyboard capitalised the shortcut.
        // More words should only show choices the person hasn't seen yet.
        if self.asked != Asked::Waiting && self.earlier.is_empty() {
            if let Some(text) = self.abbreviations.expansion(&ctx.prefix) {
                labels[0] = Some(text.to_owned());
                inserts[0] = Some((ctx.prefix.len(), format!("{text} ")));
                index += 1;
            }
        }
        for word in prediction.words.into_iter().flatten() {
            if index == labels.len() {
                break;
            }
            let typed = ctx.prefix.as_str();
            let (label, insert) = if let Some(offset) = prefix_offset(&word, typed) {
                let suffix = if shouting(&ctx.prefix) {
                    word[offset..].to_uppercase()
                } else {
                    cased(
                        &word[offset..],
                        ctx.prefix.is_empty(),
                        sentence_start,
                        shift,
                        caps,
                    )
                };
                // A word written in capitals keeps its typed prefix as it is.
                let head = if shouting(&ctx.prefix) {
                    None
                } else {
                    restored(typed, &word[..offset])
                };
                match head {
                    Some(head) => (
                        format!("{head}{suffix}"),
                        (
                            ctx.prefix.graphemes(true).count(),
                            format!("{head}{suffix} "),
                        ),
                    ),
                    None => (ctx.prefix.clone() + &suffix, (0, suffix + " ")),
                }
            } else {
                // Not a completion: a word that replaces letters which landed
                // on a nearby key. The prefix is plain letters, so each is one
                // Backspace.
                let Some(label) = corrected(&word, typed, shift, caps, !self.keys.is_empty())
                else {
                    continue;
                };
                (label.clone(), (typed.len(), label + " "))
            };
            // Input refuses longer text or more deletions, so such a
            // suggestion is not offered. Casing can make two words read the
            // same, as "with" and "With" at a sentence start; one is shown.
            if insert.1.chars().count() > crate::scan_executor::PREDICTION_TEXT
                || insert.0 > crate::scan_executor::PREDICTION_BACKSPACES
                || labels[..index]
                    .iter()
                    .flatten()
                    .any(|shown| *shown == label)
            {
                continue;
            }
            labels[index] = Some(label);
            inserts[index] = Some(insert);
            index += 1;
        }
        if !self.stable(target, epoch) {
            self.clear();
            return None;
        }
        if self.asked == Asked::Waiting {
            if index == 0 {
                // None of its words can be offered, so those shown stay.
                self.asked = Asked::NoneLeft;
                return self.batch.clone();
            }
            if let Some(batch) = &self.batch {
                self.earlier
                    .push((batch.token, std::mem::take(&mut self.inserts)));
            }
            self.asked = Asked::No;
        }
        self.token = self.token.wrapping_add(1);
        self.inserts = inserts;
        self.seen.extend(labels.iter().flatten().cloned());
        self.case = (shift, caps, sentence_start);
        // Loading produces an empty batch, not a reusable prediction. Once the
        // model becomes ready, predict the buffered text even without a new edit.
        self.snapshot = (self.status == Status::Ready).then(|| self.buffer.clone());
        self.batch = Some(Batch {
            token: self.token,
            refined,
            words: labels,
        });
        self.batch.clone()
    }
    fn refresh_abbreviations(
        &mut self,
        folder: &std::path::Path,
        revision: u64,
        now: std::time::Instant,
    ) {
        if self.abbreviation_revision == revision
            || self
                .retry_abbreviations
                .is_some_and(|(failed, until)| failed == revision && now < until)
        {
            return;
        }
        let book = match crate::abbreviations::Book::read(folder) {
            Ok(book) => {
                self.abbreviation_revision = revision;
                self.retry_abbreviations = None;
                book
            }
            Err(_) => {
                // Hide potentially deleted entries until the new copy is readable.
                self.retry_abbreviations =
                    Some((revision, now + std::time::Duration::from_secs(1)));
                Default::default()
            }
        };
        // Keep More words and its earlier pages when the current shortcut is unaffected.
        if let Some(snapshot) = &self.snapshot {
            let prefix = context::extract(snapshot, self.clipped).prefix;
            if self.abbreviations.expansion(&prefix) != book.expansion(&prefix) {
                self.snapshot = None;
            }
        }
        self.abbreviations = book;
    }

    /// Works out where the letters are when the layout changes. Shown words
    /// were for the old keys, so the next query predicts afresh.
    fn set_layout(&mut self, layout: Option<KeyboardLayout>) {
        if self.layout != layout {
            self.layout = layout;
            self.keys = layout.map(super::nearby::positions).unwrap_or_default();
            self.snapshot = None;
        }
    }
    fn accept(&mut self, token: u64, index: usize) -> Option<(usize, String)> {
        if !self.stable(self.target?, self.activity) {
            self.clear();
            return None;
        }
        let inserts = if self.batch.as_ref().is_some_and(|b| b.token == token) {
            &self.inserts
        } else if let Some((_, inserts)) = self.earlier.iter().find(|(id, _)| *id == token) {
            inserts
        } else if let Some((batch, inserts)) = &self.displayed {
            if batch.token != token {
                return None;
            }
            inserts
        } else {
            return None;
        };
        let insert = inserts.get(index)?.clone()?;
        self.forget_seen();
        self.database.reset();
        self.batch = None;
        self.displayed = None;
        self.inserts = Default::default();
        self.snapshot = None;
        Some(insert)
    }
    /// The reply to a query or a request for more words.
    fn suggestions(&mut self, batch: Option<Batch>) -> Response {
        // A batch goes with the status it was built under. Reading it
        // again could pair Ready with an empty batch built while the
        // model loaded, if loading finished in between; the next query
        // predicts instead.
        if batch.is_none() {
            self.status = self.database.status();
        }
        let tracking = self
            .target
            .is_some_and(|target| self.stable(target, self.activity));
        Response::Suggestions {
            generation: self.generation,
            batch,
            revision: self.revision,
            tracking,
            pending: self.database.pending(),
            status: self.status,
            more: self.more(),
        }
    }
    pub fn respond(&mut self, request: Request) -> Response {
        match request {
            // `serve` handles warming without a reply; answer with the status.
            Request::Warm => {
                self.status = self.database.status();
                Response::Suggestions {
                    generation: self.generation,
                    batch: None,
                    revision: self.revision,
                    tracking: false,
                    pending: false,
                    status: self.status,
                    more: More::Unavailable,
                }
            }
            Request::Query {
                generation,
                edits,
                abbreviations,
                displayed,
                revision,
                shift,
                caps,
                sentence_start,
                layout,
            } => {
                if self.generation != generation {
                    self.database.reset();
                    self.displayed = None;
                    self.snapshot = None;
                }
                self.generation = generation;
                if let Some(batch) = self.batch.as_ref().filter(|b| Some(b.token) == displayed) {
                    self.displayed = Some((batch.clone(), self.inserts.clone()));
                } else if self
                    .displayed
                    .as_ref()
                    .is_none_or(|(b, _)| Some(b.token) != displayed)
                {
                    self.displayed = None;
                }
                if let Some((folder, revision)) = abbreviations {
                    self.refresh_abbreviations(&folder, revision, std::time::Instant::now());
                }
                self.set_layout(layout);
                let batch = self.query(edits, revision, shift, caps, sentence_start);
                self.suggestions(batch)
            }
            Request::More {
                generation,
                revision,
            } => {
                // The words shown are still for this text, so unlike a query
                // under a new generation this keeps them.
                self.generation = generation;
                if revision == self.revision {
                    self.ask_more();
                }
                let batch = self.batch.clone();
                self.suggestions(batch)
            }
            Request::Accept {
                generation,
                token,
                revision,
                index,
            } => {
                let insert = if revision == self.revision && generation == self.generation {
                    self.accept(token, index)
                } else {
                    self.clear();
                    None
                };
                let (backspaces, text) = insert.map_or((0, None), |(n, text)| (n, Some(text)));
                Response::Insert {
                    generation,
                    foreground: self.target,
                    backspaces,
                    text,
                }
            }
        }
    }
}
/// The typed prefix as it should read once the word is accepted. A capital
/// the word has where the person typed a lowercase letter is restored, as in
/// "lon" for London or "i" for I'm. A capital the person typed is kept.
/// `None` when nothing would change, which is the usual case and deletes
/// nothing.
fn prefix_offset(word: &str, typed: &str) -> Option<usize> {
    let normalized = normalize(typed);
    if normalized.is_empty() {
        return Some(0);
    }
    word.grapheme_indices(true)
        .map(|(i, g)| i + g.len())
        .find(|&end| normalize(&word[..end]) == normalized)
}
/// Text compared in canonical form and without regard to case, with a curly
/// apostrophe matching a straight one.
fn normalize(text: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    text.nfc()
        .flat_map(char::to_lowercase)
        .map(|c| if c == '\u{2019}' { '\'' } else { c })
        .collect()
}

fn restored(typed: &str, head: &str) -> Option<String> {
    let merged: String = typed
        .graphemes(true)
        .zip(head.graphemes(true))
        .map(|(t, w)| {
            if t.chars().next().is_some_and(char::is_lowercase)
                && w.chars().next().is_some_and(char::is_uppercase)
            {
                t.to_uppercase()
            } else {
                t.to_owned()
            }
        })
        .collect();
    (merged != typed).then_some(merged)
}

/// A word that replaces the typed prefix, as it will read, or `None` when
/// it may not. A capital the person typed stays at its position, as do the
/// word's own capitals, as in "London"; a word written in capitals stays in
/// capitals, and letters past the prefix follow Caps and Shift locked as a
/// completion's do.
fn corrected(word: &str, typed: &str, shift: Shift, caps: bool, nearby: bool) -> Option<String> {
    if !nearby
        || !correctable(typed)
        || word.is_empty()
        || !word.chars().all(|c| c.is_ascii_alphabetic() || c == '\'')
    {
        return None;
    }
    if shouting(typed) {
        return Some(word.to_uppercase());
    }
    let upper = caps ^ (shift == Shift::Locked);
    Some(
        word.chars()
            .enumerate()
            .map(|(i, c)| match typed.as_bytes().get(i) {
                Some(t) if t.is_ascii_uppercase() => c.to_ascii_uppercase(),
                Some(_) => c,
                None if upper => c.to_ascii_uppercase(),
                None => c,
            })
            .collect(),
    )
}

/// A typed prefix of two or more letters, all capitals, is a word being
/// written in capitals: its completion continues that way whatever the
/// modifiers now say, so the label shows exactly what will be inserted.
fn shouting(prefix: &str) -> bool {
    let mut letters = prefix.chars().filter(|c| c.is_alphabetic());
    let first = letters.next();
    let second = letters.next();
    first.is_some_and(char::is_uppercase)
        && second.is_some_and(char::is_uppercase)
        && letters.all(char::is_uppercase)
}

/// The case a suggestion's suffix is inserted in. Caps, or Shift locked,
/// uppercases it all, and together they cancel like they do on typed letters.
/// With nothing typed yet, Shift once flips the first character's case the
/// way it would flip the next typed letter, and a sentence start capitalises
/// it without any modifier. After typed letters, a pending Shift once is left
/// for the next letter and does not touch the suggestion.
fn cased(suffix: &str, whole_word: bool, sentence_start: bool, shift: Shift, caps: bool) -> String {
    let upper = caps ^ (shift == Shift::Locked);
    let suffix = if upper {
        suffix.to_uppercase()
    } else {
        suffix.to_owned()
    };
    if !whole_word {
        return suffix;
    }
    let first_upper = if shift == Shift::Once {
        !upper
    } else {
        upper || sentence_start
    };
    // Only an explicit flip lowers a first letter; otherwise the model's own
    // casing, such as a name's capital, stays.
    let mut chars = suffix.chars();
    match chars.next() {
        Some(c) if first_upper => c.to_uppercase().collect::<String>() + chars.as_str(),
        Some(c) if shift == Shift::Once => c.to_lowercase().collect::<String>() + chars.as_str(),
        _ => suffix,
    }
}

/// Answers requests until the pipe closes. The observer starts on the first
/// request, which means a keyboard is open: a spare worker waiting for one
/// loads the model and observes nothing. Starting can take up to 500 ms of
/// the parent's two-second reply deadline, which holds because the first
/// request is sent before anything is typed: it runs no inference while the
/// model loads, and a loaded model's first words take well under the 1.2 s
/// the bridge is allowed.
fn serve(
    engine: &mut Engine,
    input: &mut impl Read,
    output: &mut impl Write,
    start: impl FnOnce() -> bool,
) -> Result<(), ()> {
    let mut start = Some(start);
    while let Ok(request) = receive::<Request>(input) {
        // Warming starts the model only: no reply, and no activity observer
        // until the keyboard sends text.
        if matches!(request, Request::Warm) {
            engine.status = engine.database.status();
            continue;
        }
        if let Some(start) = start.take() {
            engine.tracked = start();
        }
        send(output, &engine.respond(request))?;
    }
    Ok(())
}

pub fn run_from_args() -> bool {
    let args: Vec<_> = std::env::args_os().collect();
    if args.get(1).is_none_or(|s| s != ARG) {
        return false;
    }
    let work = || -> Result<(), ()> {
        // On Windows the app starts the worker through the Shell and talks
        // to it over named pipes named at the end of the command line.
        #[cfg(target_os = "windows")]
        let pipes = match crate::windows_worker_launch::connect_from_args(&args) {
            Some((4, pipes)) => pipes.map_err(|_| ())?,
            _ => return Err(()),
        };
        #[cfg(not(target_os = "windows"))]
        if args.len() != 4 {
            return Err(());
        }
        // The bundled TextSlinger runtime folder.
        let runtime = PathBuf::from(&args[2]);
        let (ignored, model): (Vec<u32>, super::Model) =
            serde_json::from_str(&args[3].to_string_lossy()).map_err(|_| ())?;
        if ignored.len() > 129 {
            return Err(());
        }
        #[cfg(target_os = "macos")]
        {
            // SAFETY: getppid takes no arguments and cannot fail.
            let parent = unsafe { libc::getppid() };
            std::thread::spawn(move || loop {
                std::thread::sleep(std::time::Duration::from_millis(250));
                // SAFETY: getppid takes no arguments and cannot fail.
                if unsafe { libc::getppid() } != parent {
                    // The parent creates a dedicated group for this process tree.
                    // SAFETY: getpgrp, getpid and kill take plain integers.
                    // kill(0) only signals this process's own group, and only
                    // when this process leads that group, so it cannot reach
                    // the app's group.
                    unsafe {
                        if libc::getpgrp() == libc::getpid() {
                            libc::kill(0, libc::SIGKILL);
                        }
                    }
                    std::process::exit(0);
                }
            });
        }
        activity::set_ignored(ignored);
        let mut engine = Engine::new(Database::open(&runtime, model), false);
        #[cfg(target_os = "windows")]
        {
            let crate::windows_worker_launch::WorkerPipes {
                mut input,
                mut output,
            } = pipes;
            serve(&mut engine, &mut input, &mut output, activity::start)?;
        }
        #[cfg(target_os = "macos")]
        {
            serve(
                &mut engine,
                &mut std::io::stdin().lock(),
                &mut std::io::stdout().lock(),
                activity::start,
            )?;
        }
        Ok(())
    };
    let _ = work();
    true
}

#[cfg(test)]
mod tests {
    mod textslinger;

    use super::*;
    fn engine() -> Engine {
        let mut e = Engine::new(Database::fixture(), true);
        e.foreground = || Ok(1);
        e.observe = || (0, true);
        e.last_activity = || 0;
        e
    }
    fn edit(edit: Edit) -> RecordedEdit {
        RecordedEdit {
            edit,
            foreground: 1,
            time: 10,
        }
    }
    fn append(s: &str) -> RecordedEdit {
        edit(Edit::Append(s.into()))
    }
    fn query(revision: u64, edits: Vec<RecordedEdit>) -> Vec<u8> {
        let mut frame = Vec::new();
        send(
            &mut frame,
            &Request::Query {
                abbreviations: None,
                displayed: None,
                generation: 0,
                edits,
                revision,
                shift: Shift::Off,
                caps: false,
                sentence_start: false,
                layout: None,
            },
        )
        .unwrap();
        frame
    }
    struct Deferred {
        pending: bool,
    }
    impl super::super::model::Predict for Deferred {
        fn predict(&mut self, _: &str, _: &str) -> Result<super::super::model::Prediction, ()> {
            self.pending = true;
            Ok(super::super::model::Prediction {
                words: crate::prediction::slots(["water", "walk", "waffle"]),
            })
        }
        fn poll(&mut self) -> Option<super::super::model::Prediction> {
            std::mem::take(&mut self.pending).then(|| super::super::model::Prediction {
                words: crate::prediction::slots(["water", "walk", "waffle", "walnut", "wavy"]),
            })
        }
        fn pending(&self) -> bool {
            self.pending
        }
        fn reset(&mut self) {
            self.pending = false;
        }
    }
    fn request(edits: Vec<RecordedEdit>, revision: u64, displayed: Option<u64>) -> Request {
        Request::Query {
            abbreviations: None,
            generation: revision,
            edits,
            revision,
            displayed,
            shift: Shift::Off,
            caps: false,
            sentence_start: false,
            layout: None,
        }
    }
    /// A query with nothing new, under the engine's generation and revision.
    fn request_at(e: &Engine, displayed: Option<u64>) -> Request {
        Request::Query {
            abbreviations: None,
            generation: e.generation,
            edits: vec![],
            revision: e.revision,
            displayed,
            shift: Shift::Off,
            caps: false,
            sentence_start: false,
            layout: None,
        }
    }
    /// The text before, the prefix and the words to leave out of a request.
    type AskedFor = (String, String, Vec<String>);
    /// A larger model used on request: each request takes the next answer,
    /// which arrives on the second poll. It records what it was asked.
    #[derive(Default)]
    struct OnRequest {
        answers: Vec<Vec<&'static str>>,
        polls: Option<u8>,
        late: bool,
        asked: std::sync::Arc<std::sync::Mutex<Vec<AskedFor>>>,
    }
    impl super::super::model::Predict for OnRequest {
        fn predict(&mut self, _: &str, _: &str) -> Result<super::super::model::Prediction, ()> {
            Ok(super::super::model::Prediction {
                words: crate::prediction::slots(["water", "walk"]),
            })
        }
        fn poll(&mut self) -> Option<super::super::model::Prediction> {
            let polls = self.polls?;
            self.polls = polls.checked_sub(1);
            if self.polls.is_some() {
                return None;
            }
            let words = self.answers.remove(0);
            (!words.is_empty()).then(|| super::super::model::Prediction {
                words: crate::prediction::slots(words),
            })
        }
        fn pending(&self) -> bool {
            self.polls.is_some()
        }
        fn reset(&mut self) {
            self.polls = None;
        }
        fn offers_more(&mut self) -> bool {
            true
        }
        fn more(&mut self, before: &str, prefix: &str, shown: &[String]) -> bool {
            self.asked
                .lock()
                .unwrap()
                .push((before.into(), prefix.into(), shown.to_vec()));
            self.polls = Some(1);
            true
        }
        fn more_was_late(&self) -> bool {
            self.late
        }
    }
    fn replied(response: Response) -> (Batch, More, bool) {
        match response {
            Response::Suggestions {
                batch: Some(batch),
                more,
                pending,
                ..
            } => (batch, more, pending),
            _ => panic!("missing batch"),
        }
    }
    fn ask(e: &mut Engine) -> (Batch, More, bool) {
        let (generation, revision) = (e.generation + 1, e.revision);
        replied(e.respond(Request::More {
            generation,
            revision,
        }))
    }
    #[test]
    fn asking_for_more_words_replaces_those_shown_without_repeating_any() {
        let mut e = engine();
        let model = OnRequest {
            answers: vec![vec!["wander", "warm"], vec!["wave"], vec![]],
            ..Default::default()
        };
        let asked = model.asked.clone();
        e.database = Database::with_predictor(Box::new(model));
        let (first, more, pending) =
            replied(e.respond(request(vec![append("Hi. We wa")], 1, None)));
        assert_eq!((more, pending), (More::Offered, false));
        let mut shown = first.clone();
        for words in [vec!["wander", "warm"], vec!["wave"]] {
            // The words shown stay, and can still be chosen, until more come.
            let (kept, more, pending) = ask(&mut e);
            assert_eq!(
                (kept.token, more, pending),
                (shown.token, More::Finding, true)
            );
            // Choosing the key again while it looks asks for nothing.
            let count = asked.lock().unwrap().len();
            assert_eq!(ask(&mut e).1, More::Finding);
            assert_eq!(asked.lock().unwrap().len(), count);
            let (kept, more, _) = replied(e.respond(request_at(&e, Some(shown.token))));
            assert_eq!((kept.token, more), (shown.token, More::Finding));
            let (found, more, pending) = replied(e.respond(request_at(&e, Some(shown.token))));
            assert_eq!((more, pending), (More::Offered, false));
            assert_eq!(found.words, crate::prediction::slots(words));
            shown = found;
        }
        ask(&mut e);
        let (last, more) = loop {
            let (batch, more, _) = replied(e.respond(request_at(&e, Some(shown.token))));
            if more != More::Finding {
                break (batch, more);
            }
        };
        assert_eq!((last.token, more), (shown.token, More::Exhausted));
        // There is nothing left to ask for until the text changes.
        assert_eq!(ask(&mut e).1, More::Exhausted);
        let expected: Vec<_> = [
            vec!["water", "walk"],
            vec!["water", "walk", "wander", "warm"],
            vec!["water", "walk", "wander", "warm", "wave"],
        ]
        .into_iter()
        .map(|seen| {
            (
                "Hi. We ".to_owned(),
                "wa".to_owned(),
                seen.into_iter().map(str::to_owned).collect::<Vec<_>>(),
            )
        })
        .collect();
        assert_eq!(*asked.lock().unwrap(), expected);
        // The last words can be chosen as any other suggestion.
        assert_eq!(e.accept(last.token, 0), Some((0, "ve ".into())));
        // Typing brings back the quick words and starts over.
        let (batch, more, _) = replied(e.respond(request(vec![append("l")], 2, None)));
        assert_eq!(more, More::Offered);
        assert_eq!(e.seen, ["walk"]);
        assert_eq!(batch.words[0].as_deref(), Some("walk"));
    }
    #[test]
    fn earlier_pages_keep_their_own_insert_only_until_the_text_changes() {
        for edit in [false, true] {
            let mut e = engine();
            e.database = Database::with_predictor(Box::new(OnRequest {
                answers: vec![vec!["wander"], vec!["wave"]],
                ..Default::default()
            }));
            let first = response_batch(e.respond(request(vec![append("Hi. We wa")], 1, None)));
            let mut shown = first.token;
            for _ in 0..2 {
                ask(&mut e);
                while e.more() == More::Finding {
                    shown = response_batch(e.respond(request_at(&e, Some(shown)))).token;
                }
            }
            e.respond(request_at(&e, Some(shown)));
            if edit {
                e.respond(request(vec![append("l")], 2, None));
                assert!(e.accept(first.token, 0).is_none());
            } else {
                assert_eq!(e.accept(first.token, 0), Some((0, "ter ".into())));
                assert!(e.accept(shown, 0).is_none());
            }
        }
    }
    #[test]
    fn more_words_need_text_a_ready_model_and_an_undisturbed_window() {
        let with_model = || {
            let mut e = engine();
            e.database = Database::with_predictor(Box::new(OnRequest {
                answers: vec![vec!["wander"]],
                ..Default::default()
            }));
            e
        };
        let mut e = with_model();
        assert_eq!(
            replied(e.respond(request(vec![], 1, None))).1,
            More::NothingToRead
        );
        assert_eq!(ask(&mut e).1, More::NothingToRead);
        // A model that is never asked, or not ready, offers nothing.
        let mut e = engine();
        assert_eq!(
            replied(e.respond(request(vec![append("We wa")], 1, None))).1,
            More::Unavailable
        );
        assert_eq!(ask(&mut e).1, More::Unavailable);
        // A click elsewhere ends the search with the text it was for.
        for before_asking in [true, false] {
            let mut e = with_model();
            e.respond(request(vec![append("We wa")], 1, None));
            if !before_asking {
                assert_eq!(ask(&mut e).1, More::Finding);
            }
            e.observe = || (1, true);
            let request = if before_asking {
                Request::More {
                    generation: 1,
                    revision: 1,
                }
            } else {
                request_at(&e, None)
            };
            assert!(matches!(
                e.respond(request),
                Response::Suggestions {
                    batch: None,
                    more: More::NothingToRead,
                    pending: false,
                    ..
                }
            ));
        }
        // So does a new generation, as when the keyboard is reopened.
        let mut e = with_model();
        e.respond(request(vec![append("We wa")], 1, None));
        ask(&mut e);
        e.generation -= 1;
        let mut reopened = request_at(&e, None);
        if let Request::Query { generation, .. } = &mut reopened {
            *generation += 1;
        }
        let (batch, more, pending) = replied(e.respond(reopened));
        assert_eq!((more, pending), (More::Offered, false));
        assert_eq!(batch.words[0].as_deref(), Some("water"));
    }
    #[test]
    fn running_out_of_time_lets_the_person_ask_again() {
        let mut e = engine();
        e.database = Database::with_predictor(Box::new(OnRequest {
            answers: vec![vec![], vec!["wander"]],
            late: true,
            ..Default::default()
        }));
        let first = replied(e.respond(request(vec![append("We wa")], 1, None))).0;
        for (token, more) in [
            (first.token, More::Offered),
            (first.token + 1, More::Offered),
        ] {
            assert_eq!(ask(&mut e).1, More::Finding);
            e.respond(request_at(&e, Some(first.token)));
            let (batch, now, _) = replied(e.respond(request_at(&e, Some(first.token))));
            assert_eq!((batch.token, now), (token, more));
        }
    }
    #[test]
    fn more_words_that_cannot_be_offered_leave_those_shown() {
        let mut e = engine();
        e.database = Database::with_predictor(Box::new(OnRequest {
            answers: vec![vec!["tree"]],
            ..Default::default()
        }));
        let first = replied(e.respond(request(vec![append("We wa")], 1, None))).0;
        ask(&mut e);
        e.respond(request_at(&e, Some(first.token)));
        let (batch, more, _) = replied(e.respond(request_at(&e, Some(first.token))));
        assert_eq!((batch.token, more), (first.token, More::Exhausted));
        assert_eq!(e.accept(first.token, 0), Some((0, "ter ".into())));
    }
    fn response_batch(response: Response) -> Batch {
        match response {
            Response::Suggestions { batch: Some(b), .. } => b,
            _ => panic!("missing batch"),
        }
    }
    /// Corrects any prefix to "help" when given keys, and says how many keys
    /// it was given.
    struct Slips(std::sync::Arc<std::sync::Mutex<Vec<usize>>>);
    impl super::super::model::Predict for Slips {
        fn predict(&mut self, _: &str, _: &str) -> Result<super::super::model::Prediction, ()> {
            unreachable!("the worker always passes keys, even none")
        }
        fn predict_near(
            &mut self,
            _: &str,
            prefix: &str,
            keys: &[KeyPosition],
        ) -> Result<super::super::model::Prediction, ()> {
            self.0.lock().unwrap().push(keys.len());
            Ok(super::super::model::Prediction {
                words: crate::prediction::slots(
                    ["help", "hrly", "can't"]
                        .into_iter()
                        .filter(|w| !keys.is_empty() || w.starts_with(&prefix.to_lowercase())),
                ),
            })
        }
    }
    fn layout_request(text: &str, revision: u64, layout: Option<KeyboardLayout>) -> Request {
        Request::Query {
            abbreviations: None,
            generation: 0,
            edits: vec![edit(Edit::Reset), append(text)],
            revision,
            displayed: None,
            shift: Shift::Off,
            caps: false,
            sentence_start: false,
            layout,
        }
    }
    #[test]
    fn transient_read_failure_retries_without_another_save() {
        let folder = tempfile::tempdir().unwrap();
        let mut e = engine();
        let now = std::time::Instant::now();
        let file = folder.path().join(crate::abbreviations::FILE);
        crate::abbreviations::run(
            folder.path(),
            crate::abbreviations::Action::Create {
                shortcut: "ty".into(),
                text: "Thank you".into(),
            },
        )
        .unwrap();
        let saved = std::fs::read(&file).unwrap();
        std::fs::write(&file, b"").unwrap();
        e.refresh_abbreviations(folder.path(), 1, now);
        let first = response_batch(e.respond(layout_request("ty", 1, None)));
        let retry = now + std::time::Duration::from_secs(2);
        e.refresh_abbreviations(folder.path(), 1, retry);
        assert_eq!(e.snapshot.as_deref(), Some("ty"));
        let unchanged = response_batch(e.respond(request_at(&e, Some(first.token))));
        assert_eq!(unchanged.token, first.token);

        std::fs::write(&file, saved).unwrap();
        e.refresh_abbreviations(folder.path(), 1, retry);
        assert_eq!(e.abbreviations.expansion("ty"), None);
        e.refresh_abbreviations(folder.path(), 1, retry + std::time::Duration::from_secs(2));
        let recovered = response_batch(e.respond(request_at(&e, Some(first.token))));
        assert_eq!(recovered.words[0].as_deref(), Some("Thank you"));
    }

    #[test]
    fn abbreviation_reloads_and_replaces_exactly_the_owned_shortcut() {
        use crate::abbreviations::{run, Action};
        let folder = tempfile::tempdir().unwrap();
        let mut e = engine();
        let query = |text: &str, revision| {
            let mut req = layout_request(text, revision, None);
            if let Request::Query { abbreviations, .. } = &mut req {
                *abbreviations = Some((folder.path().to_owned(), revision));
            }
            req
        };
        run(
            folder.path(),
            Action::Create {
                shortcut: "brb".into(),
                text: "Be right back!".into(),
            },
        )
        .unwrap();
        for (revision, other) in [(1, "br"), (2, "xbrb"), (3, "brb ")] {
            let b = response_batch(e.respond(query(other, revision)));
            assert!(!b.words.iter().flatten().any(|w| w == "Be right back!"));
        }
        let b = response_batch(e.respond(query("Hello BRB", 4)));
        assert_eq!(b.words[0].as_deref(), Some("Be right back!"));
        assert_eq!(e.accept(b.token, 0), Some((3, "Be right back! ".into())));
        run(
            folder.path(),
            Action::Update {
                shortcut: "brb".into(),
                text: "Back soon.".into(),
                if_version: 1,
                new_shortcut: None,
            },
        )
        .unwrap();
        let b = response_batch(e.respond(query("Hello BRB", 5)));
        assert_eq!(b.words[0].as_deref(), Some("Back soon."));
        run(
            folder.path(),
            Action::Delete {
                shortcut: "brb".into(),
                if_version: 2,
            },
        )
        .unwrap();
        let b = response_batch(e.respond(query("Hello BRB", 6)));
        assert_ne!(b.words[0].as_deref(), Some("Back soon."));
    }

    #[test]
    fn a_nearby_key_correction_replaces_only_the_typed_prefix() {
        let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut e = engine();
        e.database = Database::with_predictor(Box::new(Slips(calls.clone())));
        let layout = Some(KeyboardLayout::Qwerty);
        for (revision, typed, help, completed) in [
            (1, "can you hrl", "help", "hrly"),
            (2, "Hrl", "Help", "Hrly"),
            (3, "HRL", "HELP", "HRLY"),
        ] {
            let batch = response_batch(e.respond(layout_request(typed, revision, layout)));
            let shown: Vec<_> = batch.words.iter().flatten().map(String::as_str).collect();
            assert_eq!(shown[..2], [help, completed]);
            let insert = e.respond(Request::Accept {
                generation: 0,
                token: batch.token,
                revision,
                index: 0,
            });
            // Three Backspaces remove "hrl", then the whole word is typed.
            assert!(
                matches!(insert, Response::Insert { backspaces: 3, text: Some(ref t), .. } if *t == format!("{help} ")),
                "{typed}"
            );
        }
        assert!(calls.lock().unwrap().iter().all(|&n| n == 26));
        // A one-letter prefix and an apostrophe are completed, never replaced.
        for (revision, typed) in [(4, "h"), (5, "can'")] {
            let batch = response_batch(e.respond(layout_request(typed, revision, layout)));
            assert!(
                batch
                    .words
                    .iter()
                    .flatten()
                    .all(|w| w.to_lowercase().starts_with(typed)),
                "{typed}: {:?}",
                batch.words
            );
        }
        // Without a layout, nothing is corrected.
        let batch = response_batch(e.respond(layout_request("hrl", 6, None)));
        assert_eq!(batch.words, crate::prediction::slots(["hrly"]));
        assert_eq!(calls.lock().unwrap().last(), Some(&0));
    }
    #[test]
    fn an_open_keyboard_suggests_first_words_before_anything_is_typed() {
        struct FirstWords;
        impl super::super::model::Predict for FirstWords {
            fn predict(
                &mut self,
                before: &str,
                prefix: &str,
            ) -> Result<super::super::model::Prediction, ()> {
                assert_eq!((before, prefix), ("", ""));
                Ok(super::super::model::Prediction {
                    words: crate::prediction::slots(["the", "I"]),
                })
            }
        }
        let mut e = engine();
        e.database = Database::with_predictor(Box::new(FirstWords));
        // The keyboard has just opened: no edits, and a capital is due.
        let batch = e.query(vec![], 1, Shift::Off, false, true).unwrap();
        assert_eq!(batch.words, crate::prediction::slots(["The", "I"]));
        // Choosing one deletes nothing and types the word and a space.
        assert_eq!(e.accept(batch.token, 0), Some((0, "The ".to_owned())));

        // After Enter the buffer is empty again, and first words come back.
        let mut e = engine();
        e.database = Database::with_predictor(Box::new(FirstWords));
        e.query(
            vec![append("hi"), edit(Edit::End)],
            1,
            Shift::Off,
            false,
            false,
        )
        .unwrap();
        let again = e.query(vec![], 1, Shift::Off, false, false).unwrap();
        assert_eq!(again.words, crate::prediction::slots(["the", "I"]));
        // Deleting what was typed returns to that start.
        let back = e
            .query(
                vec![append("a"), edit(Edit::Backspace)],
                2,
                Shift::Off,
                false,
                false,
            )
            .unwrap();
        assert_eq!(back.words, crate::prediction::slots(["the", "I"]));

        // After any other clear the caret may be inside or just after a
        // word, so nothing is offered until something is typed.
        let mut e = engine();
        e.database = Database::with_predictor(Box::new(FirstWords));
        assert!(e
            .query(vec![edit(Edit::Reset)], 1, Shift::Off, false, false)
            .is_none());
        let mut e = engine();
        e.database = Database::with_predictor(Box::new(FirstWords));
        assert!(e.query(vec![], 1, Shift::Off, false, false).is_some());
        // Outside input, such as a click into a word.
        e.observe = || (1, true);
        assert!(e.query(vec![], 2, Shift::Off, false, false).is_none());
        // A Backspace past the start of the buffer.
        let mut e = engine();
        e.database = Database::with_predictor(Box::new(FirstWords));
        assert!(e
            .query(vec![edit(Edit::Backspace)], 1, Shift::Off, false, false)
            .is_none());
        // Another window.
        let mut e = engine();
        e.database = Database::with_predictor(Box::new(FirstWords));
        assert!(e.query(vec![], 1, Shift::Off, false, false).is_some());
        e.foreground = || Ok(2);
        assert!(e.query(vec![], 2, Shift::Off, false, false).is_none());
    }
    #[test]
    fn words_that_read_the_same_once_cased_take_one_slot() {
        struct Variants;
        impl super::super::model::Predict for Variants {
            fn predict(
                &mut self,
                _: &str,
                prefix: &str,
            ) -> Result<super::super::model::Prediction, ()> {
                let words: &[&str] = if prefix.is_empty() {
                    &["with", "With", "I", "will"]
                } else {
                    &["I", "in", "I'm", "it"]
                };
                Ok(super::super::model::Prediction {
                    words: crate::prediction::slots(words.iter().copied()),
                })
            }
        }
        let mut e = engine();
        e.database = Database::with_predictor(Box::new(Variants));
        // At a sentence start "with" reads "With", so it is shown once.
        let batch = e
            .query(vec![append("Done. ")], 1, Shift::Off, false, true)
            .unwrap();
        assert_eq!(batch.words, crate::prediction::slots(["With", "I", "Will"]));
        // A lowercase "i" offers "I", restored by retyping the one letter.
        let batch = e
            .query(
                vec![edit(Edit::Reset), append("so i")],
                2,
                Shift::Off,
                false,
                false,
            )
            .unwrap();
        assert_eq!(
            batch.words,
            crate::prediction::slots(["I", "in", "I'm", "it"])
        );
        assert_eq!(e.accept(batch.token, 0), Some((1, "I ".into())));
    }
    #[test]
    fn a_layout_change_predicts_again_for_the_new_keys() {
        let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut e = engine();
        e.database = Database::with_predictor(Box::new(Slips(calls.clone())));
        let first =
            response_batch(e.respond(layout_request("hrl", 1, Some(KeyboardLayout::Qwerty))));
        let same = e.respond(Request::Query {
            abbreviations: None,
            generation: 0,
            edits: vec![],
            revision: 1,
            displayed: Some(first.token),
            shift: Shift::Off,
            caps: false,
            sentence_start: false,
            layout: Some(KeyboardLayout::CommonLetters),
        });
        assert_ne!(response_batch(same).token, first.token);
        assert_eq!(calls.lock().unwrap().len(), 2);
    }
    #[test]
    fn unshown_words_leave_no_gap() {
        struct Gappy;
        impl super::super::model::Predict for Gappy {
            fn predict(&mut self, _: &str, _: &str) -> Result<super::super::model::Prediction, ()> {
                Ok(super::super::model::Prediction {
                    words: [
                        None,
                        Some("water".into()),
                        Some("tree".into()),
                        Some("walk".into()),
                        Some("wavy".into()),
                    ],
                })
            }
        }
        let mut e = engine();
        e.database = Database::with_predictor(Box::new(Gappy));
        let b = response_batch(e.respond(request(vec![append("wa")], 1, None)));
        assert_eq!(b.words, crate::prediction::slots(["water", "walk", "wavy"]));
        assert_eq!(e.accept(b.token, 1), Some((0, "lk ".into())));
        let mut e = engine();
        e.database = Database::with_predictor(Box::new(Gappy));
        let b = response_batch(e.respond(request(vec![append("wa")], 1, None)));
        // The slots after the shown words stay empty.
        assert!(e.accept(b.token, 3).is_none());
        assert_eq!(e.accept(b.token, 2), Some((0, "vy ".into())));
    }
    #[test]
    fn generated_words_fill_slots_the_instant_words_left() {
        struct Sparse {
            pending: bool,
        }
        impl super::super::model::Predict for Sparse {
            fn predict(&mut self, _: &str, _: &str) -> Result<super::super::model::Prediction, ()> {
                self.pending = true;
                Ok(super::super::model::Prediction {
                    words: crate::prediction::slots(["water"]),
                })
            }
            fn poll(&mut self) -> Option<super::super::model::Prediction> {
                std::mem::take(&mut self.pending).then(|| super::super::model::Prediction {
                    words: crate::prediction::slots(["water", "walnut", "wavy"]),
                })
            }
            fn pending(&self) -> bool {
                self.pending
            }
        }
        let mut e = engine();
        e.database = Database::with_predictor(Box::new(Sparse { pending: false }));
        let immediate = response_batch(e.respond(request(vec![append("wa")], 1, None)));
        assert_eq!(immediate.words, crate::prediction::slots(["water"]));
        let refined = response_batch(e.respond(request(vec![], 1, Some(immediate.token))));
        assert!(refined.refined);
        assert_eq!(
            refined.words,
            crate::prediction::slots(["water", "walnut", "wavy"])
        );
        e.respond(request(vec![], 1, Some(refined.token)));
        assert_eq!(e.accept(refined.token, 1), Some((0, "lnut ".into())));
    }
    #[test]
    fn refinement_preserves_the_displayed_acceptance_and_retires_it_on_ack() {
        for accept_old in [true, false] {
            let mut e = engine();
            e.database = Database::with_predictor(Box::new(Deferred { pending: false }));
            let immediate = response_batch(e.respond(request(vec![append("wa")], 1, None)));
            assert!(!immediate.refined);
            let refined = response_batch(e.respond(request(vec![], 1, Some(immediate.token))));
            assert!(refined.refined);
            assert_eq!(&refined.words[..3], &immediate.words[..3]);
            assert_eq!(refined.words[3].as_deref(), Some("walnut"));
            assert_eq!(refined.words[4].as_deref(), Some("wavy"));
            if accept_old {
                assert_eq!(e.accept(immediate.token, 0), Some((0, "ter ".into())));
                assert!(e.accept(refined.token, 0).is_none());
            } else {
                e.respond(request(vec![], 1, Some(refined.token)));
                assert!(e.accept(immediate.token, 0).is_none());
                assert_eq!(e.accept(refined.token, 4), Some((0, "vy ".into())));
            }
        }
    }
    #[test]
    fn context_change_and_wrong_generation_reject_prior_batches() {
        let mut e = engine();
        e.database = Database::with_predictor(Box::new(Deferred { pending: false }));
        let old = response_batch(e.respond(request(vec![append("wa")], 1, None)));
        e.respond(request(vec![append("l")], 2, Some(old.token)));
        assert!(e.accept(old.token, 0).is_none());
        let current = e.batch.as_ref().unwrap().token;
        let result = e.respond(Request::Accept {
            generation: 1,
            token: current,
            revision: 2,
            index: 0,
        });
        assert!(matches!(result, Response::Insert { text: None, .. }));
        assert!(!e.database.pending());
    }
    #[test]
    fn the_observer_starts_once_on_the_first_request() {
        use std::cell::Cell;
        let started = Cell::new(0);
        let start = || {
            started.set(started.get() + 1);
            true
        };
        // A spare worker: the pipe closes before any request arrives.
        let mut idle = Engine::new(Database::fixture(), false);
        let mut output = Vec::new();
        serve(&mut idle, &mut std::io::Cursor::new([]), &mut output, start).unwrap();
        assert_eq!(started.get(), 0);
        assert!(!idle.tracked);
        assert!(output.is_empty());

        // A warmed spare loads its model, without a reply or an observer.
        let mut warmed = Engine::new(Database::fixture(), false);
        let mut frame = Vec::new();
        send(&mut frame, &Request::Warm).unwrap();
        let mut output = Vec::new();
        serve(
            &mut warmed,
            &mut std::io::Cursor::new(frame),
            &mut output,
            start,
        )
        .unwrap();
        assert_eq!(started.get(), 0);
        assert!(!warmed.tracked);
        assert!(output.is_empty());
        assert_eq!(warmed.status, Status::Ready);

        let mut e = engine();
        e.tracked = false;
        let input = [query(1, vec![append("wa")]), query(2, vec![append("t")])].concat();
        let mut output = Vec::new();
        serve(&mut e, &mut std::io::Cursor::new(input), &mut output, start).unwrap();
        assert_eq!(started.get(), 1);
        assert!(e.tracked);
        let mut replies = std::io::Cursor::new(output);
        for _ in 0..2 {
            assert!(matches!(
                receive::<Response>(&mut replies),
                Ok(Response::Suggestions { tracking: true, .. })
            ));
        }

        // An observer that cannot start leaves prediction untracked.
        let mut e = engine();
        let input = query(1, vec![]);
        let mut output = Vec::new();
        serve(
            &mut e,
            &mut std::io::Cursor::new(input),
            &mut output,
            || false,
        )
        .unwrap();
        assert!(!e.tracked);
    }
    #[test]
    fn normalized_prefixes_preserve_typed_graphemes_and_apostrophes() {
        assert_eq!(prefix_offset("café", "cafe\u{301}"), Some("café".len()));
        assert_eq!(prefix_offset("I'm", "i’"), Some(2));
        assert_eq!(prefix_offset("can't", "can’"), Some(4));
        assert_eq!(restored("i’", "I'").as_deref(), Some("I’"));
        assert_eq!(restored("cafe\u{301}", "café"), None);
        assert_eq!(prefix_offset("water", "wax"), None);
        assert_eq!(prefix_offset("water", ""), Some(0));
    }

    #[test]
    fn normalized_completions_insert_without_rewriting_typed_accents_or_apostrophes() {
        for (typed, expected, deletion, insertion) in [
            ("cafe\u{301}", "cafe\u{301}", 0, " "),
            ("can’", "can’t", 0, "t "),
            ("i’", "I’m", 2, "I’m "),
        ] {
            let mut e = engine();
            let b = e
                .query(vec![append(typed)], 1, Shift::Off, false, false)
                .unwrap();
            assert_eq!(b.words, crate::prediction::slots([expected]));
            assert_eq!(e.accept(b.token, 0), Some((deletion, insertion.to_owned())));
        }
        let mut e = engine();
        assert!(e.query(vec![], 1, Shift::Off, false, false).is_some());
        assert!(!e
            .query(vec![append("I need ")], 2, Shift::Off, false, false)
            .unwrap()
            .words
            .is_empty());
    }

    #[test]
    fn text_typed_during_loading_is_predicted_when_ready_without_another_edit() {
        let mut e = engine();
        let (loading, _pending) = Database::pending_fixture();
        e.database = loading;
        let waiting = e
            .query(vec![append("wa")], 1, Shift::Off, false, false)
            .unwrap();
        assert!(waiting.words.iter().all(Option::is_none));
        assert_eq!(e.status, Status::Loading);
        e.database = Database::fixture();
        let ready = e.query(vec![], 1, Shift::Off, false, false).unwrap();
        assert_eq!(
            ready.words,
            crate::prediction::slots(["water", "waffle", "walk"])
        );
        assert_ne!(ready.token, waiting.token);
        // Once ready, an unchanged query retains the scan choice identity.
        assert_eq!(
            e.query(vec![], 1, Shift::Off, false, false).unwrap().token,
            ready.token
        );
    }
    #[test]
    fn a_batch_built_while_loading_is_never_reported_ready() {
        use crate::prediction::database::Loaded;
        use std::cell::{Cell, RefCell};
        use std::sync::mpsc::SyncSender;
        thread_local! {
            static CALLS: Cell<u8> = const { Cell::new(0) };
            static LOADED: RefCell<Option<SyncSender<Loaded>>> =
                const { RefCell::new(None) };
        }
        let mut e = engine();
        let (loading, loaded) = Database::pending_fixture();
        e.database = loading;
        LOADED.with(|slot| *slot.borrow_mut() = Some(loaded));
        // The third look at activity is the check after the batch is built:
        // the model finishes loading just then.
        e.observe = || {
            CALLS.with(|calls| calls.set(calls.get() + 1));
            if CALLS.with(Cell::get) == 3 {
                if let Some(loaded) = LOADED.with(|slot| slot.borrow_mut().take()) {
                    loaded
                        .send(Ok(Box::new(Deferred { pending: false })))
                        .unwrap();
                }
            }
            (0, true)
        };
        let Response::Suggestions { batch, status, .. } =
            e.respond(request(vec![append("wa")], 1, None))
        else {
            panic!("suggestions expected")
        };
        // Once more for tracking, after the model was delivered.
        assert_eq!(CALLS.with(Cell::get), 4);
        assert!(batch.unwrap().words.iter().all(Option::is_none));
        assert_eq!(status, Status::Loading);
        // The next query, with no new edit, predicts with the loaded model.
        let Response::Suggestions { batch, status, .. } = e.respond(request(vec![], 1, None))
        else {
            panic!("suggestions expected")
        };
        assert_eq!(status, Status::Ready);
        assert_eq!(batch.unwrap().words[0].as_deref(), Some("water"));
    }
    #[test]
    fn first_letter_and_completion_chain_use_only_buffer() {
        let mut e = engine();
        let first = e
            .query(vec![append("w")], 1, Shift::Off, false, false)
            .unwrap();
        assert!(first.words.iter().flatten().any(|w| w == "water"));
        let b = e
            .query(vec![append("a")], 2, Shift::Off, false, false)
            .unwrap();
        assert_eq!(b.words[0].as_deref().unwrap(), "water");
        let (deleted, suffix) = e.accept(b.token, 0).unwrap();
        assert_eq!(deleted, 0);
        assert_eq!(suffix, "ter ");
        assert!(e.accept(b.token, 0).is_none());
        e.query(vec![append(&suffix)], 3, Shift::Off, false, false);
        assert_eq!(e.buffer, "water ");
        e.query(
            vec![edit(Edit::Reset), append("wa")],
            4,
            Shift::Off,
            false,
            false,
        )
        .unwrap();
        assert_eq!(e.buffer, "wa");
    }
    #[test]
    fn delayed_observer_start_discards_unobserved_edits() {
        let mut e = engine();
        // A Switchify edit at 10 and external activity at 11 both precede
        // observer startup at 12. Only typing after startup is trustworthy.
        e.last_activity = || 12;
        e.query(vec![append("wa")], 1, Shift::Off, false, false);
        assert!(e.buffer.is_empty());
        let mut fresh = append("w");
        fresh.time = 13;
        assert!(e.query(vec![fresh], 2, Shift::Off, false, false).is_some());
        assert_eq!(e.buffer, "w");
    }
    #[test]
    fn queued_edits_are_scoped_to_window_and_external_activity() {
        let mut e = engine();
        let b = e
            .query(vec![append("wa")], 1, Shift::Off, false, false)
            .unwrap();
        e.observe = || (1, true);
        e.last_activity = || 11;
        assert!(e.accept(b.token, 0).is_none());
        let mut fresh = append("he");
        fresh.time = 12;
        e.query(vec![append("ter"), fresh], 2, Shift::Off, false, false);
        assert_eq!(e.buffer, "he");
        e.foreground = || Ok(2);
        e.query(vec![append("wa")], 3, Shift::Off, false, false);
        assert!(e.buffer.is_empty());
    }
    #[test]
    fn unicode_backspace_bounds_and_failed_edits_reset_context() {
        let mut e = engine();
        e.query(
            vec![
                append("wae\u{301}👩‍💻"),
                edit(Edit::Backspace),
                edit(Edit::Backspace),
            ],
            1,
            Shift::Off,
            false,
            false,
        );
        assert_eq!(e.buffer, "wa");
        for rev in 2..10 {
            e.query(
                vec![append(&" word".repeat(90))],
                rev,
                Shift::Off,
                false,
                false,
            );
        }
        assert!(e.buffer.chars().count() <= 512);
        assert!(e.clipped);
        e.query(vec![edit(Edit::Reset)], 10, Shift::Off, false, false);
        assert!(e.buffer.is_empty());
        e.query(vec![append("wa"); 513], 11, Shift::Off, false, false);
        assert!(e.buffer.is_empty());
    }
    #[test]
    fn stale_revisions_health_and_foreground_races_reject_acceptance() {
        let mut e = engine();
        let b = e
            .query(vec![append("wa")], 1, Shift::Off, false, false)
            .unwrap();
        assert!(matches!(
            e.respond(Request::Accept {
                generation: 0,
                token: b.token,
                revision: 2,
                index: 0
            }),
            Response::Insert { text: None, .. }
        ));
        assert!(e.buffer.is_empty());
        e.query(vec![append("wa")], 2, Shift::Off, false, false);
        assert!(e
            .query(vec![append("wa")], 2, Shift::Off, false, false)
            .is_none());
        let b = e
            .query(vec![append("wa")], 3, Shift::Off, false, false)
            .unwrap();
        e.observe = || (0, false);
        assert!(e.accept(b.token, 0).is_none());
        assert!(e
            .query(vec![append("wa")], 4, Shift::Off, false, false)
            .is_none());
    }
    #[test]
    fn casing_and_unchanged_context_keep_choice_identity() {
        let mut e = engine();
        let b = e
            .query(vec![append("Wa")], 1, Shift::Off, false, false)
            .unwrap();
        assert_eq!(b.words[0].as_deref().unwrap(), "Water");
        assert_eq!(
            e.query(vec![], 1, Shift::Off, false, false).unwrap().token,
            b.token
        );
        let upper = e.query(vec![], 1, Shift::Off, true, false).unwrap();
        assert_eq!(upper.words[0].as_deref().unwrap(), "WaTER");
        assert_ne!(upper.token, b.token);
    }
    #[test]
    fn accepting_restores_a_capital_the_typed_prefix_lacks_and_nothing_else() {
        assert_eq!(restored("lon", "Lon").as_deref(), Some("Lon"));
        assert_eq!(restored("i’", "I’").as_deref(), Some("I’"));
        assert_eq!(restored("whats", "Whats").as_deref(), Some("Whats"));
        assert_eq!(restored("Wa", "wa"), None);
        assert_eq!(restored("wa", "wa"), None);
        assert_eq!(restored("", ""), None);
        let mut e = engine();
        // The label reads as the text will, and only the prefix is deleted.
        let b = e
            .query(vec![append("wh")], 1, Shift::Off, false, false)
            .unwrap();
        assert_eq!(b.words, crate::prediction::slots(["WhatsApp"]));
        assert_eq!(e.accept(b.token, 0).unwrap(), (2, "WhatsApp ".to_owned()));
        // The edits the service queues afterwards leave the buffer reading
        // as the screen does.
        e.query(
            vec![
                edit(Edit::Backspace),
                edit(Edit::Backspace),
                append("WhatsApp "),
            ],
            2,
            Shift::Off,
            false,
            false,
        );
        assert_eq!(e.buffer, "WhatsApp ");
        // A capital the person typed is kept, and nothing is deleted.
        let b = e
            .query(
                vec![edit(Edit::Reset), append("Wh")],
                3,
                Shift::Off,
                false,
                false,
            )
            .unwrap();
        assert_eq!(b.words, crate::prediction::slots(["WhatsApp"]));
        assert_eq!(e.accept(b.token, 0).unwrap(), (0, "atsApp ".to_owned()));
        // A word in capitals is never retyped.
        let b = e
            .query(
                vec![edit(Edit::Reset), append("WH")],
                4,
                Shift::Off,
                false,
                false,
            )
            .unwrap();
        assert_eq!(e.accept(b.token, 0).unwrap(), (0, "ATSAPP ".to_owned()));
        match e.respond(Request::Accept {
            generation: 0,
            token: 0,
            revision: 99,
            index: 0,
        }) {
            Response::Insert {
                backspaces, text, ..
            } => {
                assert_eq!((backspaces, text), (0, None));
            }
            _ => panic!("expected an insert response"),
        }
    }
    #[test]
    fn an_all_caps_prefix_continues_in_capitals_whatever_the_modifiers() {
        let mut e = engine();
        e.query(vec![append("WA")], 1, Shift::Off, false, false)
            .unwrap();
        let row = e.query(vec![], 1, Shift::Off, false, false).unwrap();
        assert_eq!(row.words[0].as_deref().unwrap(), "WATER");
        assert_eq!(row.words[1].as_deref().unwrap(), "WAFFLE");
        assert_eq!(
            e.query(vec![], 1, Shift::Locked, false, false)
                .unwrap()
                .words[0]
                .as_deref()
                .unwrap(),
            "WATER"
        );
        assert_eq!(
            e.query(vec![], 1, Shift::Off, true, false).unwrap().words[0]
                .as_deref()
                .unwrap(),
            "WATER"
        );
        // One capital is a capitalised word, not a word in capitals.
        e.query(
            vec![edit(Edit::Reset), append("W")],
            2,
            Shift::Off,
            false,
            false,
        )
        .unwrap();
        assert_eq!(
            e.query(vec![], 2, Shift::Off, false, false).unwrap().words[0]
                .as_deref()
                .unwrap(),
            "Water"
        );
    }
    #[test]
    fn the_keyboard_alone_decides_a_sentence_start() {
        let mut e = engine();
        // Punctuation in the buffer is not enough: the keyboard may have seen
        // the person cancel the capital, or the buffer may have started
        // mid-line after a reset.
        let buffer_only = e
            .query(vec![append("Done! ")], 1, Shift::Off, false, false)
            .unwrap();
        assert_eq!(buffer_only.words[0].as_deref().unwrap(), "water");
        let suggestions = e.query(vec![], 1, Shift::Off, false, true).unwrap();
        assert_eq!(suggestions.words[0].as_deref().unwrap(), "Water");
        let locked = e.query(vec![], 1, Shift::Locked, false, true).unwrap();
        assert_eq!(locked.words[0].as_deref().unwrap(), "WATER");
        let once = e.query(vec![], 1, Shift::Once, false, true).unwrap();
        assert_eq!(once.words[0].as_deref().unwrap(), "Water");
        // Modifiers still mirror typing at a sentence start: Caps with Shift
        // locked cancel to lowercase letters, and Shift once under Caps
        // lowers only the first one, exactly as the keys would type them.
        assert_eq!(
            e.query(vec![], 1, Shift::Off, true, true).unwrap().words[0]
                .as_deref()
                .unwrap(),
            "WATER"
        );
        assert_eq!(
            e.query(vec![], 1, Shift::Locked, true, true).unwrap().words[0]
                .as_deref()
                .unwrap(),
            "Water"
        );
        assert_eq!(
            e.query(vec![], 1, Shift::Once, true, true).unwrap().words[0]
                .as_deref()
                .unwrap(),
            "wATER"
        );
    }
    /// Every combination of typed prefix, Shift, Caps and sentence start for
    /// one word, then the name cases with Caps off. The expected label and
    /// insert are written out by hand, so the table documents the behaviour
    /// rather than restating the rule.
    #[test]
    fn casing_matrix() {
        use Shift::{Locked, Off, Once};
        const EITHER: [bool; 2] = [false, true];
        // (typed, shift, caps, sentence starts, label, deleted, typed text)
        type Row = (
            &'static str,
            Shift,
            bool,
            &'static [bool],
            &'static str,
            usize,
            &'static str,
        );
        let rows: &[Row] = &[
            // Nothing of the word typed yet: the whole word is cased.
            ("", Off, false, &[false], "water", 0, "water "),
            ("", Off, false, &[true], "Water", 0, "Water "),
            ("", Once, false, &EITHER, "Water", 0, "Water "),
            ("", Locked, false, &EITHER, "WATER", 0, "WATER "),
            ("", Off, true, &EITHER, "WATER", 0, "WATER "),
            ("", Once, true, &EITHER, "wATER", 0, "wATER "),
            ("", Locked, true, &[false], "water", 0, "water "),
            ("", Locked, true, &[true], "Water", 0, "Water "),
            // Lowercase letters typed: modifiers case the rest only, and a
            // pending Shift once is left for the next typed letter.
            ("wa", Off, false, &EITHER, "water", 0, "ter "),
            ("wa", Once, false, &EITHER, "water", 0, "ter "),
            ("wa", Locked, false, &EITHER, "waTER", 0, "TER "),
            ("wa", Off, true, &EITHER, "waTER", 0, "TER "),
            ("wa", Once, true, &EITHER, "waTER", 0, "TER "),
            ("wa", Locked, true, &EITHER, "water", 0, "ter "),
            // A capital the person typed is kept.
            ("Wa", Off, false, &EITHER, "Water", 0, "ter "),
            ("Wa", Once, false, &EITHER, "Water", 0, "ter "),
            ("Wa", Locked, false, &EITHER, "WaTER", 0, "TER "),
            ("Wa", Off, true, &EITHER, "WaTER", 0, "TER "),
            ("Wa", Once, true, &EITHER, "WaTER", 0, "TER "),
            ("Wa", Locked, true, &EITHER, "Water", 0, "ter "),
            // A word typed in capitals continues in capitals.
            ("WA", Off, false, &EITHER, "WATER", 0, "TER "),
            ("WA", Once, false, &EITHER, "WATER", 0, "TER "),
            ("WA", Locked, false, &EITHER, "WATER", 0, "TER "),
            ("WA", Off, true, &EITHER, "WATER", 0, "TER "),
            ("WA", Once, true, &EITHER, "WATER", 0, "TER "),
            ("WA", Locked, true, &EITHER, "WATER", 0, "TER "),
            // A name restores its capital by retyping a lowercase prefix,
            // keeps a typed capital, and is never retyped in capitals.
            ("wh", Off, false, &EITHER, "WhatsApp", 2, "WhatsApp "),
            ("wh", Once, false, &EITHER, "WhatsApp", 2, "WhatsApp "),
            ("Wh", Off, false, &EITHER, "WhatsApp", 0, "atsApp "),
            ("WH", Off, false, &EITHER, "WHATSAPP", 0, "ATSAPP "),
        ];
        let mut e = engine();
        let mut revision = 0;
        let mut typed = None;
        for &(prefix, shift, caps, starts, label, deleted, text) in rows {
            if typed != Some(prefix) {
                typed = Some(prefix);
                revision += 1;
                // "Send " leaves a buffer whose current word is empty.
                let buffer = format!("Send {prefix}");
                e.query(
                    vec![edit(Edit::Reset), append(&buffer)],
                    revision,
                    Off,
                    false,
                    false,
                );
            }
            for &sentence_start in starts {
                let case = format!("{prefix:?} {shift:?} caps={caps} start={sentence_start}");
                let row = e
                    .query(vec![], revision, shift, caps, sentence_start)
                    .unwrap_or_else(|| panic!("no suggestions for {case}"));
                assert_eq!(row.words[0].as_deref().unwrap(), label, "label for {case}");
                assert_eq!(
                    e.accept(row.token, 0),
                    Some((deleted, text.to_owned())),
                    "insert for {case}"
                );
            }
        }
    }
    /// Suggests "water", then the given word.
    struct Second(&'static str);
    impl super::super::model::Predict for Second {
        fn predict(&mut self, _: &str, _: &str) -> Result<super::super::model::Prediction, ()> {
            Ok(super::super::model::Prediction {
                words: crate::prediction::slots(["water", self.0]),
            })
        }
    }
    #[test]
    fn suggestions_longer_than_input_allows_are_not_offered() {
        let fits = "a".repeat(crate::scan_executor::PREDICTION_TEXT - 1);
        let long = "a".repeat(crate::scan_executor::PREDICTION_TEXT);
        for (second, shown) in [(fits, true), (long, false)] {
            let word: &'static str = format!("w{second}").leak();
            let mut e = engine();
            e.database = Database::with_predictor(Box::new(Second(word)));
            // "Send w" leaves the rest of the word and a space to type:
            // exactly the limit, then one more.
            let row = response_batch(e.respond(request(vec![append("Send w")], 1, None)));
            assert_eq!(row.words[0].as_deref(), Some("water"));
            assert_eq!(
                row.words[1].is_some(),
                shown,
                "{} characters to type",
                word.len()
            );
        }
    }
    #[test]
    fn private_frames_are_bounded() {
        assert!(receive::<Request>(&mut &b"bad!"[..]).is_err());
        let request = Request::Query {
            abbreviations: None,
            displayed: None,
            generation: 0,
            revision: 1,
            edits: vec![append(&"x".repeat(LIMIT))],
            shift: Shift::Off,
            caps: false,
            sentence_start: false,
            layout: None,
        };
        assert!(send(&mut Vec::new(), &request).is_err());
    }
}
