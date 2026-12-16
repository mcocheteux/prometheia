use crate::{Creator, Result};
use std::collections::{BTreeMap, BTreeSet};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

pub(super) fn author_labels(
    authors: &[String],
    creators_json: &str,
) -> Result<BTreeMap<String, String>> {
    let literal_names: BTreeSet<_> = if authors.iter().any(|name| name.contains(',')) {
        serde_json::from_str::<Vec<Creator>>(creators_json)?
            .into_iter()
            .filter(|person| person.literal)
            .map(|person| collapse_spaces(&format!("{} {}", person.given, person.family)))
            .collect()
    } else {
        BTreeSet::new()
    };

    Ok(authors
        .iter()
        .map(|name| collapse_spaces(name))
        .filter(|name| !name.is_empty())
        .map(|display| {
            let reordered = (!literal_names.contains(&display))
                .then(|| given_name_first(&display))
                .flatten();
            let key = fold_accents(reordered.as_deref().unwrap_or(&display));
            (key, display)
        })
        .collect())
}

/// Accept a surname-first or a previously returned name as well as a canonical key.
pub(super) fn author_search_keys(name: &str) -> Vec<String> {
    let name = collapse_spaces(name);
    let mut keys = vec![fold_accents(&name)];
    if let Some(reordered) = given_name_first(&name) {
        keys.push(fold_accents(&reordered));
    }
    keys
}

fn collapse_spaces(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn given_name_first(name: &str) -> Option<String> {
    let (family, given) = name.split_once(',')?;
    let family = family.trim();
    let given = given.trim();
    let suffix = given.trim_end_matches('.').to_ascii_lowercase();
    if family.is_empty()
        || given.is_empty()
        || given.contains(',')
        || matches!(suffix.as_str(), "jr" | "sr" | "ii" | "iii" | "iv" | "v")
    {
        return None;
    }
    Some(format!("{given} {family}"))
}

fn fold_accents(name: &str) -> String {
    if name.is_ascii() {
        return name.to_ascii_lowercase();
    }
    let lower = name.to_lowercase();
    let mut ascii_latin_base = false;
    lower
        .nfd()
        .filter(|&ch| {
            // Decomposable Latin accents can be omitted. Marks on other scripts
            // remain part of the name, including non-Latin vowel signs.
            if is_combining_mark(ch) {
                !ascii_latin_base
            } else {
                ascii_latin_base = ch.is_ascii_alphabetic();
                true
            }
        })
        .nfc()
        .collect()
}
