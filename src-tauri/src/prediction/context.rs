use unicode_segmentation::UnicodeSegmentation;

/// Characters that end a sentence.
const SENTENCE_ENDS: [char; 8] = ['.', '!', '?', '\n', '\r', '。', '！', '？'];

pub struct Context {
    pub prefix: String,
    /// The current sentence before `prefix`, without a clipped leading
    /// fragment. The model reads nothing earlier.
    pub before: String,
    /// The context is only the clipped fragment of a word, rather than
    /// the true start of the text.
    pub partial: bool,
}
pub fn extract(text: &str, clipped: bool) -> Context {
    let start = sentence_start(text);
    let sentence = &text[start..];
    let clipped = clipped && start == 0;
    let prefix = prefix(sentence, clipped);
    let mut before = &sentence[..sentence.len() - prefix.len()];
    if clipped {
        before = before
            .find(char::is_whitespace)
            .map_or("", |i| &before[i..]);
    }
    Context {
        prefix,
        partial: clipped && before.trim().is_empty(),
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
    fn unicode_boundaries_and_clipped_words() {
        let c = extract("Discard this. I can’t find cafe\u{301}", false);
        assert_eq!(c.prefix, "cafe\u{301}");
        assert_eq!(
            extract("Hi. I would like wa", false).before,
            " I would like "
        );
        assert_eq!(extract("agment whole pa", true).before, " whole ");
        assert_eq!(extract("agment", true).before, "");
        assert!(extract("agment", true).partial);
        assert!(!extract("agment whole pa", true).partial);
        assert!(!extract("wa", false).partial);
        assert_eq!(extract("I think i’", false).prefix, "i’");
        assert_eq!(extract("I can'", false).prefix, "can'");
        assert_eq!(extract("Old context。I need h", false).before, "I need ");
        assert!(!extract("agment. h", true).partial);
        assert_eq!(extract("I can't", false).prefix, "can't");
    }
}
