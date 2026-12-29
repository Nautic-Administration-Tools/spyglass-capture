//! What people see of the version.
use std::sync::LazyLock;

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// For example "Beta 0.6.0", or only "1.0.0" for a finished version.
pub fn label() -> &'static str {
    static LABEL: LazyLock<String> = LazyLock::new(|| written(VERSION));
    &LABEL
}

/// The version without its stage, as in the changelog.
pub fn number() -> &'static str {
    VERSION.split('-').next().unwrap_or(VERSION)
}

fn written(version: &str) -> String {
    match version.split_once('-') {
        Some((number, stage)) => {
            let (first, rest) = stage.split_at(stage.len().min(1));
            format!("{}{rest} {number}", first.to_uppercase())
        }
        None => version.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stage_comes_first() {
        assert_eq!(written("0.6.0-beta"), "Beta 0.6.0");
        assert_eq!(written("1.0.0"), "1.0.0");
        assert!(label().contains(number()) && !number().contains('-'));
    }
}
