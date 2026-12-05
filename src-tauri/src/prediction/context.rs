use unicode_segmentation::UnicodeSegmentation;

pub struct Context {
    pub prefix: String,
    /// Buffered text before `prefix`, without a clipped leading fragment.
    pub before: String,
    /// Clipping left no complete earlier word, so an empty `before` is not
    /// the true start of the text.
    pub partial: bool,
}
/// `before` holds every buffered sentence, not just the current one: a
/// model that reads the whole context uses earlier sentences, and the bridge
/// gives a model that does not only the current sentence.
pub fn extract(text: &str, clipped: bool) -> Context {
    let context = extract_words(text, clipped);
    let boundary = text.rfind(['.', '!', '?', '\n', '\r', '。', '！', '？']);
    let start = boundary.map_or(0, |i| i + text[i..].chars().next().unwrap().len_utf8());
    let end = text.len() - context.prefix.len();
    let mut sentence = &text[start..end];
    let mut before = &text[..end];
    if clipped {
        // Drop the clipped leading fragment of a word.
        before = before
            .find(char::is_whitespace)
            .map_or("", |i| &before[i..]);
        if start == 0 {
            sentence = before;
        }
    }
    Context {
        partial: clipped && start == 0 && sentence.trim().is_empty(),
        before: before.to_owned(),
        ..context
    }
}
fn extract_words(text: &str, clipped: bool) -> Context {
    let boundary = text.rfind(['.', '!', '?', '\n', '\r', '。', '！', '？']);
    let start = boundary.map_or(0, |i| i + text[i..].chars().next().unwrap().len_utf8());
    let tail = &text[start..];
    let mut tokens: Vec<_> = tail.unicode_word_indices().collect();
    if clipped && start == 0 && tokens.first().is_some_and(|(i, _)| *i == 0) {
        tokens.remove(0);
    }
    let prefix = if tokens.last().is_some_and(|(i, w)| {
        i + w.len() == tail.len()
            || (matches!(&tail[i + w.len()..], "'" | "’")
                && w.chars().last().is_some_and(char::is_alphabetic))
    }) {
        let (i, _) = tokens.pop().unwrap();
        tail[i..].to_owned()
    } else {
        String::new()
    };
    Context {
        prefix,
        before: String::new(),
        partial: false,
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
}
