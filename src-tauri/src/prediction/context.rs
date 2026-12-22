use unicode_segmentation::UnicodeSegmentation;

/// Characters that end a sentence. Keep in step with `SENTENCE_ENDS` in
/// `resources/textslinger/bridge.py`, which gives the n-gram model only the
/// text after the last of them.
const SENTENCE_ENDS: [char; 8] = ['.', '!', '?', '\n', '\r', '。', '！', '？'];

pub struct Context {
    pub prefix: String,
    /// Buffered text before `prefix`, without a clipped leading fragment.
    pub before: String,
    /// Clipping left no complete earlier word, so an empty `before` is not
    /// the true start of the text.
    pub partial: bool,
}
impl Context {
    /// Whether the larger model can suggest a word here: there is text to
    /// read, the word starts after a space, and it holds only characters the
    /// models know. Keep in step with `readable` in
    /// `resources/textslinger/bridge.py`.
    pub fn readable(&self) -> bool {
        !self.partial
            && !self.before.trim().is_empty()
            && self.before.ends_with(char::is_whitespace)
            && self
                .prefix
                .chars()
                .all(|c| c.is_ascii_alphabetic() || c == '\'')
    }
}
/// `before` holds every buffered sentence, not just the current one: a
/// model that reads the whole context uses earlier sentences, and the bridge
/// gives a model that does not only the current sentence.
pub fn extract(text: &str, clipped: bool) -> Context {
    let start = sentence_start(text);
    let prefix = prefix(&text[start..], clipped && start == 0);
    let end = text.len() - prefix.len();
    let mut sentence = &text[start..end];
    let mut before = &text[..end];
    if clipped {
        // Drop the clipped leading fragment of a word: up to the first
        // whitespace, or to just after a sentence end that comes sooner.
        before = before
            .find(|c: char| c.is_whitespace() || SENTENCE_ENDS.contains(&c))
            .map_or("", |i| {
                let c = before[i..].chars().next().unwrap_or(' ');
                &before[i + if c.is_whitespace() { 0 } else { c.len_utf8() }..]
            });
        if start == 0 {
            sentence = before;
        }
    }
    Context {
        prefix,
        partial: clipped && start == 0 && sentence.trim().is_empty(),
        before: before.to_owned(),
    }
}
/// Where the current sentence starts in `text`: just after its last
/// sentence end, or at the start.
fn sentence_start(text: &str) -> usize {
    text.rfind(SENTENCE_ENDS).map_or(0, |i| {
        i + text[i..].chars().next().map_or(0, char::len_utf8)
    })
}
/// The word being typed at the end of `tail`, the current sentence. A
/// clipped tail's first word is only a fragment, never the prefix.
fn prefix(tail: &str, clipped: bool) -> String {
    let mut tokens: Vec<_> = tail.unicode_word_indices().collect();
    if clipped && tokens.first().is_some_and(|(i, _)| *i == 0) {
        tokens.remove(0);
    }
    match tokens.last() {
        Some(&(i, w))
            if i + w.len() == tail.len()
                || (matches!(&tail[i + w.len()..], "'" | "’")
                    && w.chars().last().is_some_and(char::is_alphabetic)) =>
        {
            tail[i..].to_owned()
        }
        _ => String::new(),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_larger_model_needs_text_to_read_and_a_word_that_starts_after_a_space() {
        for (text, clipped, readable) in [
            ("I am going to the ", false, true),
            ("I am going to the de", false, true),
            ("Done. ", false, true),
            ("Done.\n", false, true),
            ("I can'", false, true),
            ("", false, false),
            ("  ", false, false),
            ("de", false, false),
            ("she is well-kn", false, false),
            ("Done.", false, false),
            ("a caf\u{e9}", false, false),
            ("agment", true, false),
        ] {
            assert_eq!(extract(text, clipped).readable(), readable, "{text:?}");
        }
    }
    #[test]
    fn unicode_boundaries_and_clipped_words() {
        let c = extract("Discard this. I can’t find cafe\u{301}", false);
        assert_eq!(c.prefix, "cafe\u{301}");
        assert_eq!(
            extract("Hi. I would like wa", false).before,
            "Hi. I would like "
        );
        assert_eq!(extract("agment whole pa", true).before, " whole ");
        assert_eq!(extract("agment", true).before, "");
        assert!(extract("agment", true).partial);
        assert!(!extract("agment whole pa", true).partial);
        assert!(!extract("wa", false).partial);
        assert_eq!(extract("I think i’", false).prefix, "i’");
        assert_eq!(extract("I can'", false).prefix, "can'");
        assert_eq!(
            extract("Old context。I need h", false).before,
            "Old context。I need "
        );
        assert!(!extract("agment. h", true).partial);
        assert_eq!(extract("I can't", false).prefix, "can't");
    }
    #[test]
    fn a_clipped_fragment_ends_at_a_sentence_end_that_comes_before_any_space() {
        // The sentence after the fragment keeps its first word.
        let c = extract("agment.Next words h", true);
        assert_eq!(c.before, "Next words ");
        assert_eq!(c.prefix, "h");
        assert!(!c.partial);
        assert_eq!(extract("agment。次 h", true).before, "次 ");
        // A space that comes first still ends the fragment there.
        assert_eq!(extract("agment more.Next h", true).before, " more.Next ");
    }
}
