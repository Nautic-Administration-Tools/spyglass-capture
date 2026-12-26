//! Which of the six languages a text is in, for the result of reading and listening.

/// The language by its small words. Empty when it is not clear.
pub fn language_of(text: &str) -> &'static str {
    const WORDS: [(&str, &[&str]); 6] = [
        (
            "nl",
            &[
                "de", "het", "een", "en", "van", "ik", "niet", "dat", "wij", "zijn", "voor", "met",
                "ook",
            ],
        ),
        (
            "en",
            &[
                "the", "and", "of", "to", "is", "that", "we", "you", "for", "with", "it", "this",
                "are",
            ],
        ),
        (
            "de",
            &[
                "der", "die", "und", "das", "ist", "nicht", "ich", "wir", "ein", "mit", "zu",
                "auch", "den",
            ],
        ),
        (
            "fr",
            &[
                "le", "la", "les", "et", "est", "que", "nous", "des", "une", "pas", "pour", "vous",
                "dans",
            ],
        ),
        (
            "es",
            &[
                "el", "la", "los", "y", "es", "que", "de", "una", "no", "para", "con", "por",
                "está",
            ],
        ),
        (
            "it",
            &[
                "il", "che", "di", "e", "la", "è", "non", "per", "una", "con", "sono", "gli", "del",
            ],
        ),
    ];
    let mut counts = [0usize; WORDS.len()];
    let mut whole = 0;
    for word in text
        .split(|c: char| !c.is_alphabetic())
        .filter(|w| !w.is_empty())
        .take(3_000)
    {
        whole += 1;
        let word = word.to_lowercase();
        for (count, (_, words)) in counts.iter_mut().zip(WORDS) {
            *count += usize::from(words.contains(&word.as_str()));
        }
    }
    let best = (0..WORDS.len()).max_by_key(|i| counts[*i]).unwrap_or(0);
    let second = (0..WORDS.len())
        .filter(|i| *i != best)
        .map(|i| counts[i])
        .max()
        .unwrap_or(0);
    let clear = whole >= 4 && counts[best] * 10 >= whole && counts[best] > second;
    if clear {
        WORDS[best].0
    } else {
        ""
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn six_languages_are_told_apart() {
        for (code, text) in [
            (
                "nl",
                "Wij komen morgen met het schip en dat is niet te laat voor de haven",
            ),
            (
                "en",
                "We will come tomorrow with the ship and that is not too late for the harbour",
            ),
            (
                "de",
                "Wir kommen morgen mit dem Schiff und das ist nicht zu spät für den Hafen",
            ),
            (
                "fr",
                "Nous venons demain avec le bateau et ce n'est pas trop tard pour les autres",
            ),
            (
                "es",
                "Mañana llegamos con el barco y no es tarde para los que esperan en el puerto",
            ),
            (
                "it",
                "Domani arriviamo con la nave e non è troppo tardi per il porto che sono qui",
            ),
            ("", "4711 0815 ABC"),
        ] {
            assert_eq!(language_of(text), code, "{text}");
        }
    }
}
