//! What each attribute does in a campaign, from the game's character attribute effects
//! table. Campaign mods replace or extend that table, so the effects differ by campaign.

use std::collections::BTreeMap;

use anyhow::{Context, Result, ensure};
use rpfm_lib::files::{Container, pack::Pack};

use super::{
    EffectLine, Game, Localization, ceo::CampaignCeos, field, localization, open_pack, raw,
};
use crate::{config::Attribute, startpos::Mode};

const TABLE: &str = "db/character_attribute_effects_tables/";

/// One attribute's effect: the effect, its scope, and its value from each attribute level.
struct AttributeEffect {
    attribute: String,
    effect: String,
    scope: String,
    /// (attribute level, effect value), by level.
    steps: Vec<(i32, i32)>,
}

/// The game's icon, ordering priority, and whether a lower value is the better one.
#[derive(Clone, Default)]
struct Presentation {
    icon: Option<(usize, String)>,
    priority: i64,
    negative_is_good: bool,
}

/// One effect as the game's attribute tooltip shows it, and whether its value helps.
pub(crate) struct AttributeEffectLine {
    pub line: EffectLine,
    pub good: bool,
}

pub(crate) struct AttributeEffects {
    effects: Vec<AttributeEffect>,
    presentation: BTreeMap<String, Presentation>,
    labels: Localization,
    descriptions: Localization,
}

impl AttributeEffects {
    /// The effects an attribute gives at `points`, as the game's tooltips word them. The
    /// game applies the value of the highest level the attribute has reached.
    /// They are in the game's order.
    pub(crate) fn at(
        &self,
        attribute: Attribute,
        mode: Mode,
        points: f64,
    ) -> Vec<AttributeEffectLine> {
        let key = attribute.db_key(mode.key());
        let mut lines: Vec<_> = self
            .effects
            .iter()
            .filter(|effect| effect.attribute == key)
            .filter_map(|effect| {
                let value = effect
                    .steps
                    .iter()
                    .rev()
                    .find(|(level, _)| f64::from(*level) <= points)
                    .map_or(0, |(_, value)| *value);
                let template = self
                    .labels
                    .get(&format!("effects_description_{}", effect.effect))?;
                let shown = self
                    .presentation
                    .get(&effect.effect)
                    .cloned()
                    .unwrap_or_default();
                let good = if shown.negative_is_good {
                    value <= 0
                } else {
                    value >= 0
                };
                let details = (shown.icon, shown.priority);
                super::ceo::effect_line(
                    template,
                    value as f32,
                    &effect.scope,
                    &self.labels,
                    Some(&details),
                )
                .map(|line| AttributeEffectLine { line, good })
            })
            .collect();
        lines.sort_by_key(|effect| effect.line.priority);
        lines
    }

    /// The game's one-line description of the attribute.
    pub(crate) fn description(&self, attribute: Attribute, mode: Mode) -> Option<&str> {
        self.descriptions
            .get(&format!(
                "character_attribute_types_localized_description_{}",
                attribute.db_key(mode.key())
            ))
            .map(|text| text.trim())
            .filter(|text| !text.is_empty())
    }

    pub(crate) fn with_descriptions(mut self, descriptions: Localization) -> Self {
        self.descriptions = descriptions;
        self
    }
}

impl Game {
    /// The game's descriptions of the attributes.
    pub(crate) fn attribute_descriptions(&self) -> Localization {
        const PATH: &str = "text/db/character_attribute_types__.loc";
        localization(&self.pack, PATH)
            .or_else(|_| localization(&open_pack(&self.local_en)?, PATH))
            .unwrap_or_default()
    }
}

impl CampaignCeos<'_> {
    /// The campaign's attribute effects. `extra` packs load after the campaign's own.
    pub(crate) fn attribute_effects(&self, extra: &[&Pack]) -> Result<AttributeEffects> {
        let packs: Vec<&Pack> = self.packs.iter().chain(extra).copied().collect();
        // As the game loads tables: each file name from its highest-priority pack, and
        // for a repeated record, the first file name's copy.
        let mut files = BTreeMap::new();
        for pack in &packs {
            for path in pack.files().keys().filter(|p| p.starts_with(TABLE)) {
                files.insert(path.clone(), *pack);
            }
        }
        let mut records = BTreeMap::new();
        for (path, pack) in &files {
            for row in decode(&raw(pack, path)?).with_context(|| format!("Read {path}"))? {
                let key = (
                    row.attribute.clone(),
                    row.effect.clone(),
                    row.scope.clone(),
                    row.level,
                );
                records.entry(key).or_insert(row.value);
            }
        }
        let mut effects: Vec<AttributeEffect> = Vec::new();
        for ((attribute, effect, scope, level), value) in records {
            match effects.last_mut() {
                Some(last)
                    if last.attribute == attribute
                        && last.effect == effect
                        && last.scope == scope =>
                {
                    last.steps.push((level, value));
                }
                _ => effects.push(AttributeEffect {
                    attribute,
                    effect,
                    scope,
                    steps: vec![(level, value)],
                }),
            }
        }
        let labels = self
            .loc
            .iter()
            .filter(|(key, _)| {
                key.starts_with("campaign_effect_scopes_")
                    || key.starts_with("ui_text_replacements_")
                    || key
                        .strip_prefix("effects_description_")
                        .is_some_and(|e| effects.iter().any(|a| a.effect == e))
            })
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        let source = crate::unlocks::Sources::new(packs[0], packs[1..].iter().copied());
        let presentation = source
            .effective("effects", &["effect"])?
            .into_iter()
            .filter(|row| effects.iter().any(|a| a.effect == field(row, "effect")))
            .map(|row| {
                let path = format!("ui/campaign ui/effect_bundles/{}", field(&row, "icon"));
                let icon = packs
                    .iter()
                    .rposition(|pack| pack.file(&path, false).is_some())
                    .map(|index| (index, path));
                let shown = Presentation {
                    icon,
                    priority: row["priority"].as_i64().unwrap_or_default(),
                    negative_is_good: field(&row, "icon_supplement_colour_type")
                        == "negative_value_is_good",
                };
                (field(&row, "effect").to_owned(), shown)
            })
            .collect();
        Ok(AttributeEffects {
            effects,
            presentation,
            labels,
            descriptions: Localization::new(),
        })
    }
}

struct Record {
    attribute: String,
    level: i32,
    effect: String,
    scope: String,
    value: i32,
}

/// Decodes the table directly; the bundled schema has no definition for it.
/// Each row: effect, scope, value (i32), a flag, attribute type, attribute level (i32).
fn decode(bytes: &[u8]) -> Result<Vec<Record>> {
    let mut reader = Reader { bytes, at: 0 };
    if bytes.starts_with(&[0xfd, 0xfe, 0xfc, 0xff]) {
        reader.at = 4;
        let length = usize::from(reader.u16()?);
        reader.take(length * 2)?;
    }
    if reader.bytes[reader.at..].starts_with(&[0xfc, 0xfd, 0xfe, 0xff]) {
        reader.take(8)?;
    }
    reader.take(1)?;
    let count = reader.u32()?;
    let mut rows = Vec::new();
    for _ in 0..count {
        let effect = reader.text()?;
        let scope = reader.text()?;
        let value = reader.i32()?;
        reader.take(1)?;
        let attribute = reader.text()?;
        let level = reader.i32()?;
        rows.push(Record {
            attribute,
            level,
            effect,
            scope,
            value,
        });
    }
    ensure!(reader.at == bytes.len(), "Unexpected attribute effect data");
    Ok(rows)
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn take(&mut self, length: usize) -> Result<&[u8]> {
        let bytes = self
            .bytes
            .get(self.at..self.at + length)
            .context("Attribute effect data ends early")?;
        self.at += length;
        Ok(bytes)
    }

    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into()?))
    }

    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into()?))
    }

    fn i32(&mut self) -> Result<i32> {
        Ok(i32::from_le_bytes(self.take(4)?.try_into()?))
    }

    fn text(&mut self) -> Result<String> {
        let length = usize::from(self.u16()?);
        Ok(String::from_utf8(self.take(length)?.to_vec())?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(s: &str) -> Vec<u8> {
        let mut out = (s.len() as u16).to_le_bytes().to_vec();
        out.extend(s.as_bytes());
        out
    }

    #[test]
    fn decodes_rows_after_the_table_header() -> Result<()> {
        let mut bytes = vec![0xfd, 0xfe, 0xfc, 0xff, 1, 0, b'x', 0, 1];
        bytes.extend(1u32.to_le_bytes());
        bytes.extend(text("3k_main_effect_characters_experience_bonus"));
        bytes.extend(text("character_minister_to_character_factionwide"));
        bytes.extend(12i32.to_le_bytes());
        bytes.push(0);
        bytes.extend(text("cunning"));
        bytes.extend(150i32.to_le_bytes());
        let rows = decode(&bytes)?;
        assert_eq!(rows.len(), 1);
        assert_eq!(
            (rows[0].attribute.as_str(), rows[0].level, rows[0].value),
            ("cunning", 150, 12)
        );
        Ok(())
    }

    #[test]
    #[ignore = "requires installed Three Kingdoms"]
    fn vanilla_expertise_lowers_construction_cost_when_governing() -> Result<()> {
        let game = super::super::Game::open(
            &super::super::discover_game().context("Three Kingdoms installation")?,
        )?;
        let effects = game.campaign_ceos(None)?.attribute_effects(&[])?;
        let lines = effects.at(Attribute::Expertise, Mode::Romance, 200.);
        assert!(
            lines.iter().any(|e| e.good
                && e.line.label.contains("-50%")
                && e.line.label.contains("construction")),
            "{:?}",
            lines.iter().map(|e| &e.line.label).collect::<Vec<_>>()
        );
        Ok(())
    }

    #[test]
    #[ignore = "requires installed Three Kingdoms and 190 Expanded with its Overhaul Addition"]
    fn expanded_overhaul_cunning_raises_character_experience() -> Result<()> {
        let game = super::super::Game::open(
            &super::super::discover_game().context("Three Kingdoms installation")?,
        )?;
        let workshop = super::super::workshop_packs();
        let [region, characters] =
            crate::expanded::packs(&workshop)?.map(|p| super::super::open_pack(&p));
        let (region, characters) = (region?, characters?);
        let overhaul = super::super::open_pack(
            &crate::expanded::overhaul_pack(&workshop).context("Overhaul Addition")?,
        )?;
        let effects = game
            .campaign_ceos(Some([&region, &characters]))?
            .attribute_effects(&[&overhaul])?;
        // As the game's attribute tooltips show them, in its order.
        let expected: [(Attribute, f64, [&str; 3]); 5] = [
            (
                Attribute::Authority,
                100.,
                [
                    "+5 satisfaction",
                    "+4 unit morale",
                    "+7% income from all sources",
                ],
            ),
            (
                Attribute::Instinct,
                136.,
                [
                    "+52% melee damage",
                    "+6 public order",
                    "-8% recruitment cost",
                ],
            ),
            (
                Attribute::Cunning,
                60.,
                [
                    "+3% ammunition",
                    "+4% character experience",
                    "+12% income from commerce",
                ],
            ),
            (
                Attribute::Resolve,
                70.,
                [
                    "+20% general's health",
                    "+5% food production",
                    "+15% income from peasantry",
                ],
            ),
            (
                Attribute::Expertise,
                100.,
                [
                    "-5% construction cost",
                    "+23 melee evasion",
                    "+30% income from industry",
                ],
            ),
        ];
        for (attribute, points, labels) in expected {
            let lines = effects.at(attribute, Mode::Romance, points);
            let shown: Vec<_> = lines.iter().map(|e| e.line.label.as_str()).collect();
            assert_eq!(shown, labels, "{attribute:?}");
            assert!(
                lines.iter().all(|e| e.good && e.line.icon.is_some()),
                "{attribute:?}"
            );
        }
        Ok(())
    }
}
