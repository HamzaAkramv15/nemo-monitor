//! The monitor's language. The choice of language is the one every Nemo program shares (`nemo_px::i18n`, from the desktop's look settings); the labels here are
//! English, and every other language has a table from the English label (`i18n_ru.rs`, `i18n_pt_br.rs`). A label without a table entry shows in English,
//! and `NEMO_MONITOR_I18N_AUDIT=1` prints the ones that are missing, so a gap is found by running the app, not by a user.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

pub use nemo_px::i18n::{code, pt_br, set};

static AUDIT: AtomicBool = AtomicBool::new(false);
static MISSED: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn ru() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&str, &str>> = OnceLock::new();
    T.get_or_init(|| crate::i18n_ru::TABLE.iter().copied().collect())
}

fn pt() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&str, &str>> = OnceLock::new();
    T.get_or_init(|| crate::i18n_pt_br::TABLE.iter().copied().collect())
}

/// every translated text, so a text that was translated already (by a helper, then again by another) is passed through without being reported as missing
fn outputs() -> &'static std::collections::HashSet<&'static str> {
    static T: OnceLock<std::collections::HashSet<&str>> = OnceLock::new();
    T.get_or_init(|| crate::i18n_ru::TABLE.iter().chain(crate::i18n_pt_br::TABLE.iter()).map(|x| x.1).collect())
}

pub fn audit(on: bool) {
    AUDIT.store(on, Ordering::Relaxed);
}

/// the labels that were asked for and have no translation in the current language
pub fn take_missed() -> Vec<String> {
    MISSED.lock().map(|mut m| std::mem::take(&mut *m)).unwrap_or_default()
}

/// translate an English label into the current language; English (and any language without a table) shows the label itself
pub fn tr(s: &str) -> &str {
    if s.is_empty() {
        return s;
    }
    let table = match code() {
        "ru" | "uk" => Some(ru()),
        _ if pt_br() => Some(pt()),
        _ => None,
    };
    let Some(t) = table else { return s };
    match t.get(s) {
        Some(x) => x,
        None => {
            if AUDIT.load(Ordering::Relaxed) && s.chars().any(|c| c.is_alphabetic()) && !outputs().contains(s) {
                if let Ok(mut m) = MISSED.lock() {
                    if !m.iter().any(|x| x == s) {
                        m.push(s.to_string());
                    }
                }
            }
            s
        }
    }
}

/// "about 7.3 GB" → "около 7,3 GB": the leading word is translated, the number is left as it is
pub fn tr_about(s: &str) -> String {
    match s.strip_prefix("about ") {
        Some(rest) => format!("{} {}", tr("about"), rest),
        None => s.to_string(),
    }
}

/// like `tr`, for a sentence that starts with a number ("17 crash report(s) this week."): the template with the number taken out is what is in the table
pub fn tn(s: &str) -> String {
    let t = tr(s);
    if t != s {
        return t.to_string();
    }
    let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
    if !digits.is_empty() && s[digits.len()..].starts_with(' ') {
        let template = format!("{{}}{}", &s[digits.len()..]);
        let out = tr(&template);
        if out != template {
            return out.replacen("{}", &digits, 1);
        }
    }
    s.to_string()
}

/// translate the English template, then put the values in: `trf("{} of {} in use", &[a, b])`
pub fn trf(template: &str, args: &[&str]) -> String {
    let mut out = String::new();
    let mut it = args.iter();
    let mut rest = tr(template);
    while let Some(i) = rest.find("{}") {
        out.push_str(&rest[..i]);
        out.push_str(it.next().copied().unwrap_or(""));
        rest = &rest[i + 2..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates_get_their_values() {
        assert_eq!(trf("{} of {} in use", &["3 GB", "8 GB"]), "3 GB of 8 GB in use");
        assert_eq!(trf("no values", &[]), "no values");
    }

    #[test]
    fn every_table_entry_has_a_translation_and_no_key_repeats() {
        for (name, t) in [("ru", crate::i18n_ru::TABLE), ("pt-br", crate::i18n_pt_br::TABLE)] {
            let mut seen = std::collections::HashSet::new();
            for (k, v) in t {
                assert!(!v.is_empty(), "{name}: empty translation for {k:?}");
                assert!(seen.insert(*k), "{name}: duplicate key {k:?}");
            }
        }
    }

    #[test]
    fn both_languages_cover_the_same_labels() {
        let r: std::collections::HashSet<&str> = crate::i18n_ru::TABLE.iter().map(|x| x.0).collect();
        let p: std::collections::HashSet<&str> = crate::i18n_pt_br::TABLE.iter().map(|x| x.0).collect();
        let only_ru: Vec<_> = r.difference(&p).collect();
        let only_pt: Vec<_> = p.difference(&r).collect();
        assert!(only_ru.is_empty() && only_pt.is_empty(), "missing in pt-br: {only_ru:?}; missing in ru: {only_pt:?}");
    }
}

#[cfg(test)]
mod tn_tests {
    #[test]
    fn a_sentence_that_starts_with_a_number_finds_its_template() {
        // the language is a process-wide setting, so one test sets it, checks both languages and puts it back
        super::set("ru");
        assert_eq!(super::tn("17 crash report(s) this week."), "Отчётов о сбоях за неделю: 17.");
        assert_eq!(super::tn("no number here"), "no number here", "a sentence without a template is left alone");
        assert_eq!(super::tn(""), "");
        super::set("en");
        assert_eq!(super::tn("17 crash report(s) this week."), "17 crash report(s) this week.");
        super::set("");
    }
}
