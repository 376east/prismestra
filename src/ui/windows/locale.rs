use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{self, Read},
    path::Path,
};

use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;

const FILE: &str = "application-language.json";
const MAX_BYTES: usize = 64;

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Language {
    #[default]
    En,
    Ru,
}

impl Language {
    pub(super) fn load(state_dir: &Path) -> Self {
        let mut bytes = Vec::new();
        let read = File::open(state_dir.join(FILE))
            .and_then(|file| file.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes));
        if read.is_ok()
            && bytes.len() <= MAX_BYTES
            && let Ok(language) = serde_json::from_slice(&bytes)
        {
            return language;
        }
        Self::system_default()
    }

    fn system_default() -> Self {
        Self::from_windows_language(unsafe { GetUserDefaultUILanguage() })
    }

    fn from_windows_language(lang_id: u16) -> Self {
        // A Windows LANGID consists of a 10-bit primary language and a sublanguage.
        match lang_id & 0x03ff {
            0x19 => Self::Ru,
            _ => Self::En,
        }
    }

    pub(super) fn save(self, state_dir: &Path) -> io::Result<()> {
        crate::storage::atomic_write(
            &state_dir.join(FILE),
            &serde_json::to_vec(&self)?,
            MAX_BYTES,
        )
    }

    pub(super) fn text(self, ru: &'static str, en: &'static str) -> &'static str {
        match self {
            Self::En => en,
            Self::Ru => ru,
        }
    }

    pub(super) fn tag(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Ru => "ru",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn russian_windows_ui_selects_russian_and_other_languages_fall_back_to_english() {
        assert_eq!(Language::from_windows_language(0x0419), Language::Ru);
        assert_eq!(Language::from_windows_language(0x0019), Language::Ru);
        assert_eq!(Language::from_windows_language(0x0409), Language::En);
        assert_eq!(Language::from_windows_language(0x0422), Language::En);
    }

    #[test]
    fn application_language_round_trips_independently_of_profiles() {
        let dir = std::env::temp_dir().join(format!(
            "prismestra-language-{}-{}",
            std::process::id(),
            crate::clock::monotonic_us()
        ));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.as_path();
        assert_eq!(Language::load(path), Language::system_default());
        let profile = path.join("profile.json");
        std::fs::write(&profile, b"existing profile").unwrap();

        for language in [Language::Ru, Language::En, Language::Ru] {
            language.save(path).unwrap();
            assert_eq!(Language::load(path), language);
        }
        assert_eq!(std::fs::read(profile).unwrap(), b"existing profile");
        std::fs::write(path.join(FILE), br#""unsupported""#).unwrap();
        assert_eq!(Language::load(path), Language::system_default());
        std::fs::remove_file(path.join(FILE)).unwrap();
        std::fs::remove_file(path.join("profile.json")).unwrap();
        std::fs::remove_dir(path).unwrap();
    }
}
