//! File names from patterns such as `%y-%mo-%d %h.%mi.%s %pn`.
use std::{
    collections::hash_map::RandomState,
    hash::{BuildHasher, Hasher},
    path::PathBuf,
};

pub const DEFAULT_PATTERN: &str = "%y-%mo-%d %h.%mi.%s %pn";
pub const DEFAULT_SUBFOLDER: &str = "%y-%mo";

/// Token and meaning, for the help beside the setting. `%i`, `%rn` accept a length: `%i{4}`.
pub const TOKENS: &[(&str, &str)] = &[
    ("%y", "Year"),
    ("%mo", "Month"),
    ("%d", "Day"),
    ("%h", "Hour"),
    ("%mi", "Minute"),
    ("%s", "Second"),
    ("%ms", "Millisecond"),
    ("%pn", "App name"),
    ("%t", "Window title"),
    ("%width", "Picture width"),
    ("%height", "Picture height"),
    ("%i", "Counter"),
    ("%rn", "Random digit"),
];

/// Windows allows 255 UTF-16 units and Linux 255 bytes. This leaves room for a number, an
/// extension and the folder within the 260 characters that older Windows programs accept.
const MAX_BYTES: usize = 180;
const MAX_CHARS: usize = 120;
/// A long window title must not push the rest of the name out.
const MAX_VALUE_CHARS: usize = 60;
const MAX_REPEAT: usize = 32;

/// A local date and time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stamp {
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    pub millisecond: u16,
}

impl Stamp {
    /// `offset_minutes` is the local time zone's distance from UTC, for example 60 in winter in
    /// Amsterdam. The caller supplies it, because finding it takes an operating-system call.
    pub fn from_unix_ms(unix_ms: i64, offset_minutes: i32) -> Self {
        const DAY: i64 = 86_400_000;
        let local = unix_ms.saturating_add(i64::from(offset_minutes) * 60_000);
        let (days, ms) = (local.div_euclid(DAY), local.rem_euclid(DAY));
        // Counts years from 1 March, so the leap day comes last. A 400-year cycle has 146,097 days.
        let shifted = days + 719_468;
        let (cycle, day) = (shifted.div_euclid(146_097), shifted.rem_euclid(146_097));
        let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
        let day_of_year = day - (365 * year + year / 4 - year / 100);
        let march_month = (5 * day_of_year + 2) / 153;
        let month = if march_month < 10 {
            march_month + 3
        } else {
            march_month - 9
        };
        Self {
            year: (year + cycle * 400 + i64::from(month <= 2)) as i32,
            month: month as u8,
            day: (day_of_year - (153 * march_month + 2) / 5 + 1) as u8,
            hour: (ms / 3_600_000) as u8,
            minute: (ms / 60_000 % 60) as u8,
            second: (ms / 1_000 % 60) as u8,
            millisecond: (ms % 1_000) as u16,
        }
    }
}

/// What is known about the capture.
#[derive(Clone, Debug, Default)]
pub struct NameContext {
    pub time: Stamp,
    pub window_title: String,
    pub app: String,
    pub width: u32,
    pub height: u32,
    pub counter: u64,
}

/// A file name without extension that is safe on Windows, Linux and macOS. Unknown tokens stay
/// as they are. Pass the result to `Library::save_original`, which adds a number when it is taken.
pub fn file_stem(pattern: &str, context: &NameContext) -> String {
    safe_name(&expand(pattern, context))
}

/// Whether a pattern needs `NameContext::counter`.
pub fn uses_counter(pattern: &str) -> bool {
    pattern.contains("%i")
}

/// A relative folder. `/` and `\` in the pattern separate folders; in a window title they do not.
/// The result never leaves the capture folder.
pub fn subfolder(pattern: &str, context: &NameContext) -> PathBuf {
    pattern
        .split(['/', '\\'])
        .map(|part| clean(&expand(part, context)))
        .filter(|part| !part.is_empty())
        .collect()
}

/// Makes any text usable as a file name without extension.
pub fn safe_name(text: &str) -> String {
    let name = clean(text);
    if name.is_empty() {
        "Capture".into()
    } else {
        name
    }
}

fn expand(pattern: &str, context: &NameContext) -> String {
    let mut out = String::new();
    let mut rest = pattern;
    while let Some(at) = rest.find('%') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        // The longest match wins, so `%mi` is not `%m`, and `%height` is not `%h`.
        let token = TOKENS
            .iter()
            .map(|(token, _)| *token)
            .filter(|token| rest.starts_with(token))
            .max_by_key(|token| token.len());
        let Some(token) = token else {
            out.push('%');
            rest = &rest[1..];
            continue;
        };
        rest = &rest[token.len()..];
        let mut length = 1;
        if matches!(token, "%i" | "%rn") {
            if let Some((n, after)) = read_length(rest) {
                (length, rest) = (n, after);
            }
        }
        out.push_str(&value(token, length, context));
    }
    out + rest
}

fn read_length(text: &str) -> Option<(usize, &str)> {
    let (number, after) = text.strip_prefix('{')?.split_once('}')?;
    Some((number.parse::<usize>().ok()?.clamp(1, MAX_REPEAT), after))
}

fn value(token: &str, length: usize, context: &NameContext) -> String {
    let t = &context.time;
    let short = |text: &str| {
        clean(text)
            .chars()
            .take(MAX_VALUE_CHARS)
            .collect::<String>()
    };
    match token {
        "%y" => format!("{:04}", t.year),
        "%mo" => format!("{:02}", t.month),
        "%d" => format!("{:02}", t.day),
        "%h" => format!("{:02}", t.hour),
        "%mi" => format!("{:02}", t.minute),
        "%s" => format!("{:02}", t.second),
        "%ms" => format!("{:03}", t.millisecond),
        "%pn" => short(&context.app),
        "%t" => short(&context.window_title),
        "%width" => context.width.to_string(),
        "%height" => context.height.to_string(),
        "%i" => format!("{:0length$}", context.counter),
        "%rn" => (0..length).map(|_| random_digit()).collect(),
        _ => unreachable!("every entry of TOKENS has a value"),
    }
}

/// For telling files apart, not for secrets.
fn random_digit() -> char {
    // The standard library seeds each `RandomState` differently.
    let n = RandomState::new().build_hasher().finish();
    char::from(b'0' + (n % 10) as u8)
}

fn clean(text: &str) -> String {
    let mut name = String::new();
    for c in text.chars() {
        let c = match c {
            // Invisible direction marks can make a name look like another one.
            '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2069}'
            | '\u{FEFF}' => continue,
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_whitespace() || c.is_control() => ' ',
            c => c,
        };
        if c == ' ' && name.ends_with(' ') {
            continue;
        }
        name.push(c);
    }
    // A leading dot hides the file on Linux and macOS. Windows drops trailing dots and spaces.
    let edge = |c: char| c == ' ' || c == '.';
    let mut name = name.trim_matches(edge).to_owned();
    if is_reserved(&name) {
        name.insert(0, '_');
    }
    let mut end = name
        .char_indices()
        .nth(MAX_CHARS)
        .map_or(name.len(), |(i, _)| i);
    end = end.min(MAX_BYTES);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    name.truncate(end);
    name.truncate(name.trim_end_matches(edge).len());
    name
}

/// Windows keeps these names for devices, also when an extension follows.
fn is_reserved(name: &str) -> bool {
    let base = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_uppercase();
    if matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return true;
    }
    let Some(port) = base
        .strip_prefix("COM")
        .or_else(|| base.strip_prefix("LPT"))
    else {
        return false;
    };
    let mut digits = port.chars();
    matches!(
        (digits.next(), digits.next()),
        (Some('0'..='9' | '¹' | '²' | '³'), None)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context() -> NameContext {
        NameContext {
            time: Stamp {
                year: 2031,
                month: 2,
                day: 3,
                hour: 4,
                minute: 5,
                second: 6,
                millisecond: 7,
            },
            window_title: "Invoice 12: draft/final".into(),
            app: "Ledger".into(),
            width: 640,
            height: 480,
            counter: 42,
        }
    }

    #[test]
    fn every_token_is_replaced() {
        let all = "%y|%mo|%d|%h|%mi|%s|%ms|%pn|%t|%width|%height|%i".replace('|', ",");
        assert_eq!(
            file_stem(&all, &context()),
            "2031,02,03,04,05,06,007,Ledger,Invoice 12_ draft_final,640,480,42"
        );
        assert_eq!(file_stem("%i{5}", &context()), "00042");
        let random = file_stem("%rn{12}", &context());
        assert!(random.len() == 12 && random.bytes().all(|b| b.is_ascii_digit()));
        for (token, _) in TOKENS {
            assert!(!file_stem(token, &context()).contains('%'), "{token}");
        }
        assert_eq!(
            file_stem(DEFAULT_PATTERN, &context()),
            "2031-02-03 04.05.06 Ledger"
        );
    }

    #[test]
    fn odd_patterns_are_kept_as_text() {
        assert_eq!(file_stem("100% %q %i{x} %", &context()), "100% %q 42{x} %");
        assert_eq!(file_stem("%i{99999999999}", &context()).len(), MAX_REPEAT);
        assert_eq!(file_stem("%i{4", &context()), "42{4");
    }

    #[test]
    fn a_token_inside_a_title_is_not_expanded() {
        let c = NameContext {
            window_title: "%y %pn".into(),
            ..context()
        };
        assert_eq!(file_stem("%t", &c), "%y %pn");
    }

    #[test]
    fn unsafe_names_become_safe() {
        for (input, expected) in [
            ("CON", "_CON"),
            ("nul.txt", "_nul.txt"),
            ("com1 .x", "_com1 .x"),
            ("LPT²", "_LPT²"),
            ("COM10", "COM10"),
            ("Console", "Console"),
            ("report. . .", "report"),
            ("...hidden", "hidden"),
            ("a\r\n\tb\0c", "a b c"),
            ("a<>:\"/\\|?*b", "a_________b"),
            ("photo\u{202E}gnp.exe", "photognp.exe"),
            ("  ", "Capture"),
            ("..", "Capture"),
        ] {
            assert_eq!(safe_name(input), expected, "{input:?}");
        }
    }

    #[test]
    fn long_names_are_cut_between_characters() {
        for text in [
            "x".repeat(500),
            "é".repeat(500),
            "漢".repeat(500),
            "🦀".repeat(500),
        ] {
            let name = safe_name(&text);
            assert!(name.len() <= MAX_BYTES && name.chars().count() <= MAX_CHARS);
            assert!(name.len() > 100);
        }
        let c = NameContext {
            window_title: "long ".repeat(100),
            ..context()
        };
        assert!(file_stem("%t %h.%mi", &c).ends_with(" 04.05"));
        // The cut must not leave a trailing dot.
        assert!(!safe_name(&format!("{}.abc", "x".repeat(MAX_CHARS - 1))).ends_with('.'));
    }

    #[test]
    fn subfolders_stay_inside_the_capture_folder() {
        let c = NameContext {
            window_title: "../../secret".into(),
            ..context()
        };
        let expected: PathBuf = ["2031-02", "Ledger"].iter().collect();
        assert_eq!(subfolder("%y-%mo/%pn", &c), expected);
        assert_eq!(subfolder(r"..\/../%y-%mo\%pn/", &c), expected);
        assert_eq!(subfolder("%t", &c).components().count(), 1);
        assert_eq!(
            subfolder("C:/x", &c),
            ["C_", "x"].iter().collect::<PathBuf>()
        );
        assert_eq!(subfolder("", &c), PathBuf::new());
    }

    #[test]
    fn unix_time_becomes_a_local_date() {
        let date = |ms, offset| {
            let s = Stamp::from_unix_ms(ms, offset);
            (
                s.year,
                s.month,
                s.day,
                s.hour,
                s.minute,
                s.second,
                s.millisecond,
            )
        };
        assert_eq!(date(0, 0), (1970, 1, 1, 0, 0, 0, 0));
        assert_eq!(date(-1, 0), (1969, 12, 31, 23, 59, 59, 999));
        assert_eq!(date(951_782_400_000, 0), (2000, 2, 29, 0, 0, 0, 0));
        assert_eq!(date(951_868_800_000, -1), (2000, 2, 29, 23, 59, 0, 0));
        assert_eq!(date(1_767_225_599_123, 60), (2026, 1, 1, 0, 59, 59, 123));
        assert_eq!(date(4_107_542_400_000, 0), (2100, 3, 1, 0, 0, 0, 0));
    }
}
