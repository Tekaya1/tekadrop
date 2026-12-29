//! Text that should not travel by accident.
//!
//! Password managers mark what they copy, and the shell honours those marks.
//! This module is the second line: shapes that are almost certainly secret.
//! It cannot recognize an ordinary password; nothing can.

const TOKENS: [&str; 14] = [
    "ghp_",
    "gho_",
    "ghs_",
    "github_pat_",
    "glpat-",
    "sk-",
    "sk_live_",
    "rk_live_",
    "xoxb-",
    "xoxp-",
    "AKIA",
    "AIza",
    "otpauth://",
    "tekadrop://pair/",
];

pub fn looks_secret(text: &str) -> bool {
    let text = text.trim();
    if text.contains("-----BEGIN") && text.contains("PRIVATE KEY") {
        return true;
    }
    let one_word = !text.chars().any(char::is_whitespace);
    (one_word && text.len() >= 16 && TOKENS.iter().any(|t| text.starts_with(t)))
        || (one_word && is_jwt(text))
        || is_card_number(text)
}

fn is_jwt(text: &str) -> bool {
    let parts: Vec<&str> = text.split('.').collect();
    parts.len() == 3
        && parts[0].starts_with("eyJ")
        && parts[1].starts_with("eyJ")
        && parts[2].len() > 10
}

/// 13 to 19 digits, spaces or dashes between them, with a valid check digit.
fn is_card_number(text: &str) -> bool {
    if !text
        .chars()
        .all(|c| c.is_ascii_digit() || c == ' ' || c == '-')
    {
        return false;
    }
    let digits: Vec<u32> = text.chars().filter_map(|c| c.to_digit(10)).collect();
    if !(13..=19).contains(&digits.len()) || !(2..=6).contains(&digits[0]) {
        return false;
    }
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(i, d)| {
            if i % 2 == 0 {
                *d
            } else if *d > 4 {
                d * 2 - 9
            } else {
                d * 2
            }
        })
        .sum();
    sum.is_multiple_of(10)
}

#[cfg(test)]
mod tests {
    use super::looks_secret;

    #[test]
    fn typical_secrets_are_recognized() {
        for secret in [
            "4111 1111 1111 1111",
            "5500-0000-0000-0004",
            "ghp_abcdefghijklmnopqrstuvwxyz0123456789",
            "-----BEGIN OPENSSH PRIVATE KEY-----\nabc\n-----END OPENSSH PRIVATE KEY-----",
            "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.c2lnbmF0dXJlLXBhcnQ",
            "otpauth://totp/x?secret=ABC",
            "tekadrop://pair/1/abc/def/192.168.1.2:47823",
        ] {
            assert!(looks_secret(secret), "{secret}");
        }
    }

    #[test]
    fn everyday_text_passes() {
        for text in [
            "Hello",
            "+216 71 123 456",
            "4111 1111 1111 1112",
            "sk-learn is a library",
            "1234567890123",
            "https://example.com/a.b.c",
            "TN59 1000 6035 1835 9847 8831",
        ] {
            assert!(!looks_secret(text), "{text}");
        }
    }
}
