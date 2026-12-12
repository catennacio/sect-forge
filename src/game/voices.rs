use std::collections::BTreeMap;

use anyhow::Result;

use super::field;
use crate::unlocks::Sources;

const PREFIX: &str = "vo_actor_group_";

/// An in-game voice: an actor group a character generation template can speak with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Voice {
    pub key: String,
    pub label: String,
    pub male: bool,
}

/// Every voice the campaign's characters use, with the gender of the characters who use
/// it. Generic voices come first, then named characters' voices, each in name order.
pub(crate) fn catalog(source: &Sources<'_>) -> Result<Vec<Voice>> {
    let mut counts = BTreeMap::<String, (u32, u32)>::new();
    for row in source.effective("character_generation_templates", &["key"])? {
        let key = field(&row, "voiceover_actor");
        if key.is_empty() {
            continue;
        }
        let count = counts.entry(key.to_owned()).or_default();
        if row["is_male"].as_bool() == Some(true) {
            count.0 += 1;
        } else {
            count.1 += 1;
        }
    }
    let mut voices: Vec<_> = counts
        .into_iter()
        .map(|(key, (male, female))| {
            let named_female = key.to_ascii_lowercase().contains("female");
            Voice {
                label: label(&key),
                male: male > female || (male == female && !named_female),
                key,
            }
        })
        .collect();
    voices.sort_by_cached_key(|voice| (!is_generic(&voice.key), voice.label.clone()));
    Ok(voices)
}

fn is_generic(key: &str) -> bool {
    key.strip_prefix(PREFIX)
        .is_some_and(|rest| rest.starts_with("generic_"))
}

/// A readable name: a character's own voice reads as their name, and a generic voice as
/// its element, with its variant number when there are several.
pub(crate) fn label(key: &str) -> String {
    let rest = key.strip_prefix(PREFIX).unwrap_or(key);
    let words = |text: &str| {
        text.split('_')
            .filter(|word| !word.is_empty())
            .map(|word| {
                let mut chars = word.chars();
                chars.next().map_or_else(String::new, |first| {
                    first.to_uppercase().chain(chars).collect()
                })
            })
            .collect::<Vec<_>>()
    };
    if let Some(generic) = rest.strip_prefix("generic_") {
        let mut parts: Vec<&str> = generic.split('_').collect();
        if parts.last() == Some(&"general") {
            parts.pop();
        }
        let nanman = parts.first() == Some(&"nanman");
        let any = parts.contains(&"any");
        let variant = parts
            .last()
            .and_then(|part| part.parse::<u32>().ok())
            .map(|number| number.to_string())
            // A gender-specific pool beside the common one is its first variant.
            .or_else(|| (!any && parts.contains(&"male")).then(|| "1".into()));
        let element = parts
            .iter()
            .copied()
            .filter(|part| {
                !matches!(*part, "nanman" | "any" | "male" | "female")
                    && part.parse::<u32>().is_err()
            })
            .collect::<Vec<_>>()
            .join("_");
        let mut label = vec![if nanman { "Nanman" } else { "Generic" }.to_owned()];
        label.extend(words(&element));
        label.extend(variant);
        return label.join(" ");
    }
    let name = ["hero_", "general_"]
        .into_iter()
        .find_map(|prefix| rest.strip_prefix(prefix))
        .unwrap_or(rest);
    words(name).join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voices_read_as_names_and_elements() {
        for (key, expected) in [
            ("vo_actor_group_hero_Guan_Yu", "Guan Yu"),
            ("vo_actor_group_general_Lady_Zhurong", "Lady Zhurong"),
            (
                "vo_actor_group_generic_any_male_fire_general",
                "Generic Fire",
            ),
            ("vo_actor_group_generic_male_fire_general", "Generic Fire 1"),
            (
                "vo_actor_group_generic_male_fire_2_general",
                "Generic Fire 2",
            ),
            (
                "vo_actor_group_generic_female_earth_general",
                "Generic Earth",
            ),
            (
                "vo_actor_group_generic_nanman_female_earth_general",
                "Nanman Earth",
            ),
            (
                "vo_actor_group_generic_nanman_male_fire_general",
                "Nanman Fire 1",
            ),
        ] {
            assert_eq!(label(key), expected, "{key}");
        }
    }
}
