use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result, ensure};
use rpfm_lib::files::{Container, pack::Pack};

use super::{Game, Localization, Row, field, localization, open_pack, rows};
use crate::{
    config::{CAMPAIGN, CLASSES, SkillTree},
    portraits::words,
    startpos::Mode,
    unlocks::Sources,
};

pub(crate) const SETS: &str = "character_skill_node_sets";
pub(crate) const NODES: &str = "character_skill_nodes";
pub(crate) const LINKS: &str = "character_skill_node_links";
const SKILLS: &str = "character_skills";
const LEVELS: &str = "character_skill_level_details";
const MODES: &str = "character_generation_template_game_mode_details";
const MAX_RANK: u8 = 10;

pub(crate) struct Skill {
    pub title: String,
    pub description: String,
    pub icon: Option<(usize, String)>,
    pub rank: i64,
    levels: i64,
    /// The historical officer this skill belongs to, when only that officer's skill trees
    /// have it.
    pub unique_to: Option<String>,
}

/// One line of a skill's effects, as the game's skill tooltip lists them.
pub(crate) struct SkillEffect {
    pub label: String,
    /// The condition the effect applies under, in the game's words: "(own retinue)".
    pub scope: Option<String>,
    /// Pack index and path of the effect's icon.
    pub icon: Option<(usize, String)>,
    /// The battle ability this effect grants, if any.
    pub ability: Option<String>,
    priority: i64,
}

/// A battle ability as the game's ability card describes it.
pub(crate) struct Ability {
    pub title: String,
    /// The ability type, such as "Melee Attack".
    pub kind: String,
    pub icon: Option<(usize, String)>,
    /// When the ability can be used, such as "In melee".
    pub conditions: Vec<String>,
    /// What keeps a passive ability switched on, such as "Health below 50%". The game
    /// switches it off on its own once any of these stops holding.
    pub active_while: Vec<String>,
    /// Stat changes while active: the value as shown, and the stat's name.
    pub stats: Vec<(String, String)>,
    pub duration: Option<f64>,
    /// The cooldown, after the enabled mods but before the character's own bonuses.
    pub cooldown: Option<f64>,
    /// Uses per battle, when limited.
    pub uses: Option<i64>,
    /// Always on, rather than activated in battle.
    pub passive: bool,
    /// What the ability does, in the game's words.
    pub description: Option<String>,
    /// Radius of the ability's effect, in metres.
    pub effect_range: Option<f64>,
    /// How far away a target can be chosen, in metres.
    pub cast_range: Option<f64>,
    /// Who or what the ability is aimed at: "Self", "Allies", "Enemies", "Ground".
    pub targets: Vec<&'static str>,
    /// Most units it affects at once: allied, then enemy. Negative means every unit in range.
    pub affected: (Option<i64>, Option<i64>),
    /// Who feels its effects: "Self", "Allies", "Enemies".
    pub affects: Vec<&'static str>,
    /// Effects beyond stat changes, such as "Unbreakable" or "Heals 50 HP every 2s".
    pub behaviours: Vec<String>,
    /// How the ability's effects change over time, when it runs through several phases:
    /// each phase in turn, replacing the one before. Empty for a single-phase ability,
    /// whose effects are in `stats` and `behaviours`.
    pub stages: Vec<Stage>,
    /// The unit size its damage figures are scaled for, as the game scales ability damage
    /// by the player's unit size setting; `None` when no figure was scaled.
    pub damage_scaled_for: Option<&'static str>,
}

/// One phase of an ability that changes over time.
pub(crate) struct Stage {
    /// Seconds after activation the phase begins.
    pub start: f64,
    /// How long it lasts; `None` when it lasts until the ability ends.
    pub duration: Option<f64>,
    /// Stat changes while it lasts: the value as shown, and the stat's name.
    pub stats: Vec<(String, String)>,
    /// Its effects beyond stat changes.
    pub behaviours: Vec<String>,
}

pub(crate) struct Node {
    pub row: Row,
}

impl Node {
    pub fn key(&self) -> &str {
        field(&self.row, "key")
    }

    pub fn skill(&self) -> &str {
        field(&self.row, "character_skill_key")
    }

    pub fn points(&self) -> i64 {
        self.row["points_on_creation"].as_i64().unwrap_or_default()
    }

    pub fn starting_points(&self, project: Option<&SkillTree>) -> i64 {
        project
            .and_then(|tree| tree.starting_points.get(self.key()))
            .map_or_else(|| self.points(), |points| i64::from(*points))
    }

    pub fn visible(&self) -> bool {
        self.row["visible_in_ui"].as_bool() == Some(true)
    }

    pub fn position(&self) -> (f64, f64) {
        (
            self.row["tier"].as_f64().unwrap_or_default(),
            self.row["indent"].as_f64().unwrap_or_default(),
        )
    }

    pub fn chosen<'a>(&'a self, project: Option<&'a SkillTree>) -> &'a str {
        project
            .and_then(|tree| tree.replacements.get(self.key()))
            .map_or_else(|| self.skill(), String::as_str)
    }
}

pub(crate) struct Preset {
    pub row: Row,
    pub title: String,
    pub class: &'static str,
    nodes: Vec<Node>,
    links: Vec<Row>,
}

impl Preset {
    pub fn key(&self) -> &str {
        field(&self.row, "key")
    }

    pub fn nodes(&self, mode: Mode) -> impl Iterator<Item = &Node> {
        self.nodes
            .iter()
            .filter(move |node| available(&node.row, mode))
    }

    pub fn links(&self, mode: Mode) -> impl Iterator<Item = &Row> {
        let keys: BTreeSet<_> = self.nodes(mode).map(Node::key).collect();
        self.links.iter().filter(move |link| {
            keys.contains(field(link, "parent_key")) && keys.contains(field(link, "child_key"))
        })
    }

    pub fn prerequisites(&self, mode: Mode) -> BTreeMap<&str, Prerequisites<'_>> {
        let nodes: BTreeMap<_, _> = self.nodes(mode).map(|node| (node.key(), node)).collect();
        let mut rules = BTreeMap::<_, Prerequisites>::new();
        for link in self.links(mode) {
            let parent = field(link, "parent_key");
            let child = field(link, "child_key");
            let rule = rules.entry(child).or_default();
            if field(link, "link_type") == "SUBSET_REQUIRED" {
                rule.alternatives.insert(parent);
                rule.minimum = nodes[child].row["required_num_parents"]
                    .as_u64()
                    .unwrap_or_default() as usize;
                if nodes[parent].row["can_meet_parent_requirment_with_children"].as_bool()
                    == Some(true)
                {
                    let rule = rules.entry(parent).or_default();
                    rule.alternatives.insert(child);
                    rule.minimum = nodes[parent].row["required_num_parents"]
                        .as_u64()
                        .unwrap_or_default() as usize;
                }
            } else {
                rule.required.insert(parent);
            }
        }
        rules
    }

    pub fn starting<'a>(
        &'a self,
        mode: Mode,
        project: &'a SkillTree,
    ) -> impl Iterator<Item = (&'a Node, &'a str)> {
        self.nodes(mode)
            .filter(|node| node.starting_points(Some(project)) > 0)
            .map(move |node| (node, node.chosen(Some(project))))
    }
}

#[derive(Default)]
pub(crate) struct Prerequisites<'a> {
    pub required: BTreeSet<&'a str>,
    pub alternatives: BTreeSet<&'a str>,
    pub minimum: usize,
}

impl Prerequisites<'_> {
    pub(crate) fn met(&self, learned: &BTreeSet<&str>) -> bool {
        self.required.is_subset(learned)
            && self.alternatives.intersection(learned).count() >= self.minimum
    }
}

pub(crate) struct SkillCatalog {
    presets: Vec<Preset>,
    pub skills: BTreeMap<String, Skill>,
    /// Effects of each skill at each level.
    pub effects: BTreeMap<(String, i64), Vec<SkillEffect>>,
    /// Battle abilities granted through skill effects.
    pub abilities: BTreeMap<String, Ability>,
    available_skills: [BTreeSet<String>; 2],
    defaults: BTreeMap<(String, &'static str), String>,
    /// Skill points a general has received by each rank, 1 to 10.
    pub rank_points: BTreeMap<u8, u8>,
}

fn available(row: &Row, mode: Mode) -> bool {
    matches!(field(row, "campaign_key"), "" | CAMPAIGN)
        && field(row, "faction_key").is_empty()
        && matches!(field(row, "subculture"), "" | "3k_main_chinese")
        && (field(row, "game_mode").is_empty() || field(row, "game_mode") == mode.key())
}

/// Skill names and descriptions. The player's enabled mods only fill in text the campaign
/// packs leave blank, as some add the text for skills those packs only stub out.
fn skill_labels(game: &Game, overlays: &[&Pack], mods: &[Pack]) -> Result<Localization> {
    let path = format!("text/db/{SKILLS}__.loc");
    let mut loc = localization(&game.pack, &path)
        .or_else(|_| localization(&open_pack(&game.local_en)?, &path))
        .unwrap_or_default();
    for pack in overlays {
        let mut files: Vec<_> = pack
            .files()
            .keys()
            .filter(|p| p.ends_with(".loc"))
            .collect();
        files.sort_unstable();
        for path in files {
            loc.extend(
                localization(pack, path)?
                    .into_iter()
                    .filter(|(key, _)| key.starts_with("character_skills_")),
            );
        }
    }
    for pack in mods {
        let mut files: Vec<_> = pack
            .files()
            .keys()
            .filter(|p| p.ends_with(".loc"))
            .collect();
        files.sort_unstable();
        for path in files {
            let Ok(text) = localization(pack, path) else {
                continue;
            };
            for (key, value) in text {
                if key.starts_with("character_skills_")
                    && placeholder(&value).is_some()
                    && loc.get(&key).is_none_or(|old| placeholder(old).is_none())
                {
                    loc.insert(key, value);
                }
            }
        }
    }
    Ok(loc)
}

/// A readable name for a skill with no text anywhere: its key without the
/// `3k_main_skill_special_ability_fire_` style prefix.
fn fallback_title(key: &str) -> String {
    let mut rest = key
        .strip_prefix("3k_")
        .map_or(key, |r| r.split_once('_').map_or(r, |(_, r)| r));
    for prefix in ["skill_", "special_ability_", "ability_"] {
        rest = rest.strip_prefix(prefix).unwrap_or(rest);
    }
    for element in ["earth_", "fire_", "metal_", "water_", "wood_"] {
        rest = rest.strip_prefix(element).unwrap_or(rest);
    }
    words(if rest.is_empty() { key } else { rest })
}

/// Text that says something, rather than a blank or "." stand-in.
fn placeholder(text: &str) -> Option<&str> {
    let text = text.trim();
    (text.chars().any(char::is_alphanumeric)).then_some(text)
}

impl Game {
    pub(crate) fn skill_trees(&self, overlays: &[&Pack]) -> Result<SkillCatalog> {
        let source = Sources::new(&self.pack, overlays.iter().copied());
        let names = self.relationship_labels(overlays.iter().copied())?;
        let recruits = super::historical_officers::catalog(&source, &names)?;
        // The player's own enabled mods, highest priority first.
        let mods: Vec<Pack> = super::active_mods()
            .iter()
            .rev()
            .filter_map(|path| open_pack(path).ok())
            .collect();
        let labels = skill_labels(self, overlays, &mods)?;
        // The player's mods may change how many skill points each rank awards.
        let rank_points = rank_points(&Sources::new(
            &self.pack,
            overlays.iter().copied().chain(mods.iter()),
        ))?;
        let mut historical = BTreeMap::new();
        for row in source.effective(MODES, &["character_generation_template", "game_mode"])? {
            if let Some(officer) = recruits.get(field(&row, "character_generation_template")) {
                historical.insert(field(&row, "skill_set_override").to_owned(), officer);
            }
        }
        let mut defaults: BTreeMap<(String, &'static str), String> = BTreeMap::new();
        let retail = rows(&self.pack, MODES)?;
        for (subtype, _, ..) in CLASSES {
            let element = subtype.trim_start_matches("3k_general_");
            let generic = format!("3k_main_template_generic_{element}_minister_normal_m_hero");
            for mode in Mode::ALL {
                if let Some(row) = retail.iter().find(|row| {
                    field(row, "character_generation_template") == generic
                        && field(row, "game_mode") == mode.key()
                }) {
                    defaults.insert(
                        (subtype.into(), mode.key()),
                        field(row, "skill_set_override").into(),
                    );
                }
            }
        }
        let mut levels = BTreeMap::new();
        for row in source.effective(
            LEVELS,
            &[
                "skill_key",
                "level",
                "campaign_key",
                "faction_key",
                "subculture_key",
            ],
        )? {
            if !matches!(field(&row, "campaign_key"), "" | CAMPAIGN)
                || !field(&row, "faction_key").is_empty()
                || !matches!(field(&row, "subculture_key"), "" | "3k_main_chinese")
            {
                continue;
            }
            let level = row["level"].as_i64().unwrap_or_default();
            levels
                .entry(field(&row, "skill_key").to_owned())
                .and_modify(|max: &mut i64| *max = (*max).max(level))
                .or_insert(level);
        }
        let mut skills: BTreeMap<_, _> = source
            .effective(SKILLS, &["key"])?
            .into_iter()
            .map(|r| {
                let key = field(&r, "key");
                let label = |column: &str| {
                    labels
                        .get(&format!("character_skills_{column}_{key}"))
                        .and_then(|value| placeholder(value))
                        .or_else(|| placeholder(field(&r, column)))
                        .unwrap_or_default()
                        .to_owned()
                };
                let title = label("localised_name");
                let image = field(&r, "image_path");
                let icon = format!("ui/campaign ui/skills/{image}.png");
                let icon = std::iter::once(self.pack.as_ref())
                    .chain(overlays.iter().copied())
                    .enumerate()
                    .filter(|(_, pack)| pack.file(&icon, false).is_some())
                    .last()
                    .map(|(index, _)| (index, icon));
                (
                    key.to_owned(),
                    Skill {
                        title: if title.is_empty() {
                            fallback_title(key)
                        } else {
                            title
                        },
                        description: label("localised_description"),
                        icon,
                        rank: r["unlocked_at_rank"].as_i64().unwrap_or_default(),
                        levels: levels.get(key).copied().unwrap_or(1).max(1),
                        unique_to: None,
                    },
                )
            })
            .collect();
        let mut nodes = BTreeMap::<String, Vec<Node>>::new();
        let mut node_sets = BTreeMap::new();
        for row in source.effective(NODES, &["key"])? {
            let preset = field(&row, "character_skill_node_set_key").to_owned();
            node_sets.insert(field(&row, "key").to_owned(), preset.clone());
            nodes.entry(preset).or_default().push(Node { row });
        }
        let mut links = BTreeMap::<_, Vec<_>>::new();
        for row in source.effective(LINKS, &["parent_key", "child_key"])? {
            if let Some(preset) = node_sets.get(field(&row, "child_key"))
                && node_sets.get(field(&row, "parent_key")) == Some(preset)
            {
                links.entry(preset.clone()).or_default().push(row);
            }
        }
        let mut presets = Vec::new();
        // Whose skill trees each skill appears in: an officer's name, or `None` for a tree
        // that isn't a historical officer's own.
        let mut owners = BTreeMap::<String, BTreeSet<Option<String>>>::new();
        for row in source.effective(SETS, &["key"])? {
            let key = field(&row, "key");
            let donor = historical.get(key).copied();
            let generic = defaults.iter().find(|(_, default)| *default == key);
            let subtype = generic
                .map(|((subtype, _), _)| subtype.as_str())
                .or_else(|| donor.map(|officer| officer.subtype.as_str()))
                .unwrap_or_else(|| field(&row, "agent_subtype_key"));
            let Some(class) = CLASSES.iter().find(|c| c.0 == subtype).map(|c| c.1) else {
                continue;
            };
            let title = if generic.is_some() {
                format!("Generic {class}")
            } else if let Some(officer) = donor {
                officer.name.clone()
            } else {
                words(key.trim_start_matches("3k_main_skillset_"))
            };
            let Some(mut nodes) = nodes.remove(key) else {
                continue;
            };
            nodes.sort_by(|a, b| {
                let (at, ai) = a.position();
                let (bt, bi) = b.position();
                at.total_cmp(&bt)
                    .then_with(|| ai.total_cmp(&bi))
                    .then_with(|| a.key().cmp(b.key()))
            });
            for node in &nodes {
                owners
                    .entry(node.skill().to_owned())
                    .or_default()
                    .insert(donor.map(|officer| officer.name.clone()));
            }
            let links = links.remove(key).unwrap_or_default();
            presets.push(Preset {
                row,
                title,
                class,
                nodes,
                links,
            });
        }
        presets.sort_by_cached_key(|preset| (preset.title.to_lowercase(), preset.key().to_owned()));
        for (skill, owners) in owners {
            if let [Some(officer)] = owners.into_iter().collect::<Vec<_>>().as_slice()
                && let Some(skill) = skills.get_mut(&skill)
            {
                skill.unique_to = Some(officer.clone());
            }
        }
        let mut available_skills = std::array::from_fn(|_| BTreeSet::new());
        for mode in Mode::ALL {
            for preset in presets.iter().filter(|p| usable(p, mode)) {
                available_skills[mode.index()].extend(
                    preset
                        .nodes(mode)
                        .filter(|n| n.visible())
                        .map(|n| n.skill().to_owned()),
                );
            }
        }
        // Battle abilities as the player's game runs them: the player's own enabled mods,
        // such as hero rebalances, change their numbers on top of the campaign packs.
        let ability_packs: Vec<&Pack> = overlays.iter().copied().chain(&mods).collect();
        let ability_source =
            Sources::new(&self.pack, ability_packs.iter().copied()).as_the_game_loads();
        let abilities = self.abilities(&ability_source, &ability_packs)?;
        let mut effects = self.skill_effects(&source, overlays, &abilities)?;
        // Skills the campaign packs leave without effects, but an enabled mod fills in.
        let stubs: BTreeSet<&str> = skills
            .keys()
            .filter(|key| !effects.keys().any(|(skill, _)| skill == *key))
            .map(String::as_str)
            .collect();
        if !stubs.is_empty() && !mods.is_empty() {
            let modded = self.skill_effects(&ability_source, &ability_packs, &abilities)?;
            effects.extend(
                modded
                    .into_iter()
                    .filter(|((skill, _), _)| stubs.contains(skill.as_str())),
            );
        }
        Ok(SkillCatalog {
            presets,
            skills,
            effects,
            abilities,
            available_skills,
            defaults,
            rank_points,
        })
    }
}

/// The skill points a general has received on reaching each rank, 1 to 10, counted
/// from the campaign's experience tiers with the player's own mods applied.
fn rank_points(source: &Sources<'_>) -> Result<BTreeMap<u8, u8>> {
    let rows = source.effective(
        "character_experience_skill_tiers",
        &[
            "agent_key",
            "skill_rank",
            "optional_campaign_key",
            "for_army",
            "for_navy",
        ],
    )?;
    let mut tiers = BTreeMap::new();
    for row in &rows {
        let agent = field(row, "agent_key");
        let campaign = field(row, "optional_campaign_key");
        if !matches!(agent, "" | "general")
            || !matches!(campaign, "" | CAMPAIGN)
            || row["for_army"].as_bool() != Some(false)
            || row["for_navy"].as_bool() != Some(false)
        {
            continue;
        }
        let rank: u8 = row["skill_rank"].as_i64().unwrap_or(-1).try_into()?;
        let points: u8 = row["skill_points"].as_i64().unwrap_or(-1).try_into()?;
        let specificity = (!campaign.is_empty(), !agent.is_empty());
        if tiers
            .get(&rank)
            .is_none_or(|(current, _)| specificity > *current)
        {
            tiers.insert(rank, (specificity, points));
        }
    }
    let first = tiers
        .keys()
        .next()
        .copied()
        .context("Missing general skill ranks")?;
    let mut budgets = BTreeMap::new();
    let mut total = 0u8;
    for rank in 1..=10 {
        let Some((_, points)) = tiers.get(&(first + rank - 1)) else {
            break;
        };
        total = total
            .checked_add(*points)
            .context("Invalid general skill point award")?;
        budgets.insert(rank, total);
    }
    Ok(budgets)
}

impl Game {
    /// Readable effect lines, with icons, for every skill level.
    fn skill_effects(
        &self,
        source: &Sources,
        overlays: &[&Pack],
        abilities: &BTreeMap<String, Ability>,
    ) -> Result<BTreeMap<(String, i64), Vec<SkillEffect>>> {
        // Effects that enable a battle ability, so the line can show that ability's card.
        let enables: BTreeMap<String, String> = source
            .effective(
                "effect_bonus_value_unit_ability_junctions",
                &["effect", "bonus_value_id", "unit_ability"],
            )?
            .into_iter()
            .filter(|row| field(row, "bonus_value_id") == "enable")
            .filter(|row| abilities.contains_key(field(row, "unit_ability")))
            .map(|row| {
                (
                    field(&row, "effect").to_owned(),
                    field(&row, "unit_ability").to_owned(),
                )
            })
            .collect();
        let mut labels = self.effect_labels();
        for path in [super::ceo::SCOPE_LOC, super::ceo::REPLACEMENT_LOC] {
            labels.extend(
                localization(&self.pack, path)
                    .or_else(|_| localization(&open_pack(&self.local_en)?, path))
                    .unwrap_or_default(),
            );
        }
        for pack in overlays {
            let mut files: Vec<_> = pack
                .files()
                .keys()
                .filter(|p| p.ends_with(".loc"))
                .collect();
            files.sort_unstable();
            for path in files {
                labels.extend(localization(pack, path)?.into_iter().filter(|(key, _)| {
                    key.starts_with("effects_description_")
                        || key.starts_with("campaign_effect_scopes_")
                        || key.starts_with("ui_text_replacements_")
                }));
            }
        }
        let packs: Vec<&Pack> = std::iter::once(self.pack.as_ref())
            .chain(overlays.iter().copied())
            .collect();
        let icons: BTreeMap<String, (Option<(usize, String)>, i64)> = source
            .effective("effects", &["effect"])?
            .into_iter()
            .map(|row| {
                let path = format!("ui/campaign ui/effect_bundles/{}", field(&row, "icon"));
                let icon = locate(&packs, path);
                let priority = row["priority"].as_i64().unwrap_or_default();
                (field(&row, "effect").to_owned(), (icon, priority))
            })
            .collect();
        let mut effects = BTreeMap::<(String, i64), Vec<SkillEffect>>::new();
        for row in source.effective(
            "character_skill_level_to_effects_junctions",
            &["character_skill_key", "level", "effect_key"],
        )? {
            let effect = field(&row, "effect_key");
            let Some(template) = labels.get(&format!("effects_description_{effect}")) else {
                continue;
            };
            let value = row["value"].as_f64().unwrap_or_default() as f32;
            let Some(line) = super::ceo::effect_line(
                template,
                value,
                field(&row, "effect_scope"),
                &labels,
                None,
            ) else {
                continue;
            };
            let (label, scope) = (line.label, line.scope);
            let level = row["level"].as_i64().unwrap_or(1);
            let lines = effects
                .entry((field(&row, "character_skill_key").to_owned(), level))
                .or_default();
            if !lines
                .iter()
                .any(|line| line.label == label && line.scope == scope)
            {
                let (icon, priority) = icons.get(effect).cloned().unwrap_or((None, 0));
                let ability = enables.get(effect).cloned();
                // As in the game, an ability line shows the ability's own icon.
                let icon = ability
                    .as_ref()
                    .and_then(|key| abilities.get(key))
                    .and_then(|ability| ability.icon.clone())
                    .or(icon);
                lines.push(SkillEffect {
                    label,
                    scope,
                    icon,
                    ability,
                    priority,
                });
            }
        }
        // The game lists a skill's effects by their priority.
        for lines in effects.values_mut() {
            lines.sort_by_key(|line| line.priority);
        }
        Ok(effects)
    }

    /// Battle abilities with the details the game's ability card shows.
    fn abilities(&self, source: &Sources, overlays: &[&Pack]) -> Result<BTreeMap<String, Ability>> {
        let mut labels = Localization::new();
        for table in [
            "unit_abilities",
            "unit_ability_types",
            "special_ability_invalid_usage_flags",
            "unit_stat_localisations",
        ] {
            let path = format!("text/db/{table}__.loc");
            labels.extend(
                localization(&self.pack, &path)
                    .or_else(|_| localization(&open_pack(&self.local_en)?, &path))
                    .unwrap_or_default(),
            );
        }
        for pack in overlays {
            let mut files: Vec<_> = pack
                .files()
                .keys()
                .filter(|p| p.ends_with(".loc"))
                .collect();
            files.sort_unstable();
            for path in files {
                labels.extend(localization(pack, path)?.into_iter().filter(|(key, _)| {
                    key.starts_with("unit_abilit")
                        || key.starts_with("special_ability_invalid_usage_flags_")
                        || key.starts_with("unit_stat_localisations_")
                }));
            }
        }
        let text = |key: String| labels.get(&key).filter(|v| !v.trim().is_empty()).cloned();
        let packs: Vec<&Pack> = std::iter::once(self.pack.as_ref())
            .chain(overlays.iter().copied())
            .collect();
        let types: BTreeMap<String, Row> = source
            .effective("unit_ability_types", &["key"])?
            .into_iter()
            .map(|row| (field(&row, "key").to_owned(), row))
            .collect();
        let specials: BTreeMap<String, Row> = source
            .effective("unit_special_abilities", &["key"])?
            .into_iter()
            .map(|row| (field(&row, "key").to_owned(), row))
            .collect();
        let mut phases = BTreeMap::<String, Vec<(i64, String)>>::new();
        for row in source.effective(
            "special_ability_to_special_ability_phase_junctions",
            &["special_ability", "phase"],
        )? {
            phases
                .entry(field(&row, "special_ability").to_owned())
                .or_default()
                .push((
                    row["order"].as_i64().unwrap_or_default(),
                    field(&row, "phase").to_owned(),
                ));
        }
        let phase_rows: BTreeMap<String, Row> = source
            .effective("special_ability_phases", &["id"])?
            .into_iter()
            .map(|row| (field(&row, "id").to_owned(), row))
            .collect();
        let mut stats = BTreeMap::<String, Vec<Row>>::new();
        for row in source.effective("special_ability_phase_stat_effects", &["phase", "stat"])? {
            stats
                .entry(field(&row, "phase").to_owned())
                .or_default()
                .push(row);
        }
        let flag_text = |flag: &str| {
            text(format!(
                "special_ability_invalid_usage_flags_alt_description_{flag}"
            ))
            .map(|label| label.split_whitespace().collect::<Vec<_>>().join(" "))
        };
        let mut flags = BTreeMap::<String, Vec<String>>::new();
        for row in source.effective(
            "special_ability_to_invalid_usage_flags",
            &["special_ability", "invalid_usage_flag"],
        )? {
            let flag = field(&row, "invalid_usage_flag");
            if let Some(label) = flag_text(flag) {
                flags
                    .entry(field(&row, "special_ability").to_owned())
                    .or_default()
                    .push(label);
            }
        }
        // A flag's alternate text names the state the ability needs, so the flags that
        // switch an ability off read as what keeps it on.
        let mut active_while = BTreeMap::<String, Vec<String>>::new();
        for row in source.effective(
            "special_ability_to_auto_deactivate_flags",
            &["special_ability", "deactivate_flag"],
        )? {
            if let Some(label) = flag_text(field(&row, "deactivate_flag")) {
                active_while
                    .entry(field(&row, "special_ability").to_owned())
                    .or_default()
                    .push(label);
            }
        }
        let projectiles: BTreeMap<String, Row> = source
            .effective("projectiles", &["key"])?
            .into_iter()
            .map(|row| (field(&row, "key").to_owned(), row))
            .collect();
        let explosions: BTreeMap<String, Row> = source
            .effective("projectiles_explosions", &["key"])?
            .into_iter()
            .map(|row| (field(&row, "key").to_owned(), row))
            .collect();
        let vortexes: BTreeMap<String, Row> = source
            .effective("battle_vortexs", &["vortex_key"])?
            .into_iter()
            .map(|row| (field(&row, "vortex_key").to_owned(), row))
            .collect();
        let bombardments: BTreeMap<String, Row> = source
            .effective("projectile_bombardments", &["bombardment_key"])?
            .into_iter()
            .map(|row| (field(&row, "bombardment_key").to_owned(), row))
            .collect();
        let mut attributes = BTreeMap::<String, Vec<String>>::new();
        for row in source.effective(
            "special_ability_phase_attribute_effects",
            &["phase", "attribute"],
        )? {
            attributes
                .entry(field(&row, "phase").to_owned())
                .or_default()
                .push(attribute_label(field(&row, "attribute")));
        }
        // The game scales ability damage by the unit size the player battles at.
        let scaling: BTreeMap<String, f64> = source
            .effective("_kv_unit_ability_scaling_rules", &["key"])
            .unwrap_or_default()
            .into_iter()
            .filter_map(|row| Some((field(&row, "key").to_owned(), row["value"].as_f64()?)))
            .collect();
        let (scale, scaled_for) = super::unit_size()
            .and_then(|size| {
                let (key, name) = [
                    ("direct_damage_small", "Small"),
                    ("direct_damage_medium", "Medium"),
                    ("direct_damage_large", "Large"),
                    ("direct_damage_ultra", "Ultra"),
                    ("direct_damage_extreme", "Extreme"),
                ]
                .get(usize::from(size))?;
                Some((*scaling.get(*key)?, *name))
            })
            .map_or((1., None), |(scale, name)| (scale, Some(name)));
        // The game drops the fraction: 150 at Large (×0.75) shows as 112.
        let scaled = |damage: f64| (damage * scale).floor();
        // An area effect's damage shows the unit-size factor applied twice: Peak Breaker's
        // 200 shows as 112 at Large (×0.75 ×0.75).
        let area_scaled = |damage: f64| (damage * scale * scale).floor();
        // A damage figure's label, naming its armour-piercing part when it has one.
        let damage_label = |name: &str, piercing: f64| {
            if piercing > 0. {
                format!("{name} ({piercing} armour-piercing)")
            } else {
                name.to_owned()
            }
        };
        fn add(lines: &mut Vec<String>, line: String) {
            if !lines.contains(&line) {
                lines.push(line);
            }
        }
        // A phase's stat changes, and what else it does, with `suffix` after each stat.
        let phase_effects = |phase: &str,
                             suffix: &str,
                             lines: &mut Vec<(String, String)>,
                             behaviours: &mut Vec<String>| {
            for stat in stats.get(phase).into_iter().flatten() {
                let name = field(stat, "stat");
                let value = stat["value"].as_f64().unwrap_or_default();
                let shown = if field(stat, "how") == "mult" {
                    format!("{:+}%", ((value - 1.) * 100.).round())
                } else if matches!(
                    name,
                    "stat_melee_defence" | "stat_melee_defence_base" | "stat_shield_defence"
                ) {
                    // Melee evasion is a chance, which the game shows in percent.
                    format!("{value:+}%")
                } else {
                    format!("{value:+}")
                };
                let label = text(format!("unit_stat_localisations_onscreen_name_{name}"))
                    .unwrap_or_else(|| {
                        words(
                            name.trim_start_matches("scalar_")
                                .trim_start_matches("stat_"),
                        )
                    });
                lines.push((shown, format!("{label}{suffix}")));
            }
            for label in attributes.get(phase).into_iter().flatten() {
                add(behaviours, format!("{label}{suffix}"));
            }
            let Some(phase) = phase_rows.get(phase) else {
                return;
            };
            let every = phase["hp_change_frequency"]
                .as_f64()
                .filter(|t| *t > 0.)
                .map(|t| format!(" every {t}s"))
                .unwrap_or_default();
            for (column, line) in [
                ("unbreakable", "Unbreakable"),
                ("freeze_fatigue", "Does not tire"),
                ("cant_move", "Cannot move"),
                ("resurrect", "Revives fallen soldiers"),
            ] {
                if phase[column].as_bool() == Some(true) {
                    add(behaviours, format!("{line}{suffix}"));
                }
            }
            if let Some(heal) = phase["heal_amount"].as_i64().filter(|n| *n > 0) {
                add(behaviours, format!("Heals {heal} HP{every}{suffix}"));
            }
            if let Some(damage) = phase["damage_amount"].as_i64().filter(|n| *n > 0) {
                add(behaviours, format!("Deals {damage} damage{every}{suffix}"));
            }
            if let Some(change) = phase["ability_recharge_change"]
                .as_f64()
                .filter(|n| *n != 0.)
            {
                add(behaviours, format!("Ability cooldowns {change:+}s{suffix}"));
            }
            if let Some(ratio) = phase["fatigue_change_ratio"].as_f64().filter(|n| *n != 0.) {
                let line = if ratio < 0. {
                    "Recovers from fatigue"
                } else {
                    "Tires faster"
                };
                add(behaviours, format!("{line}{suffix}"));
            }
            if phase["imbue_ignition"].as_i64().is_some_and(|n| n > 0) {
                add(behaviours, "Attacks set targets on fire".to_owned());
            }
            let contact = field(phase, "imbue_contact");
            if !contact.is_empty() {
                add(behaviours, format!("Attacks inflict {}", words(contact)));
            }
        };
        // What a fired projectile does: its damage, explosion, and effects on hit. `volleys`
        // counts projectiles fired together, as a bombardment drops many at once.
        let projectile_effects = |projectile: &Row,
                                  volleys: i64,
                                  lines: &mut Vec<(String, String)>,
                                  behaviours: &mut Vec<String>| {
            let damage = projectile["damage"].as_i64().unwrap_or_default();
            let piercing = projectile["ap_damage"].as_i64().unwrap_or_default();
            if damage + piercing > 0 {
                let count = volleys
                    * projectile["projectile_number"].as_i64().unwrap_or(1).max(1)
                    * projectile["shots_per_volley"].as_i64().unwrap_or(1).max(1);
                let times = if count > 1 {
                    format!(" × {count}")
                } else {
                    String::new()
                };
                lines.push((
                    format!("{}{times}", damage + piercing),
                    format!("Projectile damage ({piercing} armour-piercing)"),
                ));
            }
            let explosion = explosions.get(field(projectile, "explosion_type"));
            if let Some(explosion) = explosion {
                let damage = scaled(explosion["detonation_damage"].as_f64().unwrap_or_default());
                let piercing = scaled(
                    explosion["detonation_damage_ap"]
                        .as_f64()
                        .unwrap_or_default(),
                );
                if damage + piercing > 0. {
                    let radius = explosion["detonation_radius"].as_f64().unwrap_or_default();
                    let label = damage_label("Explosion Damage", piercing);
                    let label = if radius > 0. {
                        format!("{label}, {radius}m radius")
                    } else {
                        label
                    };
                    lines.push((format!("{}", damage + piercing), label));
                }
                let contact = field(explosion, "contact_phase_effect");
                if !contact.is_empty() {
                    phase_effects(contact, " on hit", lines, behaviours);
                }
            }
            let ignites = projectile["ignition_amount"].as_f64().unwrap_or_default() > 0.
                || explosion
                    .is_some_and(|e| e["ignition_amount"].as_f64().unwrap_or_default() > 0.);
            if ignites {
                add(behaviours, "Sets targets on fire".to_owned());
            }
            let contact = field(projectile, "contact_stat_effect");
            if !contact.is_empty() {
                phase_effects(contact, " on hit", lines, behaviours);
            }
            let deployable = field(projectile, "spawn_deployable_on_impact");
            if !deployable.is_empty() {
                let name = deployable
                    .rsplit_once("deployable_")
                    .map_or(deployable, |(_, name)| name);
                add(
                    behaviours,
                    format!("Leaves {} where it lands", words(name).to_lowercase()),
                );
            }
        };
        // An area effect such as a shockwave: its damage, under `name`, and what it does to
        // those caught in it. Gives the area's radius when it deals damage.
        let vortex_effects = |vortex: &Row,
                              name: &str,
                              lines: &mut Vec<(String, String)>,
                              behaviours: &mut Vec<String>|
         -> Option<f64> {
            let damage = area_scaled(vortex["damage"].as_f64().unwrap_or_default());
            let piercing = area_scaled(vortex["damage_ap"].as_f64().unwrap_or_default());
            let radius = vortex["goal_radius"].as_f64().unwrap_or_default();
            let count = vortex["num_vortexes"].as_i64().unwrap_or(1).max(1);
            if damage + piercing > 0. {
                let times = if count > 1 {
                    format!(" × {count}")
                } else {
                    String::new()
                };
                lines.push((
                    format!("{}{times}", damage + piercing),
                    damage_label(name, piercing),
                ));
            } else if radius > 0. && !field(vortex, "contact_effect").is_empty() {
                let duration = vortex["duration"].as_f64().unwrap_or_default();
                let lasting = if duration > 1. {
                    format!(" for {duration}s")
                } else {
                    String::new()
                };
                add(behaviours, format!("Creates a {radius}m area{lasting}"));
            }
            let contact = field(vortex, "contact_effect");
            if !contact.is_empty() {
                phase_effects(contact, " in the area", lines, behaviours);
            }
            (damage + piercing > 0. && radius > 0.).then_some(radius)
        };
        let mut abilities = BTreeMap::new();
        for row in source.effective("unit_abilities", &["key"])? {
            let key = field(&row, "key");
            let kind_key = field(&row, "type");
            let kind = types.get(kind_key);
            let icon = kind
                .map(|kind| field(kind, "icon_path").to_owned())
                .filter(|path| !path.is_empty())
                .and_then(|path| locate(&packs, path));
            let special = specials.get(key);
            let mut order = phases.remove(key).unwrap_or_default();
            order.sort();
            let mut lines = Vec::new();
            let mut behaviours = Vec::new();
            let mut affects_allies = false;
            let mut affects_enemies = false;
            let mut stages = Vec::new();
            let mut start = 0.;
            for (_, phase) in &order {
                let row = phase_rows.get(phase);
                if let Some(row) = row {
                    affects_allies |= row["affects_allies"].as_bool() == Some(true);
                    affects_enemies |= row["affects_enemies"].as_bool() == Some(true);
                }
                if order.len() == 1 {
                    phase_effects(phase, "", &mut lines, &mut behaviours);
                    continue;
                }
                // Phases run one after another, each replacing the last.
                let mut stage = Stage {
                    start,
                    duration: row
                        .and_then(|row| row["duration"].as_f64())
                        .filter(|t| *t > 0.),
                    stats: Vec::new(),
                    behaviours: Vec::new(),
                };
                phase_effects(phase, "", &mut stage.stats, &mut stage.behaviours);
                start += stage.duration.unwrap_or_default();
                stages.push(stage);
            }
            // A last phase with no length of its own runs until the ability ends.
            if let Some(last) = stages.last_mut()
                && last.duration.is_none()
                && let Some(total) = special
                    .and_then(|s| s["active_time"].as_f64())
                    .filter(|t| *t > last.start)
            {
                last.duration = Some(total - last.start);
            }
            if let Some(special) = special {
                if let Some(cost) = special["hp_cost"].as_i64().filter(|n| *n > 0) {
                    let cost = if special["hp_cost_is_percentage"].as_bool() == Some(true) {
                        format!("{cost}% of own health")
                    } else {
                        format!("{cost} of own health")
                    };
                    add(&mut behaviours, format!("Costs {cost}"));
                }
                if let Some(chance) = special["miscast_chance"].as_f64().filter(|n| *n > 0.) {
                    add(&mut behaviours, format!("{chance}% chance to miscast"));
                }
            }
            // Attack abilities do their work through a projectile, a barrage of them, or an
            // area effect.
            let mut area_radius = None;
            if let Some(special) = special {
                if let Some(projectile) = projectiles.get(field(special, "activated_projectile")) {
                    projectile_effects(projectile, 1, &mut lines, &mut behaviours);
                }
                if let Some(bombardment) = bombardments.get(field(special, "bombardment"))
                    && let Some(projectile) = projectiles.get(field(bombardment, "projectile_type"))
                {
                    let count = bombardment["num_projectiles"].as_i64().unwrap_or(1).max(1);
                    projectile_effects(projectile, count, &mut lines, &mut behaviours);
                }
                if let Some(vortex) = vortexes.get(field(special, "vortex")) {
                    // A splash attack's area is the blow landing around the hero, which the
                    // game's card calls its splash damage.
                    let splash = kind_key.contains("splash")
                        || text(format!("unit_ability_types_onscreen_name_{kind_key}"))
                            .is_some_and(|kind| kind.to_lowercase().contains("splash"));
                    let name = if splash {
                        "Splash Damage"
                    } else {
                        "Area Damage"
                    };
                    area_radius = vortex_effects(vortex, name, &mut lines, &mut behaviours);
                }
                // Hero attacks such as Rage of Lü Bu hit everyone around them. The game's
                // card shows the area's damage when there is one; the splash attack's own
                // figure is the force of the blow, shown only when nothing else says how
                // hard it hits.
                if let Some(power) = special["splash_attack_damage"].as_f64().filter(|n| *n > 0.)
                    && !lines.iter().any(|(_, label)| label.contains("Damage"))
                {
                    lines.push((scaled(power).to_string(), "Splash attack power".to_owned()));
                }
            }
            let damage_scaled_for = scaled_for.filter(|_| {
                scale != 1.
                    && lines.iter().any(|(_, label)| {
                        label == "Splash attack power"
                            || label.starts_with("Splash Damage")
                            || label.starts_with("Area Damage")
                            || label.starts_with("Explosion Damage")
                    })
            });
            let mut affects = Vec::new();
            if special.is_some_and(|s| s["affect_self"].as_bool() == Some(true)) {
                affects.push("Self");
            }
            if affects_allies {
                affects.push("Allies");
            }
            if affects_enemies {
                affects.push("Enemies");
            }
            let duration = special
                .and_then(|s| s["active_time"].as_f64())
                .filter(|t| *t > 0.)
                .or_else(|| {
                    // A single phase's length, or all the phases' together when each has one.
                    let lengths: Option<Vec<f64>> = order
                        .iter()
                        .map(|(_, phase)| {
                            phase_rows
                                .get(phase)
                                .and_then(|p| p["duration"].as_f64())
                                .filter(|t| *t > 0.)
                        })
                        .collect();
                    lengths
                        .map(|lengths| lengths.iter().sum())
                        .filter(|t| *t > 0.)
                });
            abilities.insert(
                key.to_owned(),
                Ability {
                    title: text(format!("unit_abilities_onscreen_name_{key}"))
                        .unwrap_or_else(|| words(key)),
                    kind: text(format!("unit_ability_types_onscreen_name_{kind_key}"))
                        .unwrap_or_default(),
                    icon,
                    conditions: flags.remove(key).unwrap_or_default(),
                    active_while: active_while.remove(key).unwrap_or_default(),
                    stats: lines,
                    duration,
                    cooldown: special
                        .and_then(|s| s["recharge_time"].as_f64())
                        .filter(|t| *t > 0.),
                    uses: special
                        .and_then(|s| s["num_uses"].as_i64())
                        .filter(|uses| *uses > 0),
                    passive: special
                        .and_then(|s| s["passive"].as_bool())
                        .unwrap_or(false),
                    description: text(format!("unit_abilities_tooltip_text_{key}")),
                    effect_range: special
                        .and_then(|s| s["effect_range"].as_f64())
                        .filter(|r| *r > 0.)
                        .or(area_radius),
                    cast_range: special
                        .and_then(|s| s["target_intercept_range"].as_f64())
                        .filter(|r| *r > 0.),
                    targets: special
                        .map(|s| {
                            [
                                ("target_self", "Self"),
                                ("target_friends", "Allies"),
                                ("target_enemies", "Enemies"),
                                ("target_ground", "Ground"),
                            ]
                            .into_iter()
                            .filter(|(column, _)| s[*column].as_bool() == Some(true))
                            .map(|(_, label)| label)
                            .collect()
                        })
                        .unwrap_or_default(),
                    // A negative count means every unit in range, which only says something
                    // when the ability reaches that side over an area.
                    affected: (
                        special
                            .and_then(|s| s["num_effected_friendly_units"].as_i64())
                            .filter(|n| *n > 0 || (*n < 0 && affects_allies)),
                        special
                            .and_then(|s| s["num_effected_enemy_units"].as_i64())
                            .filter(|n| *n > 0 || (*n < 0 && affects_enemies)),
                    ),
                    affects,
                    behaviours,
                    stages,
                    damage_scaled_for,
                },
            );
        }
        Ok(abilities)
    }
}

/// A battle attribute an ability grants, in plain words.
fn attribute_label(attribute: &str) -> String {
    match attribute {
        "berserk_forced" => "Goes berserk",
        "cant_run" => "Cannot run",
        "causes_fear" => "Causes fear",
        "causes_terror" => "Causes terror",
        "charge_negation_vs_large" => "Stops cavalry charges",
        "charge_reflector" => "Braced against charges",
        "charge_reflector_vs_large" => "Braced against cavalry charges",
        "disciplined" => "Disciplined",
        "fatigue_immune" => "Immune to fatigue",
        "hidden_by_ability" => "Hidden from the enemy",
        "ignore_forest_penalties" => "No forest penalties",
        "ignore_ground_move_mod" => "Ignores terrain slowdown",
        "immune_to_psychology" => "Immune to morale effects",
        "invincible" => "Invincible",
        "mighty_knockback" => "Knocks enemies back",
        "snipe" => "Stays hidden while shooting",
        "stalk" => "Moves while hidden",
        "unbreakable" => "Unbreakable",
        "unruly" => "Unruly",
        "unspottable" => "Cannot be spotted",
        other => return words(other),
    }
    .to_owned()
}

/// The last pack (overlays win) that holds `path`, with its index.
fn locate(packs: &[&Pack], path: String) -> Option<(usize, String)> {
    packs
        .iter()
        .enumerate()
        .filter(|(_, pack)| pack.file(&path, false).is_some())
        .last()
        .map(|(index, _)| (index, path))
}

fn usable(tree: &Preset, mode: Mode) -> bool {
    available(&tree.row, mode) && tree.nodes(mode).any(Node::visible)
}

impl SkillCatalog {
    pub fn presets(&self, mode: Mode) -> impl Iterator<Item = &Preset> {
        self.presets.iter().filter(move |p| usable(p, mode))
    }

    pub fn default_preset(&self, subtype: &str, mode: Mode) -> Option<&Preset> {
        self.presets(mode).find(|p| {
            self.defaults
                .get(&(subtype.into(), mode.key()))
                .is_some_and(|key| key == p.key())
        })
    }

    /// A skill's effects at a level, falling back to its first level.
    pub fn effects_at(&self, skill: &str, level: i64) -> &[SkillEffect] {
        self.effects
            .get(&(skill.to_owned(), level.max(1)))
            .or_else(|| self.effects.get(&(skill.to_owned(), 1)))
            .map_or(&[], Vec::as_slice)
    }

    pub fn preset(&self, key: &str, mode: Mode) -> Option<&Preset> {
        self.presets(mode).find(|p| p.key() == key)
    }

    pub fn choices<'a>(
        &'a self,
        preset: &'a Preset,
        node: &'a Node,
        project: Option<&'a SkillTree>,
        mode: Mode,
        starting_rank: u8,
    ) -> impl Iterator<Item = (&'a str, &'a Skill)> {
        let used: BTreeSet<&str> = preset
            .nodes(mode)
            .filter(|other| other.key() != node.key())
            .map(|other| other.chosen(project))
            .collect();
        let reachable = self.reachable(preset, project, mode, Some(node.key()));
        self.available_skills[mode.index()]
            .iter()
            .filter_map(move |key| {
                let skill = self.skills.get(key)?;
                (!used.contains(key.as_str())
                    && Self::swap_issue(node, project, skill, starting_rank, &reachable).is_none())
                .then_some((key.as_str(), skill))
            })
    }

    // At maximum rank, start with the skills the campaign grants and follow every
    // available path. A node under consideration may use any otherwise valid skill.
    fn reachable<'a>(
        &self,
        preset: &'a Preset,
        project: Option<&SkillTree>,
        mode: Mode,
        edited_node: Option<&str>,
    ) -> BTreeSet<&'a str> {
        self.reachable_in_order(preset, project, mode, edited_node)
            .into_iter()
            .collect()
    }

    /// [`Self::reachable`], the starting nodes first and then each node in the order the
    /// tree opens up, the nodes nearest the start first.
    fn reachable_in_order<'a>(
        &self,
        preset: &'a Preset,
        project: Option<&SkillTree>,
        mode: Mode,
        edited_node: Option<&str>,
    ) -> Vec<&'a str> {
        let rules = preset.prerequisites(mode);
        let mut order: Vec<_> = preset
            .nodes(mode)
            .filter(|node| node.starting_points(project) > 0)
            .map(Node::key)
            .collect();
        let mut learned: BTreeSet<_> = order.iter().copied().collect();
        loop {
            let next: Vec<_> = preset
                .nodes(mode)
                .filter(|node| {
                    !learned.contains(node.key())
                        && (edited_node == Some(node.key())
                            || self
                                .skills
                                .get(node.chosen(project))
                                .is_some_and(|skill| skill.rank < i64::from(MAX_RANK)))
                        && rules.get(node.key()).is_none_or(|rule| rule.met(&learned))
                })
                .map(Node::key)
                .collect();
            if next.is_empty() {
                return order;
            }
            learned.extend(next.iter().copied());
            order.extend(next);
        }
    }

    fn swap_issue(
        node: &Node,
        project: Option<&SkillTree>,
        skill: &Skill,
        starting_rank: u8,
        reachable: &BTreeSet<&str>,
    ) -> Option<&'static str> {
        let points = node.starting_points(project);
        if skill.levels < points {
            Some("the skill has fewer levels than the slot's starting points")
        } else if skill.rank >= i64::from(MAX_RANK) {
            Some("the skill's rank requirement exceeds the campaign maximum")
        } else if points > 0 && skill.rank >= i64::from(starting_rank) {
            Some("the character's starting rank is below the skill's requirement")
        } else if !reachable.contains(node.key()) {
            Some("the slot cannot be unlocked through this tree's linked prerequisites")
        } else {
            None
        }
    }

    /// The skills a character holds at the campaign's maximum rank: the starting nodes,
    /// then the nodes the tree's links reach, nearest the start first, each at its
    /// highest level, for as long as the preset's free points and every point the ranks
    /// award last. A tree with more levels than that stops where the points run out.
    pub fn fully_learned<'a>(
        &'a self,
        preset: &'a Preset,
        project: Option<&'a SkillTree>,
        mode: Mode,
    ) -> Vec<(&'a Node, &'a str, i64)> {
        let nodes: BTreeMap<_, _> = preset.nodes(mode).map(|node| (node.key(), node)).collect();
        let free: i64 = nodes.values().map(|node| node.points()).sum();
        let awarded = self.rank_points.get(&MAX_RANK).copied().unwrap_or_default();
        let mut points = free.max(0) + i64::from(awarded);
        let mut learned = Vec::new();
        for key in self.reachable_in_order(preset, project, mode, None) {
            let node = nodes[key];
            if !node.visible() && node.starting_points(project) == 0 {
                continue;
            }
            let skill = node.chosen(project);
            let levels = self.skills.get(skill).map_or(0, |s| s.levels);
            let starting = node.starting_points(project);
            // Starting points are granted whatever the budget; the rest are bought.
            let level = levels.max(starting).min(starting.max(points));
            points -= level;
            if level > 0 {
                learned.push((node, skill, level));
            }
        }
        learned
    }

    pub fn resolve(&self, project: &SkillTree, mode: Mode, starting_rank: u8) -> Result<&Preset> {
        let preset = self.preset(&project.preset, mode).with_context(|| {
            format!(
                "Skill tree {} is unavailable in {}. Choose a preset from the selected campaign.",
                project.preset,
                mode.label()
            )
        })?;
        for key in project.starting_points.keys() {
            let node = preset
                .nodes(mode)
                .find(|node| node.key() == key)
                .with_context(|| {
                    format!(
                        "Starting skill slot {key} is unavailable in {}.",
                        mode.label()
                    )
                })?;
            let skill = self
                .skills
                .get(node.chosen(Some(project)))
                .context("Unknown starting skill")?;
            ensure!(
                node.starting_points(Some(project)) <= skill.levels,
                "The starting skill {} has too many points.",
                skill.title
            );
        }
        if project.replacements.is_empty() {
            return Ok(preset);
        }
        let reachable = self.reachable(preset, Some(project), mode, None);
        for (key, skill) in &project.replacements {
            let node = preset
                .nodes(mode)
                .find(|n| n.visible() && n.key() == key)
                .with_context(|| {
                    format!(
                        "Skill slot {key} is unavailable in {}. Reset or choose the tree again.",
                        mode.label()
                    )
                })?;
            if node.skill() == skill {
                continue;
            }
            let chosen = self
                .skills
                .get(skill)
                .filter(|_| self.available_skills[mode.index()].contains(skill))
                .with_context(|| format!("Skill {skill} is unavailable in {}.", mode.label()))?;
            ensure!(
                !preset
                    .nodes(mode)
                    .any(|other| other.key() != key && other.chosen(Some(project)) == skill),
                "{} is already used elsewhere in this {} tree.",
                chosen.title,
                mode.label(),
            );
            if let Some(reason) =
                Self::swap_issue(node, Some(project), chosen, starting_rank, &reachable)
            {
                anyhow::bail!(
                    "Cannot place {} in {} slot {key}: {reason}.",
                    chosen.title,
                    mode.label()
                );
            }
        }
        Ok(preset)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;

    fn row(value: serde_json::Value) -> Row {
        value.as_object().unwrap().clone()
    }

    pub(crate) fn fixture() -> SkillCatalog {
        let nodes = [
            ("starter", 1, "", 1, false),
            ("branch", 0, "", 2, false),
            ("extra", 0, "romance", 0, false),
            ("isolated", 0, "", 1, true),
            ("isolated_child", 0, "", 1, false),
            ("backtrack", 0, "", 1, true),
        ]
        .map(|(key, starting, mode, minimum, can_use_children)| Node {
            row: row(json!({
                "key": key,
                "character_skill_key": key,
                "points_on_creation": starting,
                "game_mode": mode,
                "visible_in_ui": true,
                "required_num_parents": minimum,
                "can_meet_parent_requirment_with_children": can_use_children,
            })),
        });
        let links = [
            ("extra", "branch"),
            ("starter", "branch"),
            ("isolated", "isolated_child"),
            ("backtrack", "starter"),
        ]
        .map(|(parent, child)| {
            row(json!({
                "parent_key": parent,
                "child_key": child,
                "link_type": "SUBSET_REQUIRED",
            }))
        });
        let skills: BTreeMap<_, _> = nodes
            .iter()
            .map(|node| (node.skill(), 0))
            .chain([("replace_at_rank_two", 1), ("beyond_max_rank", 10)])
            .map(|(key, rank)| {
                (
                    key.into(),
                    Skill {
                        title: key.into(),
                        description: String::new(),
                        icon: None,
                        rank,
                        levels: 1,
                        unique_to: None,
                    },
                )
            })
            .collect();
        SkillCatalog {
            presets: vec![Preset {
                row: row(json!({"key": "preset"})),
                title: "Test preset".into(),
                class: "Champion",
                nodes: nodes.into(),
                links: links.into(),
            }],
            available_skills: std::array::from_fn(|_| skills.keys().cloned().collect()),
            skills,
            effects: BTreeMap::new(),
            abilities: BTreeMap::new(),
            defaults: BTreeMap::new(),
            rank_points: (1..=10).map(|rank| (rank, rank - 1)).collect(),
        }
    }

    /// A free root, then a chain of two nodes that each need the one before, listed
    /// parent first.
    pub(crate) fn chain_fixture() -> SkillCatalog {
        let nodes = [("root", 1), ("parent", 0), ("child", 0)].map(|(key, starting)| Node {
            row: row(json!({
                "key": key,
                "character_skill_key": key,
                "points_on_creation": starting,
                "game_mode": "",
                "visible_in_ui": true,
                "required_num_parents": 1,
                "can_meet_parent_requirment_with_children": false,
            })),
        });
        let links = [("root", "parent"), ("parent", "child")].map(|(parent, child)| {
            row(json!({
                "parent_key": parent,
                "child_key": child,
                "link_type": "SUBSET_REQUIRED",
            }))
        });
        let skills: BTreeMap<_, _> = nodes
            .iter()
            .map(|node| {
                (
                    node.skill().to_owned(),
                    Skill {
                        title: node.skill().into(),
                        description: String::new(),
                        icon: None,
                        rank: 0,
                        levels: 1,
                        unique_to: None,
                    },
                )
            })
            .collect();
        SkillCatalog {
            presets: vec![Preset {
                row: row(json!({"key": "preset"})),
                title: "Chain preset".into(),
                class: "Champion",
                nodes: nodes.into(),
                links: links.into(),
            }],
            available_skills: std::array::from_fn(|_| skills.keys().cloned().collect()),
            skills,
            effects: BTreeMap::new(),
            abilities: BTreeMap::new(),
            defaults: BTreeMap::new(),
            rank_points: (1..=10).map(|rank| (rank, rank - 1)).collect(),
        }
    }

    #[test]
    fn lv10_view_learns_only_what_the_ranks_pay_for() {
        let mut catalog = fixture();
        let preset = catalog.preset("preset", Mode::Historical).unwrap();
        let learned = |catalog: &SkillCatalog| -> Vec<String> {
            catalog
                .fully_learned(preset, None, Mode::Historical)
                .into_iter()
                .map(|(node, ..)| node.key().to_owned())
                .collect()
        };
        assert_eq!(learned(&catalog), ["starter", "backtrack"]);
        catalog.rank_points.insert(MAX_RANK, 0);
        let preset = catalog.preset("preset", Mode::Historical).unwrap();
        assert_eq!(
            catalog
                .fully_learned(preset, None, Mode::Historical)
                .into_iter()
                .map(|(node, ..)| node.key())
                .collect::<Vec<_>>(),
            ["starter"]
        );
    }

    #[test]
    fn picker_and_export_use_the_same_rank_and_link_checks() {
        let catalog = fixture();
        let preset = &catalog.presets[0];
        for (slot, mode, rank, check) in [
            ("starter", Mode::Romance, 1, Some("starting rank")),
            ("starter", Mode::Romance, 2, None),
            ("branch", Mode::Romance, 1, None),
            ("branch", Mode::Historical, 1, Some("linked prerequisites")),
            ("backtrack", Mode::Historical, 1, None),
            ("isolated", Mode::Romance, 1, Some("linked prerequisites")),
        ] {
            let node = preset.nodes(mode).find(|node| node.key() == slot).unwrap();
            let replacement = "replace_at_rank_two";
            let options = catalog
                .choices(preset, node, None, mode, rank)
                .map(|(key, _)| key)
                .collect::<BTreeSet<_>>();
            assert!(!options.contains("beyond_max_rank"));
            assert_eq!(
                options.contains(replacement),
                check.is_none(),
                "{slot} {mode:?}"
            );
            let project = SkillTree {
                preset: "preset".into(),
                replacements: BTreeMap::from([(slot.into(), replacement.into())]),
                starting_points: BTreeMap::new(),
            };
            let result = catalog.resolve(&project, mode, rank);
            if let Some(message) = check {
                assert!(result.err().unwrap().to_string().contains(message));
            } else {
                assert!(result.is_ok(), "{slot} {mode:?}");
            }
        }
    }
}
