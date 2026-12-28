//! What the assistant says in other languages.
//!
//! It is apart from `lang/`, which changes with every version of Smooth: this way neither gets in the way of the other. A
//! language that is not in here shows these texts in English.
use std::collections::HashMap;
use std::sync::OnceLock;

type Texts = HashMap<&'static str, HashMap<&'static str, &'static str>>;

/// `[code]`, then a line `English = translation` for each text.
fn all() -> &'static Texts {
    static ALL: OnceLock<Texts> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut all = Texts::new();
        let mut code = "";
        for l in include_str!("gemini.txt").lines() {
            if let Some(c) = l.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                code = c;
            } else if let Some((en, t)) = l.split_once(" = ") {
                all.entry(code).or_default().insert(en, t);
            }
        }
        all
    })
}
pub fn text(code: &str, en: &str) -> Option<&'static str> {
    all().get(code)?.get(en).copied()
}
/// Whether every language in here has this text.
pub fn known(en: &str) -> bool {
    all().values().all(|t| t.contains_key(en))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_language_has_the_same_texts() {
        assert!(all().len() >= 15);
        let first = &all()["de"];
        for (code, t) in all() {
            assert!(crate::i18n::find(code).is_some(), "{code}");
            assert_eq!(t.len(), first.len(), "{code}");
            assert!(t.keys().all(|k| first.contains_key(k)) && t.values().all(|v| !v.trim().is_empty()), "{code}");
        }
        assert_eq!(include_str!("gemini.txt").lines().count(), all().len() * (first.len() + 1), "a text is there twice, or a line is not one");
    }
}
