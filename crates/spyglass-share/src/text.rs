//! Small checks for text that comes from outside.
use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};

/// Everything except the characters that never have a meaning in an address.
const COMPONENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

pub(crate) fn percent(value: &str) -> String {
    utf8_percent_encode(value, COMPONENT).to_string()
}

/// Invisible or direction-changing characters can make a text look like another one.
pub(crate) fn is_deceptive(c: char) -> bool {
    c.is_control()
        || matches!(c,
            '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{FEFF}'
            // Soft hyphen, joiner, Arabic, Hangul and Mongolian marks, and an empty Braille cell.
            | '\u{AD}' | '\u{34F}' | '\u{61C}' | '\u{115F}' | '\u{1160}' | '\u{17B4}' | '\u{17B5}'
            | '\u{180B}'..='\u{180F}' | '\u{2800}' | '\u{3164}' | '\u{FFA0}'
            // Variation selectors, except the one that asks for a coloured emoji.
            | '\u{FE00}'..='\u{FE0E}' | '\u{E0000}'..='\u{E0FFF}'
            // Without a meaning that every computer shares.
            | '\u{FFF0}'..='\u{FFFB}' | '\u{E000}'..='\u{F8FF}' | '\u{F0000}'..='\u{10FFFF}')
}

/// Many accents on one letter can cover the lines above and below.
pub(crate) fn is_stacked(text: &str) -> bool {
    let mut marks = 0;
    text.chars().any(|c| {
        let mark = matches!(c, '\u{300}'..='\u{36F}' | '\u{1AB0}'..='\u{1AFF}'
            | '\u{1DC0}'..='\u{1DFF}' | '\u{20D0}'..='\u{20FF}' | '\u{FE20}'..='\u{FE2F}');
        marks = if mark { marks + 1 } else { 0 };
        marks > 3
    })
}

/// Text of an author inside quotation marks of our own.
pub(crate) fn quoted(text: &str) -> String {
    let text = text.replace(['"', '\u{201C}', '\u{201D}', '\u{201E}', '\u{201F}'], "'");
    format!("\"{text}\"")
}

/// The end of a long server name, because the end tells whose server it is.
pub(crate) fn short_host(host: &str) -> String {
    match host.len().checked_sub(60).filter(|_| host.len() > 63) {
        Some(start) if host.is_char_boundary(start) => format!("...{}", &host[start..]),
        _ => host.into(),
    }
}

/// Text from a server, made safe to show in one line.
pub(crate) fn one_line(value: &str, limit: usize) -> String {
    let clean: String = value
        .chars()
        .map(|c| if is_deceptive(c) { ' ' } else { c })
        .take(limit * 4)
        .collect();
    let mut line = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() > limit {
        line = line.chars().take(limit).collect::<String>() + "...";
    }
    line
}

const RESERVED: &[&str] = &["con", "prn", "aux", "nul", "conin$", "conout$"];

/// Windows gives these names a special meaning, whatever follows the first dot.
pub(crate) fn is_reserved_name(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_lowercase();
    let port = stem
        .strip_prefix("com")
        .or_else(|| stem.strip_prefix("lpt"));
    RESERVED.contains(&stem.as_str())
        || port.is_some_and(|n| {
            n.chars().count() == 1 && n.chars().all(|c| "0123456789¹²³".contains(c))
        })
}

/// The last part of a file name, without characters that a file system or server could misread.
pub(crate) fn safe_file_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or("");
    let clean: String = last
        .chars()
        .map(|c| {
            if is_deceptive(c) || r#"<>:"|?*"#.contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let clean = clean.trim().trim_end_matches(['.', ' ']);
    if clean.is_empty() {
        return "capture".into();
    }
    let (stem, extension) = match clean.rfind('.') {
        Some(at) if at > 0 && clean.len() - at <= 16 => clean.split_at(at),
        _ => (clean, ""),
    };
    let mut stem = stem.to_string();
    // 255 bytes is the usual limit; this leaves room for a number.
    while stem.len() + extension.len() > 200 {
        stem.pop();
    }
    let name = stem + extension;
    if is_reserved_name(&name) {
        format!("_{name}")
    } else {
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_lose_paths_and_special_characters() {
        assert_eq!(safe_file_name("../../a\\b/shot.png"), "shot.png");
        assert_eq!(safe_file_name("a:b\"\r\n.png"), "a_b___.png");
        assert_eq!(safe_file_name(".."), "capture");
        assert_eq!(safe_file_name("con.png"), "_con.png");
        assert_eq!(safe_file_name("COM1"), "_COM1");
        assert_eq!(safe_file_name("company.png"), "company.png");
        assert!(safe_file_name(&("é".repeat(400) + ".png")).ends_with(".png"));
    }

    #[test]
    fn server_text_is_one_short_line() {
        assert_eq!(one_line("a\r\n\tb\u{202e}c", 20), "a b c");
        assert_eq!(one_line("abcdef", 3), "abc...");
    }
}
