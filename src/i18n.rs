use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

mod markdown;
mod reader;
mod settings;
mod workspace;

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) enum Language {
    #[serde(rename = "en")]
    En,
    #[default]
    #[serde(rename = "zh-CN", other)]
    ZhCn,
}

impl Language {
    pub(crate) fn is_english(self) -> bool {
        self == Self::En
    }

    pub(crate) fn installation_default(executable: &Path) -> Self {
        let Some(directory) = executable.parent() else {
            return Self::default();
        };
        let root = crate::update::install_root(directory);
        let Some(path) = [
            "PaperSail.install.ini",
            "FolioFerry.install.ini",
            "PaperRipple.install.ini",
        ]
        .into_iter()
        .map(|name| root.join(name))
        .find(|path| path.is_file()) else {
            return Self::default();
        };
        let Ok(contents) = std::fs::read_to_string(&path) else {
            return Self::default();
        };
        Self::from_install_ini(&contents)
    }

    fn from_install_ini(contents: &str) -> Self {
        let mut in_setup = false;
        for raw_line in contents.lines() {
            let line = raw_line.trim().trim_start_matches('\u{feff}');
            if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
                continue;
            }
            if let Some(section) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
                in_setup = section.trim().eq_ignore_ascii_case("Setup");
                continue;
            }
            if in_setup
                && let Some((key, val)) = line.split_once('=')
                && key.trim().eq_ignore_ascii_case("Language")
            {
                let value = val.trim().trim_matches('"');
                return if value.eq_ignore_ascii_case("en") {
                    Self::En
                } else {
                    Self::ZhCn
                };
            }
        }
        Self::default()
    }
}

static ENGLISH: AtomicBool = AtomicBool::new(false);

pub(crate) fn language() -> Language {
    if ENGLISH.load(Ordering::Relaxed) {
        Language::En
    } else {
        Language::ZhCn
    }
}

pub(crate) fn set_language(language: Language) {
    ENGLISH.store(language.is_english(), Ordering::Relaxed);
}

pub(crate) fn tr(source: &'static str) -> &'static str {
    if language().is_english() {
        workspace::english(source)
            .or_else(|| settings::english(source))
            .or_else(|| reader::english(source))
            .or_else(|| markdown::english(source))
            .unwrap_or(source)
    } else {
        source
    }
}

#[macro_export]
macro_rules! tr_format {
    ($zh:literal, $en:literal $(, $($args:tt)*)?) => {
        if $crate::i18n::language().is_english() {
            format!($en $(, $($args)*)?)
        } else {
            format!($zh $(, $($args)*)?)
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::Preferences;

    #[test]
    fn existing_preferences_and_language_codes_round_trip() {
        let existing: Preferences = serde_json::from_str(r#"{"default_zoom":125}"#).unwrap();
        assert_eq!(existing.language, Language::ZhCn);
        assert_eq!(existing.default_zoom, 125);
        for (language, code) in [(Language::ZhCn, "zh-CN"), (Language::En, "en")] {
            let mut prefs = existing.clone();
            prefs.language = language;
            let json = serde_json::to_value(&prefs).unwrap();
            assert_eq!(json["language"], code);
            assert_eq!(
                serde_json::from_value::<Preferences>(json)
                    .unwrap()
                    .language,
                language
            );
        }
        let future: Preferences =
            serde_json::from_str(r#"{"language":"unknown","default_zoom":125}"#).unwrap();
        assert_eq!(
            (future.language, future.default_zoom),
            (Language::ZhCn, 125)
        );
    }

    #[test]
    fn install_ini_language_is_parsed_without_win32() {
        assert_eq!(
            Language::from_install_ini("[Other]\nLanguage=en\n[Setup]\nLanguage=zh\n"),
            Language::ZhCn
        );
        assert_eq!(
            Language::from_install_ini("\u{feff}[setup]\n  language = en \n"),
            Language::En
        );
        assert_eq!(Language::from_install_ini("[Setup]\n"), Language::ZhCn);
    }
}
