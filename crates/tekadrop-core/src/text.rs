//! Small text rules shared by the inbox, clipboard and history.

use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};

/// Lower case without accents: "Été" and "ete" find each other.
pub fn fold(text: &str) -> String {
    text.nfd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .collect()
}

/// Turns what a person typed into a safe `LIKE` pattern (escape character `\`).
pub(crate) fn like_pattern(query: &str) -> String {
    let mut pattern = String::from("%");
    for c in fold(query.trim()).chars() {
        if matches!(c, '%' | '_' | '\\') {
            pattern.push('\\');
        }
        pattern.push(c);
    }
    pattern.push('%');
    pattern
}

/// True when the whole text is one web address. Only http and https count, so
/// nothing else can ever be handed to the browser.
pub fn is_web_link(text: &str) -> bool {
    let text = text.trim();
    let lower = text.to_ascii_lowercase();
    let Some(rest) = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))
    else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    !host.is_empty() && !text.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// Device names and tags: one line, no control or direction-changing
/// characters, trimmed.
pub fn clean_label(text: &str, max_chars: usize) -> String {
    let cleaned: String = text
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| !c.is_control() && !matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}'))
        .collect();
    let words: Vec<&str> = cleaned.split(' ').filter(|w| !w.is_empty()).collect();
    words
        .join(" ")
        .chars()
        .take(max_chars)
        .collect::<String>()
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folding_ignores_case_and_accents() {
        assert_eq!(fold("Été à Çatal"), "ete a catal");
    }

    #[test]
    fn like_pattern_escapes_wildcards() {
        assert_eq!(like_pattern(" 50%_\\ "), "%50\\%\\_\\\\%");
    }

    #[test]
    fn only_single_web_addresses_are_links() {
        for ok in [
            "https://example.com",
            " HTTP://Example.com/a?b#c ",
            "http://localhost:3000",
        ] {
            assert!(is_web_link(ok), "{ok}");
        }
        for bad in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "https://",
            "https:///path",
            "see https://example.com",
            "https://example.com and more",
            "ms-settings:display",
        ] {
            assert!(!is_web_link(bad), "{bad}");
        }
    }

    #[test]
    fn labels_lose_hidden_characters() {
        assert_eq!(clean_label("  My\u{202e}\n PC\u{0}  ", 40), "My PC");
        assert_eq!(clean_label("abcdef", 3), "abc");
    }
}
