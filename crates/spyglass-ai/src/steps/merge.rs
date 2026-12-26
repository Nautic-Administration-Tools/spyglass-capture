//! A new reading and an earlier one. What the user corrected always wins, and the rest is renewed.
use super::New;
use spyglass_core::ai::{Reading, Shown, Want};

pub fn take(result: &mut Reading, new: &New) {
    let old = result.found.clone();
    let mut found = old.clone();
    let wants = |want| new.wants.contains(&want);
    if wants(Want::Text) {
        found.pages.clone_from(&new.shown.pages);
    }
    if wants(Want::Transcript) {
        found.segments.clone_from(&new.shown.segments);
    }
    if !new.shown.language.is_empty() {
        found.language.clone_from(&new.shown.language);
    }
    if wants(Want::Describe) {
        let from = new.shown.clone();
        (found.title, found.category, found.application) =
            (from.title, from.category, from.application);
        (found.description, found.tags) = (from.description, from.tags);
    }
    if new.has_fields {
        found.fields.clone_from(&new.shown.fields);
    }
    if let Some(mine) = &mut result.corrected {
        renew(mine, &old, &found);
    }
    if found != old {
        result.reviewed = false;
    }
    // Remarks belong to the parts that were read now. Those of other parts are in the pages.
    result.checks.clone_from(&new.checks);
    for engine in &new.made.engines {
        if !result.made.engines.contains(engine) {
            result.made.engines.push(engine.clone());
        }
    }
    result.found = found;
}

/// Everything that the user left as it was follows the machine.
fn renew(mine: &mut Shown, old: &Shown, found: &Shown) {
    fn one<T: Clone + PartialEq>(mine: &mut T, old: &T, found: &T) {
        if mine == old {
            mine.clone_from(found);
        }
    }
    one(&mut mine.title, &old.title, &found.title);
    one(&mut mine.category, &old.category, &found.category);
    one(&mut mine.application, &old.application, &found.application);
    one(&mut mine.description, &old.description, &found.description);
    one(&mut mine.tags, &old.tags, &found.tags);
    one(&mut mine.language, &old.language, &found.language);
    one(&mut mine.pages, &old.pages, &found.pages);
    one(&mut mine.segments, &old.segments, &found.segments);
    one(&mut mine.fields, &old.fields, &found.fields);
}

#[cfg(test)]
mod tests {
    use super::*;
    use spyglass_core::ai::Page;

    #[test]
    fn corrections_stay_and_the_rest_is_renewed() {
        let mut result = Reading {
            reviewed: true,
            ..Default::default()
        };
        result.found.title = "Old".into();
        result.found.tags = vec!["a".into()];
        let mut mine = result.found.clone();
        mine.tags = vec!["mine".into()];
        result.corrected = Some(mine);
        let mut new = New {
            wants: vec![Want::Describe, Want::Text],
            ..Default::default()
        };
        new.shown.title = "New".into();
        new.shown.tags = vec!["b".into()];
        new.shown.pages = vec![Page {
            number: 1,
            ..Default::default()
        }];
        take(&mut result, &new);
        let shown = result.shown();
        assert_eq!(
            (shown.title.as_str(), &shown.tags[0][..], shown.pages.len()),
            ("New", "mine", 1)
        );
        assert_eq!(result.found.tags, ["b"]);
        assert!(!result.reviewed);
        // The same again changes nothing, so a review stays.
        result.reviewed = true;
        take(&mut result, &new);
        assert!(result.reviewed);
    }
}
