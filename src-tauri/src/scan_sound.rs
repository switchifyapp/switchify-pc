//! The tick that plays each time the scan highlight moves, when the user has
//! turned on Sound while scanning.
use crate::scanning::{Frame, Rect, TileRole};

/// Where the highlight is: point scanning's grid block or the radar's area,
/// and which panel or keyboard keys are highlighted. Smoothly moving lines
/// are left out, so they never tick. Keys are told apart by their position
/// on the panel rather than by place on screen or what they show, so a panel
/// that moves aside, or a key that relabels itself when chosen, such as
/// Faster or Shift, stays quiet. The panel's name and number of tiles tell
/// panels apart, so another panel opening on its first key ticks.
#[derive(Debug, Default, Clone, PartialEq)]
struct Highlight {
    fills: Vec<Rect>,
    panel: (String, usize),
    keys: Vec<usize>,
}
impl Highlight {
    fn of(frame: &Frame) -> Self {
        let title = frame
            .tiles
            .iter()
            .find(|tile| {
                tile.style
                    .is_some_and(|style| style.role == TileRole::Title)
            })
            .map(|tile| tile.text.clone())
            .unwrap_or_default();
        Self {
            fills: frame.fills.clone(),
            panel: (title, frame.tiles.len()),
            keys: frame
                .tiles
                .iter()
                .enumerate()
                .filter(|(_, tile)| tile.selected)
                .map(|(index, _)| index)
                .collect(),
        }
    }
    fn shown(&self) -> bool {
        !self.fills.is_empty() || !self.keys.is_empty()
    }
}

/// Follows the highlight from frame to frame.
#[derive(Default)]
pub struct Follower {
    last: Highlight,
}
impl Follower {
    /// Takes the frame about to be drawn and says whether to tick: only when
    /// a highlight is shown somewhere other than where it was last shown. A
    /// highlight hidden for a moment, as while paused or repeating a key,
    /// returns to the same place without a tick.
    pub fn moved(&mut self, frame: &Frame) -> bool {
        let next = Highlight::of(frame);
        if !next.shown() || next == self.last {
            return false;
        }
        self.last = next;
        true
    }
    /// Forgets the highlight, as when scanning stops, so the next one ticks.
    pub fn clear(&mut self) {
        self.last = Highlight::default();
    }
}

const SAMPLE_RATE: u32 = 44_100;

/// A short, soft click as a 16-bit mono WAV file.
fn tick_wav() -> Vec<u8> {
    let samples = (SAMPLE_RATE as usize * 35) / 1000;
    let mut pcm = Vec::with_capacity(samples * 2);
    for n in 0..samples {
        let t = n as f64 / f64::from(SAMPLE_RATE);
        let envelope = (-t * 160.0).exp();
        let value = (2.0 * std::f64::consts::PI * 1_600.0 * t).sin() * envelope * 0.35;
        pcm.extend_from_slice(&((value * f64::from(i16::MAX)) as i16).to_le_bytes());
    }
    let mut wav = Vec::with_capacity(44 + pcm.len());
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + pcm.len() as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    wav.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
    wav.extend_from_slice(&pcm);
    wav
}

/// Plays the tick without waiting for it, cutting short one still playing.
/// A computer without sound simply stays quiet.
#[cfg(target_os = "windows")]
pub fn play() {
    use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
    // Asynchronous playback reads the sound as it plays, so it must outlive
    // every call.
    static TICK: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    let tick = TICK.get_or_init(tick_wav);
    // SAFETY: with SND_MEMORY the first argument points to a whole WAV file
    // in memory, which the static keeps alive for the life of the process.
    unsafe {
        PlaySoundW(
            tick.as_ptr().cast(),
            std::ptr::null_mut(),
            SND_ASYNC | SND_MEMORY | SND_NODEFAULT,
        );
    }
}

/// Plays the tick without waiting for it, cutting short one still playing.
/// A computer without sound simply stays quiet.
#[cfg(target_os = "macos")]
pub fn play() {
    use objc2::rc::Retained;
    use objc2::AnyThread;
    use objc2_app_kit::NSSound;
    use objc2_foundation::NSData;
    thread_local! {
        static TICK: Option<Retained<NSSound>> =
            NSSound::initWithData(NSSound::alloc(), &NSData::from_vec(tick_wav()));
    }
    TICK.with(|tick| {
        if let Some(tick) = tick {
            tick.stop();
            tick.play();
        }
    });
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub fn play() {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scanning::FrameTile;

    fn rect(x: f64) -> Rect {
        Rect {
            x,
            y: 0.0,
            width: 10.0,
            height: 10.0,
        }
    }
    fn panel(selected: &[usize], x: f64) -> Frame {
        named_panel("Home", &["a", "b", "c", "d"], selected, x)
    }
    /// A panel with its name on a title tile, then `keys`; `selected` counts keys.
    fn named_panel(title: &str, keys: &[&str], selected: &[usize], x: f64) -> Frame {
        let tile = |text: &str, role, index: usize, selected| {
            let mut tile = FrameTile::panel_background(
                rect(x + index as f64 * 20.0),
                1.0,
                Default::default(),
                crate::panel_theme::Appearance::Light,
            );
            tile.text = text.into();
            tile.selected = selected;
            tile.style = Some(crate::scanning::TileStyle {
                icon: None,
                role,
                active: true,
                row_scan: None,
                strip: Default::default(),
            });
            tile
        };
        Frame {
            tiles: std::iter::once(tile(title, TileRole::Title, 0, false))
                .chain(keys.iter().enumerate().map(|(index, key)| {
                    tile(
                        key,
                        TileRole::Character,
                        index + 1,
                        selected.contains(&index),
                    )
                }))
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn ticks_when_the_highlight_moves_and_only_then() {
        let mut follower = Follower::default();
        assert!(follower.moved(&panel(&[0], 0.0)), "the first highlight");
        assert!(!follower.moved(&panel(&[0], 0.0)), "the same frame again");
        assert!(follower.moved(&panel(&[1], 0.0)), "the next key");
        assert!(follower.moved(&panel(&[0, 1, 2, 3], 0.0)), "a whole row");
        // The panel moving aside is not the highlight moving.
        assert!(!follower.moved(&panel(&[0, 1, 2, 3], 300.0)));
        assert!(!follower.moved(&panel(&[], 300.0)), "nothing highlighted");
        // Back where it was, as after a pause or a repeat.
        assert!(!follower.moved(&panel(&[0, 1, 2, 3], 300.0)));
        assert!(!follower.moved(&panel(&[], 300.0)));
        assert!(follower.moved(&panel(&[2], 300.0)), "somewhere new");
        follower.clear();
        assert!(follower.moved(&panel(&[2], 300.0)), "after scanning stops");
    }

    #[test]
    fn another_panel_opening_on_the_same_key_position_ticks() {
        let mut follower = Follower::default();
        assert!(follower.moved(&named_panel("Home", &["a", "b"], &[0], 0.0)));
        assert!(follower.moved(&named_panel("Media", &["a", "b"], &[0], 0.0)));
        assert!(follower.moved(&named_panel("Media", &["a", "b", "c"], &[0], 0.0)));
    }

    #[test]
    fn a_key_relabelling_itself_in_place_stays_quiet() {
        let mut follower = Follower::default();
        assert!(follower.moved(&named_panel("Mouse", &["Faster\n2"], &[0], 0.0)));
        assert!(!follower.moved(&named_panel("Mouse", &["Faster\n3"], &[0], 0.0)));
    }

    #[test]
    fn grid_blocks_tick_but_smooth_lines_do_not() {
        let mut follower = Follower::default();
        let block = |x| Frame {
            fills: vec![rect(x)],
            ..Default::default()
        };
        assert!(follower.moved(&block(0.0)));
        assert!(follower.moved(&block(10.0)));
        let line = |x| Frame {
            strips: vec![rect(x)],
            ..Default::default()
        };
        assert!(!follower.moved(&line(0.0)));
        assert!(!follower.moved(&line(1.0)));
    }

    #[test]
    fn the_tick_is_a_valid_wav_file() {
        let wav = tick_wav();
        assert_eq!(&wav[..4], b"RIFF");
        assert_eq!(&wav[8..16], b"WAVEfmt ");
        let size = u32::from_le_bytes(wav[4..8].try_into().unwrap()) as usize;
        assert_eq!(size + 8, wav.len());
        let data = u32::from_le_bytes(wav[40..44].try_into().unwrap()) as usize;
        assert_eq!(data + 44, wav.len());
        assert!(data > 0 && data.is_multiple_of(2));
    }
}
