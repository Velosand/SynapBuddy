use fluent_bundle::{FluentArgs, FluentBundle, FluentResource};
use gpui::App;
use serde::{Deserialize, Serialize};
use unic_langid::LanguageIdentifier;

const EN: &str = include_str!("../../../../locales/en-US.ftl");
const PL: &str = include_str!("../../../../locales/pl-PL.ftl");

#[derive(Default, Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
pub enum Locale {
    #[default]
    #[serde(rename = "en-US")]
    English,
    #[serde(rename = "pl-PL")]
    Polish,
}

type Bundle = FluentBundle<FluentResource>;
pub(super) struct Messages {
    english: Bundle,
    polish: Bundle,
}

fn bundle(id: &str, source: &str) -> Bundle {
    let locale: LanguageIdentifier = id.parse().expect("bundled locale");
    let mut bundle = FluentBundle::new(vec![locale]);
    bundle
        .add_resource(FluentResource::try_new(source.into()).expect("bundled messages"))
        .expect("unique message IDs");
    bundle
}

impl Messages {
    pub fn new() -> Self {
        Self {
            english: bundle("en-US", EN),
            polish: bundle("pl-PL", PL),
        }
    }
    fn get(&self, language: Locale, key: &str, args: Option<&FluentArgs<'_>>) -> String {
        let local = match language {
            Locale::English => &self.english,
            Locale::Polish => &self.polish,
        };
        for source in [local, &self.english] {
            if let Some(value) = source.get_message(key).and_then(|m| m.value()) {
                let mut errors = Vec::new();
                let text = source.format_pattern(value, args, &mut errors);
                if errors.is_empty() {
                    return text.into_owned();
                }
            }
        }
        key.to_string()
    }
}

pub fn tr(cx: &App, key: &str) -> String {
    let design = cx.global::<super::Design>();
    design.messages.get(design.settings.language, key, None)
}

pub fn words(cx: &App, count: usize) -> String {
    let design = cx.global::<super::Design>();
    let mut args = FluentArgs::new();
    args.set("count", count);
    design
        .messages
        .get(design.settings.language, "word-count", Some(&args))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalogs_match_and_polish_plurals_work() {
        let messages = Messages::new();
        for (src, other) in [(EN, &messages.polish), (PL, &messages.english)] {
            for line in src
                .lines()
                .filter(|l| l.starts_with(|c: char| c.is_ascii_alphabetic()))
            {
                let key = line.split_whitespace().next().unwrap();
                assert!(other.has_message(key), "{key}");
            }
        }
        for (count, ending) in [
            (1, "słowo"),
            (2, "słowa"),
            (5, "słów"),
            (22, "słowa"),
            (12, "słów"),
        ] {
            let mut args = FluentArgs::new();
            args.set("count", count);
            assert!(
                messages
                    .get(Locale::Polish, "word-count", Some(&args))
                    .ends_with(ending)
            );
        }
    }
}
