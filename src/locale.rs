use std::{collections::HashMap, fmt, sync::LazyLock};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(from = "String", into = "String")]
pub enum Language {
    #[default]
    Chinese,
    Traditional,
    English,
    Japanese,
    Korean,
    Spanish,
    French,
    German,
    Italian,
    Portuguese,
    Russian,
}

const LANGUAGES: [(Language, &str); 11] = [
    (Language::Chinese, "zh-CN"),
    (Language::Traditional, "zh-TW"),
    (Language::English, "en"),
    (Language::Japanese, "ja"),
    (Language::Korean, "ko"),
    (Language::Spanish, "es"),
    (Language::French, "fr"),
    (Language::German, "de"),
    (Language::Italian, "it"),
    (Language::Portuguese, "pt"),
    (Language::Russian, "ru"),
];

impl From<String> for Language {
    fn from(code: String) -> Self {
        Self::all()
            .find(|lang| lang.code() == code)
            .unwrap_or_default()
    }
}

impl From<Language> for String {
    fn from(lang: Language) -> Self {
        lang.code().into()
    }
}

impl fmt::Display for Language {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Language names always use their own locale, even when the UI changes.
        f.write_str(self.tr("English"))
    }
}

type Row = [&'static str; LANGUAGES.len()];
static STRINGS: LazyLock<HashMap<&'static str, Row>> = LazyLock::new(|| {
    include_str!("locales.tsv")
        .lines()
        .map(|line| {
            let mut cells = line.split('\t');
            let row: Row = std::array::from_fn(|_| cells.next().unwrap());
            // English is both the lookup key and the fallback for untranslated diagnostics.
            (row[Language::English as usize], row)
        })
        .collect()
});

impl Language {
    pub fn all() -> impl Iterator<Item = Self> {
        LANGUAGES.into_iter().map(|entry| entry.0)
    }
    pub fn code(self) -> &'static str {
        LANGUAGES[self as usize].1
    }
    pub fn tr(self, key: &str) -> &str {
        if self == Self::English {
            return key;
        }
        STRINGS.get(key).map_or(key, |row| row[self as usize])
    }
    pub fn format(self, key: &str, values: &[std::fmt::Arguments<'_>]) -> String {
        use std::fmt::Write;
        let mut rest = self.tr(key);
        let mut result = String::new();
        for value in values {
            let Some((prefix, tail)) = rest.split_once('{') else {
                break;
            };
            result.push_str(prefix);
            write!(result, "{value}").unwrap();
            rest = tail.split_once('}').unwrap().1;
        }
        result.push_str(rest);
        result
    }
    pub fn beat_error(self, bar: usize, voice: usize, beat: usize, reason: &str) -> String {
        self.format(
            "Bar {} · Voice {} · Beat {}  {e}",
            &[
                format_args!("{}", bar + 1),
                format_args!("{}", voice + 1),
                format_args!("{}", beat + 1),
                format_args!("{}", self.tr(reason)),
            ],
        )
    }

    // Only translate known status prefixes. A filename can contain any UI label.
    pub fn message(self, message: &str) -> String {
        if self == Self::English {
            return message.into();
        }
        if let Some((head, tail)) = message.split_once(" · ") {
            if matches!(
                head,
                "Saved" | "MusicXML exported" | "MIDI exported" | "Images exported"
            ) {
                return format!("{} · {}", self.tr(head), tail);
            }
            if head == "Not saved" {
                return format!("{} · {}", self.tr(head), self.message_detail(tail));
            }
            if head == "PDF exported"
                && let Some((count, path)) = tail.split_once(" pages · ")
            {
                return self.format(
                    "PDF exported · {count} pages · {}",
                    &[format_args!("{count}"), format_args!("{path}")],
                );
            }
        }
        self.message_detail(message)
    }

    fn message_detail(self, message: &str) -> String {
        if let Some((head, tail)) = message.split_once(" · ") {
            let key = format!("{head} · {{e}}");
            if STRINGS.contains_key(key.as_str()) {
                return self.format(&key, &[format_args!("{}", self.tr(tail))]);
            }
        }
        self.tr(message).to_owned()
    }
}
