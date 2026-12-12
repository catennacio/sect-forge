use super::{catalog::filter_menu, ui_length};
use std::collections::{BTreeMap, BTreeSet};

use gpui::{Context, Div, ObjectFit, WeakEntity, Window, div, prelude::*, px, rgb};

use crate::{
    config::CLASSES,
    game::{Equipment, EquipmentCatalog, EquipmentMode, EquipmentSet, WeaponType},
};

use super::{
    Editor, GOLD, JADE, MUTED, PAPER, RARITIES, body, caption, col, control, picture, row_ui,
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum ClassFilter {
    #[default]
    Current,
    All,
    Element(&'static str),
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum RarityFilter {
    #[default]
    All,
    NonUnique,
    Only(&'static str),
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct EquipmentFilters {
    class: ClassFilter,
    weapon_type: Option<WeaponType>,
    pub(super) mode: Option<EquipmentMode>,
    rarity: RarityFilter,
    removable: Option<bool>,
    equippable_only: bool,
}

impl EquipmentFilters {
    /// Show only items the edited character's class can equip.
    pub(super) fn eligible_only(&mut self) {
        self.class = ClassFilter::Current;
        self.equippable_only = true;
    }

    pub(super) fn matches(&self, item: &Equipment, current_class: &str, signature: bool) -> bool {
        let class_matches = match self.class {
            ClassFilter::Current => item.supports_class(current_class) || signature,
            ClassFilter::All => true,
            ClassFilter::Element(element) => item.supports_class(element),
        };
        let rarity_matches = match self.rarity {
            RarityFilter::All => true,
            RarityFilter::NonUnique => item.rarity != "unique",
            RarityFilter::Only(rarity) => item.rarity == rarity,
        };
        class_matches
            && rarity_matches
            && item
                .weapon_type
                .is_none_or(|kind| self.weapon_type.is_none_or(|wanted| wanted == kind))
            && self.mode.is_none_or(|mode| item.modes.includes(mode))
            && self
                .removable
                .is_none_or(|removable| item.removable == removable)
            && (!self.equippable_only || item.fits(current_class) || signature)
    }
}

impl Editor {
    pub(super) fn equipment_filter_bar(
        &self,
        catalog: &EquipmentCatalog,
        cx: &mut Context<Self>,
    ) -> Div {
        let filters = self.equipment_filters;
        let mut classes = vec![
            (ClassFilter::Current, "This character"),
            (ClassFilter::All, "All classes"),
        ];
        classes.extend(CLASSES.map(|(key, name, ..)| {
            (
                ClassFilter::Element(key.trim_start_matches("3k_general_")),
                name,
            )
        }));
        let mut rarities = vec![
            (RarityFilter::All, "All rarities"),
            (RarityFilter::NonUnique, "Non-unique"),
        ];
        rarities.extend(RARITIES.map(|(key, name, _)| (RarityFilter::Only(key), name)));
        row_ui()
            .gap_3()
            .items_end()
            .flex_wrap()
            .child(filter_menu(
                "Class",
                classes,
                filters.class,
                |this, v| this.equipment_filters.class = v,
                cx,
            ))
            .when(self.slot == "weapon", |row| {
                let mut types: BTreeSet<_> =
                    catalog.values().filter_map(|i| i.weapon_type).collect();
                // Keep a filter removable even if the user changes to a campaign without that type.
                types.extend(filters.weapon_type);
                let mut choices = vec![(None, "All weapon types")];
                choices.extend(types.into_iter().map(|kind| (Some(kind), kind.label())));
                row.child(filter_menu(
                    "Weapon type",
                    choices,
                    filters.weapon_type,
                    |editor, kind| editor.equipment_filters.weapon_type = kind,
                    cx,
                ))
            })
            .child(filter_menu(
                "Game mode",
                vec![
                    (None, "All modes"),
                    (Some(EquipmentMode::Romance), "Romance"),
                    (Some(EquipmentMode::Records), "Records"),
                    (Some(EquipmentMode::Dynasty), "Dynasty"),
                ],
                filters.mode,
                |this, v| this.equipment_filters.mode = v,
                cx,
            ))
            .child(filter_menu(
                "Rarity",
                rarities,
                filters.rarity,
                |this, v| this.equipment_filters.rarity = v,
                cx,
            ))
            .child(filter_menu(
                "Binding",
                vec![
                    (None, "Any binding"),
                    (Some(true), "Removable"),
                    (Some(false), "Locked when equipped"),
                ],
                filters.removable,
                |this, v| this.equipment_filters.removable = v,
                cx,
            ))
            .child(
                control("gear-equippable", filters.equippable_only)
                    .h(ui_length(28.))
                    .child(if filters.equippable_only {
                        "✓ Can equip"
                    } else {
                        "Can equip"
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.equipment_filters.equippable_only =
                            !this.equipment_filters.equippable_only;
                        this.set_results_page(0);
                        cx.notify();
                    })),
            )
    }

    pub(super) fn equipped_set_summaries(
        &self,
        catalog: &EquipmentCatalog,
        worn: &BTreeMap<String, String>,
        cx: &mut Context<Self>,
    ) -> Vec<Div> {
        equipped_sets(worn, catalog)
            .into_iter()
            .map(|set| self.equipped_set(set, catalog, worn, cx))
            .collect()
    }

    fn equipped_set(
        &self,
        set: &EquipmentSet,
        catalog: &EquipmentCatalog,
        worn: &BTreeMap<String, String>,
        cx: &mut Context<Self>,
    ) -> Div {
        let character = self.character();
        let missing = set.missing_from_loadout(worn);
        let count = (set.members.len() - missing.len()) as u32;
        let next = set.bonuses.iter().find(|bonus| bonus.pieces > count);
        let status = next.map_or_else(
            || "Full bonus active".to_owned(),
            |b| format!("{} more for the {}-piece bonus", b.pieces - count, b.pieces),
        );
        col()
            .gap_1()
            .pt_2()
            .border_t_1()
            .border_color(rgb(super::LINE))
            .child(
                row_ui()
                    .items_center()
                    .gap_2()
                    .flex_wrap()
                    .child(body(set.title.clone()).text_color(rgb(GOLD)))
                    .child(caption(format!(
                        "{count}/{} pieces · {status}",
                        set.members.len()
                    ))),
            )
            .children(set.bonuses.iter().map(|bonus| {
                let active = count >= bonus.pieces;
                let prefix = if active { "✓ " } else { "" };
                caption(format!(
                    "{prefix}{}-piece bonus · {}",
                    bonus.pieces,
                    bonus.effects.join(" · ")
                ))
                .text_color(rgb(if active { JADE } else { MUTED }))
            }))
            .when(!missing.is_empty(), |section| {
                section.child(
                    row_ui()
                        .items_center()
                        .gap_2()
                        .flex_wrap()
                        .child(caption(if next.is_some() {
                            "Missing pieces"
                        } else {
                            "Other set pieces"
                        }))
                        .children(missing.into_iter().map(|(key, name)| {
                            let Some(item) = catalog.get(key) else {
                                return body(name.clone()).into_any_element();
                            };
                            let slot = item.slot;
                            let title = name.clone();
                            let reveal_all = !self.equipment_filters.matches(
                                item,
                                character.element(),
                                self.historical_donor()
                                    .is_some_and(|donor| donor.permits_gear(&key, item)),
                            );
                            control(format!("find-{}-{key}", set.key), false)
                                .h_auto()
                                .py_1()
                                .child(format!("Find {name} · {}", slot_title(slot)))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.slot = slot;
                                    if reveal_all {
                                        this.equipment_filters = EquipmentFilters {
                                            class: ClassFilter::All,
                                            ..Default::default()
                                        };
                                    }
                                    this.clear_search(window, cx);
                                    this.search.update(cx, |input, cx| {
                                        input.set_value(title.clone(), window, cx)
                                    });
                                    cx.notify();
                                }))
                                .into_any_element()
                        })),
                )
            })
    }
}

/// Hover card with an equipped item's stats, set bonuses and description.
#[derive(Clone)]
pub(super) struct EquipmentTooltip {
    editor: WeakEntity<Editor>,
    key: String,
    /// The loadout of the character wearing the item, which decides which sets light up.
    worn: std::rc::Rc<BTreeMap<String, String>>,
}

impl EquipmentTooltip {
    pub(super) fn new(
        editor: WeakEntity<Editor>,
        key: String,
        worn: std::rc::Rc<BTreeMap<String, String>>,
    ) -> Self {
        Self { editor, key, worn }
    }
}

impl Render for EquipmentTooltip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(editor) = self.editor.upgrade() else {
            return super::hover_card::frame().w(ui_length(360.));
        };
        item_details(editor.read(cx), &self.key, &self.worn, None)
    }
}

/// The equipped item for `slot`, shown in full beside the item cards.
pub(super) fn selection_panel_for(
    editor: &Editor,
    slot: &str,
    worn: &std::collections::BTreeMap<String, String>,
    cx: &mut Context<Editor>,
) -> super::skill_editor::SelectionPanel {
    let equipped = worn.get(slot).map(String::as_str);
    let inspecting = editor
        .inspecting
        .as_deref()
        .filter(|k| Some(*k) != equipped);
    let key = inspecting.or(equipped);
    let catalog = editor.equipment_catalog().ok();
    // Above a previewed item: Equip, when the character can wear it, and a way back to the
    // equipped item.
    let buttons = inspecting
        .and_then(|k| Some((k, catalog?.get(k)?)))
        .map(|(key, item)| {
            use gpui_component::button::{Button, ButtonVariants};
            let wearable = editor
                .equip_issue(key, item, editor.character().element())
                .is_none();
            let (key, slot) = (key.to_owned(), slot.to_owned());
            row_ui()
                .gap_2()
                .flex_wrap()
                .when(wearable, |row| {
                    row.child(Button::new("equip-item").primary().label("Equip").on_click(
                        cx.listener(move |s, _, _, cx| {
                            s.character_mut()
                                .starting_ancillaries
                                .insert(slot.clone(), key.clone());
                            s.inspecting = None;
                            s.edited(cx);
                        }),
                    ))
                })
                .child(
                    super::action_button("back-equipped", cx)
                        .label("Show equipped item")
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.inspecting = None;
                            cx.notify();
                        })),
                )
        });
    let contents = match key.and_then(|k| Some((k, catalog?.get(k)?))) {
        Some((key, item)) => col()
            .gap_2()
            .when_some(buttons, |c, buttons| c.child(buttons))
            .when_some(
                item.armour_model_note(editor.equipment_filters.mode),
                |c, n| c.child(body(n).text_color(rgb(JADE))),
            )
            .child(item_details(editor, key, worn, Some(cx.weak_entity())))
            .children(
                item.sets
                    .iter()
                    .map(|set| super::equipment_set_lines(set, worn)),
            ),
        None => div().child(body("Nothing equipped in this slot.")),
    };
    let detail = inspecting.map(|_| {
        let name = equipped
            .and_then(|k| catalog?.get(k))
            .map_or("None", |i| i.title.as_str());
        format!("Equipped · {name}")
    });
    super::skill_editor::selection_panel(
        "selected-item",
        if inspecting.is_some() {
            "ITEM PREVIEW"
        } else {
            "EQUIPPED ITEM"
        },
        detail,
        contents,
    )
}

/// An item as the game's item card shows it. `wide` fills the container instead of a
/// hover card's width.
/// `panel` is the editor when the card fills the preview panel, where hovering an ability
/// shows its card; a hover card has none and is the narrow width.
pub(super) fn item_details(
    editor: &Editor,
    key: &str,
    worn: &BTreeMap<String, String>,
    panel: Option<WeakEntity<Editor>>,
) -> Div {
    let wide = panel.is_some();
    use super::hover_card::{FLAVOUR, divider, frame, game_effect_lines};
    let card = frame().gap_2();
    let card = if wide {
        card.w_full()
    } else {
        card.w(ui_length(360.))
    };
    {
        let Some(catalog) = editor.equipment_catalog().ok() else {
            return card;
        };
        let Some(item) = catalog.get(key) else {
            return card;
        };
        let (rarity, tone) = RARITIES
            .iter()
            .find(|(raw, ..)| *raw == item.rarity)
            .map_or(("", PAPER), |(_, label, tone)| (*label, *tone));
        let art = editor.catalog_art(item.art.0, &item.art.1);
        // The slot and class line ("Armour: Vanguard") is the small icon beside the name.
        let is_slot_line = |line: &&crate::game::EffectLine| {
            line.icon
                .as_ref()
                .is_some_and(|(_, path)| path.contains("3k_ceo_subcategory_"))
        };
        let slot_icon = item
            .stats
            .lines
            .iter()
            .find(is_slot_line)
            .and_then(|line| line.icon.as_ref())
            .and_then(|(index, path)| editor.catalog_art(*index, path));
        let title_tone = if item.rarity == "unique" {
            SET_GREEN
        } else {
            tone
        };
        // As in the game: rarity, name in the rarity's colour, a large ringed image, base
        // stats with bars, each effect with its icon, sets, then the description.
        let mode = if wide {
            editor.equipment_filters.mode
        } else {
            None
        };
        // One campaign's stats, as the game shows: Records when the picker is filtered to
        // it, otherwise Romance, or whichever the item has.
        let records_shown = item.stats.records.is_some()
            && (mode == Some(EquipmentMode::Records) || item.stats.battle.is_empty());
        // Effects that grant a battle ability show the ability itself, as in the game.
        let skills = editor.skill_catalog().ok();
        fn ability_of<'a>(
            line: &'a crate::game::EffectLine,
            skills: Option<&'a crate::game::skills::SkillCatalog>,
        ) -> Option<(&'a str, &'a crate::game::skills::Ability)> {
            let key = line.ability.as_deref()?;
            Some((key, skills?.abilities.get(key)?))
        }
        let mut abilities = item
            .stats
            .lines
            .iter()
            .filter_map(|line| ability_of(line, skills))
            .peekable();
        fn stats_of(item: &crate::game::Equipment, records: bool) -> &[String] {
            match &item.stats.records {
                Some(stats) if records => stats,
                _ => &item.stats.battle,
            }
        }
        card.child(
            col()
                .gap_1()
                .when(!rarity.is_empty(), |title| {
                    title.child(
                        caption(rarity.to_uppercase())
                            .text_size(ui_length(super::TEXT_SMALL))
                            .text_color(rgb(PAPER)),
                    )
                })
                .child(
                    // The slot icon in its own column, the name and owner lined up beside it.
                    row_ui()
                        .gap_2()
                        .items_center()
                        .when_some(slot_icon, |title, icon| {
                            title.child(div().size(ui_length(44.)).flex_shrink_0().child(picture(
                                Some(icon),
                                "",
                                ObjectFit::Contain,
                            )))
                        })
                        .child(
                            col()
                                .min_w_0()
                                .child(
                                    body(item.title.to_uppercase())
                                        .text_size(ui_length(super::TEXT_NAME))
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .text_color(rgb(title_tone)),
                                )
                                .when_some(item.owner.as_ref(), |title, owner| {
                                    title.child(caption(owner.clone()).text_color(rgb(GOLD)))
                                }),
                        ),
                ),
        )
        .child(divider())
        .child(
            // The same badge as on the sheet, larger: art over a ring of matching weight.
            row_ui()
                .w_full()
                .justify_center()
                .py_4()
                .child(super::attribute_preview::item_badge(
                    art,
                    (if wide { 68. } else { 110. }) * editor.text_size.factor(),
                    tone,
                    0x14301d,
                    None,
                )),
        )
        .children(stats_of(item, records_shown).iter().filter_map(|stat| {
            let (label, value, shown) = split_stat(stat)?;
            let most = catalog
                .values()
                .flat_map(|other| stats_of(other, records_shown).iter())
                .filter_map(|other| split_stat(other))
                .filter(|(other, ..)| *other == label)
                .map(|(_, value, _)| value)
                .fold(value, f64::max);
            Some(stat_bar(&label, &shown, (value / most.max(1.)) as f32))
        }))
        .when(
            item.stats.lines.iter().all(|line| is_slot_line(&line)),
            |card| card.children(item.stats.effects.iter().cloned().map(body)),
        )
        .child(game_effect_lines(
            editor,
            item.stats
                .lines
                .iter()
                .filter(|line| !is_slot_line(line) && ability_of(line, skills).is_none()),
        ))
        .when(abilities.peek().is_some(), |card| {
            card.child(divider()).child(col().gap_2().children(
                abilities.map(|(key, ability)| item_ability(editor, key, ability, panel.clone())),
            ))
        })
        .when_some(item.battle_effect.as_ref(), |card, effect| {
            card.child(divider()).child(battle_effect(editor, effect))
        })
        .when(!item.sets.is_empty(), |card| {
            card.child(divider()).child(
                col()
                    .gap_1()
                    .child(body("Part of Sets:").text_color(rgb(PAPER)))
                    .children(item.sets.iter().map(|set| {
                        // As in the game, a set's name lights up only once the
                        // character wears enough of it for a bonus, and the effects of
                        // the bonuses reached follow it.
                        let active = active_set_effects(set, worn);
                        let tone = if set_bonus_active(set, worn) {
                            SET_GREEN
                        } else {
                            MUTED
                        };
                        col()
                            .child(
                                body(set.title.to_uppercase())
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(rgb(tone)),
                            )
                            .children(active.into_iter().map(|effect| {
                                body(effect.to_owned()).pl_3().text_color(rgb(SET_GREEN))
                            }))
                    })),
            )
        })
        .when(!item.description.is_empty(), |card| {
            card.child(divider()).child(
                super::hover_card::description(&item.description)
                    .italic()
                    .text_color(rgb(FLAVOUR)),
            )
        })
    }
}

/// An ability an item grants, as the game's item card lists it: its icon beside its name
/// and type. In the preview panel, hovering it shows the ability's full card.
fn item_ability(
    editor: &Editor,
    key: &str,
    ability: &crate::game::skills::Ability,
    panel: Option<WeakEntity<Editor>>,
) -> gpui::Stateful<Div> {
    let icon = ability
        .icon
        .as_ref()
        .and_then(|(index, path)| editor.catalog_art(*index, path));
    row_ui()
        .id(gpui::SharedString::from(format!("item-ability-{key}")))
        .gap_3()
        .items_center()
        .child(div().size(ui_length(44.)).flex_shrink_0().child(picture(
            icon,
            "◇",
            ObjectFit::Contain,
        )))
        .child(
            col()
                .min_w_0()
                .child(
                    body(ability.title.clone())
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(rgb(PAPER)),
                )
                .when(!ability.kind.is_empty(), |text| {
                    text.child(caption(ability.kind.clone()).text_color(rgb(PAPER)))
                }),
        )
        .when_some(panel, |row, editor| {
            let card = AbilityTooltip {
                editor,
                key: key.to_owned(),
            };
            row.cursor_pointer()
                .tooltip(move |_, cx| cx.new(|_| card.clone()).into())
        })
}

/// The game's ability card for an ability an item grants.
#[derive(Clone)]
struct AbilityTooltip {
    editor: WeakEntity<Editor>,
    key: String,
}

impl Render for AbilityTooltip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(editor) = self.editor.upgrade() else {
            return super::hover_card::frame();
        };
        let editor = editor.read(cx);
        match editor
            .skill_catalog()
            .ok()
            .and_then(|skills| skills.abilities.get(&self.key))
        {
            Some(ability) => super::skill_tree::ability_card(editor, ability, "", false, 1),
            None => super::hover_card::frame(),
        }
    }
}

/// A weapon's contact effect as the game's item card shows it: its icon beside its name,
/// and each stat it changes under the name, the value tinted by whether it helps.
fn battle_effect(editor: &Editor, effect: &crate::game::BattleEffect) -> Div {
    let icon = effect
        .icon
        .as_ref()
        .and_then(|(index, path)| editor.catalog_art(*index, path));
    row_ui()
        .gap_3()
        .items_center()
        .when_some(icon, |row, icon| {
            row.child(div().size(ui_length(44.)).flex_shrink_0().child(picture(
                Some(icon),
                "",
                ObjectFit::Contain,
            )))
        })
        .child(
            col()
                .min_w_0()
                .gap_1()
                .child(
                    body(effect.name.to_uppercase())
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(rgb(PAPER)),
                )
                .children(effect.stats.iter().map(|(value, stat)| {
                    let tone = if value.starts_with('-') {
                        super::CINNABAR
                    } else {
                        SET_GREEN
                    };
                    row_ui()
                        .gap_2()
                        .child(body(value.clone()).text_color(rgb(tone)))
                        .child(body(stat.clone()).text_color(rgb(PAPER)))
                })),
        )
}

/// Whether `worn` holds enough of `set` for at least one of its bonuses.
fn set_bonus_active(set: &EquipmentSet, worn: &BTreeMap<String, String>) -> bool {
    let missing = set.missing_from_loadout(worn);
    let count = (set.members.len() - missing.len()) as u32;
    if set.bonuses.is_empty() {
        missing.is_empty()
    } else {
        set.bonuses.iter().any(|bonus| count >= bonus.pieces)
    }
}

/// The effects of every bonus of `set` that `worn` holds enough pieces for.
fn active_set_effects<'a>(set: &'a EquipmentSet, worn: &BTreeMap<String, String>) -> Vec<&'a str> {
    let count = (set.members.len() - set.missing_from_loadout(worn).len()) as u32;
    set.bonuses
        .iter()
        .filter(|bonus| count >= bonus.pieces)
        .flat_map(|bonus| bonus.effects.iter().map(String::as_str))
        .collect()
}

/// The game's bright green for set names and stat bars.
const SET_GREEN: u32 = 0x3ed94a;

/// Splits a stat such as "Armour 65" or "Range 120 m" into its label, number and the
/// value as shown.
fn split_stat(stat: &str) -> Option<(String, f64, String)> {
    let at = stat.find(|c: char| c.is_ascii_digit())?;
    let label = stat[..at].trim().to_owned();
    let shown = stat[at..].trim().to_owned();
    let number = shown
        .split(|c: char| !(c.is_ascii_digit() || c == '.'))
        .next()?
        .parse()
        .ok()?;
    Some((label, number, shown))
}

/// A base stat as the game shows it: "65 ARMOUR" over a bar filled to its share of the
/// highest value any item has.
fn stat_bar(label: &str, shown: &str, share: f32) -> Div {
    col()
        .gap_1()
        .child(
            body(format!("{shown} {}", label.to_uppercase()))
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(rgb(PAPER)),
        )
        .child(
            div().w_full().h(px(4.)).bg(rgb(super::LINE)).child(
                div()
                    .h_full()
                    .w(gpui::relative(share.clamp(0., 1.)))
                    .bg(rgb(SET_GREEN)),
            ),
        )
}

fn equipped_sets<'a>(
    worn: &BTreeMap<String, String>,
    catalog: &'a EquipmentCatalog,
) -> Vec<&'a EquipmentSet> {
    let mut sets = BTreeMap::new();
    for key in worn.values() {
        if let Some(item) = catalog.get(key) {
            for set in &item.sets {
                sets.insert((&set.title, &set.key), set.as_ref());
            }
        }
    }
    sets.into_values().collect()
}

pub(super) fn class_weapon_guide(catalog: &EquipmentCatalog, subtype: &str) -> Div {
    let (name, tone) = CLASSES
        .iter()
        .find(|(key, ..)| *key == subtype)
        .map_or(("Character", MUTED), |&(_, name, _, tone)| (name, tone));
    let kinds = equippable_weapon_types(catalog, subtype.trim_start_matches("3k_general_"));
    let names = kinds
        .iter()
        .map(|kind| kind.label())
        .collect::<Vec<_>>()
        .join(" · ");
    row_ui()
        .items_center()
        .flex_wrap()
        .gap_2()
        .child(caption(format!("{name} can equip")).text_color(rgb(tone)))
        .child(
            body(if names.is_empty() {
                "No known weapon types".to_owned()
            } else {
                names
            })
            .flex_1()
            .min_w_0(),
        )
}

fn equippable_weapon_types(catalog: &EquipmentCatalog, element: &str) -> BTreeSet<WeaponType> {
    catalog
        .values()
        .filter(|item| item.fits(element))
        .filter_map(|item| item.weapon_type)
        .filter(|kind| *kind != WeaponType::Other)
        .collect()
}

pub(super) fn slot_title(slot: &str) -> &'static str {
    match slot {
        "weapon" => "Weapon",
        "armour" => "Armour",
        "mount" => "Mount",
        "accessory" => "Accessory",
        "follower" => "Follower",
        _ => "Item",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::CharacterBuild;
    use crate::game;
    use anyhow::{Context, Result};

    #[test]
    #[ignore = "requires installed Three Kingdoms, TROM and 190 Expanded"]
    fn weapon_filters_and_pinned_loadouts_in_installed_campaigns() -> Result<()> {
        use crate::{expanded, startpos::Mode, trom};
        let game =
            game::Game::open(&game::discover_game().context("Three Kingdoms installation")?)?;
        let workshop = game::workshop_packs();
        for (campaign, paths) in [
            ("Vanilla", vec![]),
            ("TROM", trom::packs(&workshop)?.to_vec()),
            ("190 Expanded", expanded::packs(&workshop)?.to_vec()),
        ] {
            let packs = paths
                .iter()
                .map(|path| game::open_pack(path))
                .collect::<Result<Vec<_>>>()?;
            let data = game.campaign_ceos(match packs.as_slice() {
                [a, b] => Some([a, b]),
                [] => None,
                _ => unreachable!(),
            })?;
            let items = data.equipment()?;
            let stats = data.attributes()?;
            let spear = "3k_main_ancillary_weapon_two_handed_spear_common";
            let sky_piercer = "3k_main_ancillary_weapon_trident_halberd";
            let sword = "3k_main_ancillary_weapon_double_edged_sword_common";
            for (key, expected) in [
                (spear, WeaponType::Spear),
                (sword, WeaponType::Sword),
                (sky_piercer, WeaponType::Halberd),
                (
                    "3k_main_ancillary_weapon_green_dragon_crescent_blade",
                    WeaponType::Glaive,
                ),
                ("3k_ytr_ancillary_weapon_staff_common", WeaponType::Staff),
                (
                    "3k_main_ancillary_weapon_dual_swords_common",
                    WeaponType::DualSwords,
                ),
                (
                    "3k_ytr_ancillary_weapon_2h_ball_mace_common",
                    WeaponType::Mace,
                ),
            ] {
                assert_eq!(items[key].weapon_type, Some(expected), "{campaign} {key}");
            }
            if campaign == "190 Expanded" {
                assert_eq!(
                    items["3k_main_ancillary_weapon_sword_and_shield_common"].weapon_type,
                    Some(WeaponType::SwordAndShield)
                );
            }
            let filter = EquipmentFilters {
                weapon_type: Some(WeaponType::Spear),
                ..Default::default()
            };
            assert!(
                filter.matches(&items[spear], "wood", false)
                    && !filter.matches(&items[sword], "earth", false)
            );
            assert!(!filter.matches(&items[spear], "earth", false));
            assert!(filter.matches(&items["3k_main_ancillary_mount_red_hare"], "earth", false));
            let commander = equippable_weapon_types(&items, "earth");
            assert!(
                commander.contains(&WeaponType::Sword) && !commander.contains(&WeaponType::Spear),
                "{campaign} commander {commander:?}"
            );
            assert!(equippable_weapon_types(&items, "wood").contains(&WeaponType::Spear));
            for mode in Mode::ALL {
                for gender in [None, Some(false), Some(true)] {
                    let mut build = CharacterBuild {
                        subtype: "3k_general_wood".into(),
                        ..Default::default()
                    };
                    let defaults = stats.starting_equipment(&build, gender, mode)?;
                    assert!(
                        defaults
                            .get("weapon")
                            .is_some_and(|k| items.contains_key(k)),
                        "{campaign} {gender:?} default weapon"
                    );
                    if gender.is_none() {
                        assert_eq!(defaults["weapon"], spear);
                    }
                    build
                        .starting_ancillaries
                        .insert("weapon".into(), sky_piercer.into());
                    let worn = stats.starting_equipment(&build, gender, mode)?;
                    assert_eq!(worn["weapon"], sky_piercer);
                    assert_eq!(worn.get("armour"), defaults.get("armour"));
                    assert!(!filter.matches(&items[&worn["weapon"]], "wood", false));
                    build.starting_ancillaries.remove("weapon");
                    assert_eq!(stats.starting_equipment(&build, gender, mode)?, defaults);
                }
            }
            eprintln!(
                "{campaign}: {} items, Commander can equip {commander:?}",
                items.len()
            );
        }
        Ok(())
    }

    #[test]
    fn set_name_lights_up_only_with_enough_pieces_worn() {
        use crate::game::SetBonus;
        let set = EquipmentSet {
            key: "fireborn".into(),
            title: "Fireborn".into(),
            members: vec![
                ("spear".into(), "Ancestral Pledge".into()),
                ("armour".into(), "Leather of the Fire Phoenix".into()),
            ],
            bonuses: vec![SetBonus {
                effect_list: String::new(),
                pieces: 2,
                effects: vec!["+10 Expertise".into()],
            }],
        };
        let mut worn = BTreeMap::from([("armour".to_owned(), "armour".to_owned())]);
        assert!(!set_bonus_active(&set, &worn));
        assert!(active_set_effects(&set, &worn).is_empty());
        worn.insert("weapon".into(), "spear".into());
        assert!(set_bonus_active(&set, &worn));
        assert_eq!(active_set_effects(&set, &worn), ["+10 Expertise"]);
    }

    #[test]
    #[ignore = "requires installed Three Kingdoms"]
    fn combined_filters_and_equipped_sets_follow_the_edited_character() -> Result<()> {
        let game =
            game::Game::open(&game::discover_game().context("Three Kingdoms installation")?)?;
        let items = game.equipment(None)?;
        let mut filters = EquipmentFilters {
            mode: Some(EquipmentMode::Romance),
            rarity: RarityFilter::NonUnique,
            removable: Some(true),
            equippable_only: true,
            ..Default::default()
        };
        let spear = &items["3k_main_ancillary_weapon_two_handed_spear_common"];
        assert!(filters.matches(spear, "wood", false));
        assert!(!filters.matches(spear, "earth", false));
        filters.class = ClassFilter::Element("wood");
        assert!(!filters.matches(spear, "earth", false));
        filters.equippable_only = false;
        assert!(filters.matches(spear, "earth", false));
        assert!(!filters.matches(
            &items["3k_main_ancillary_weapon_halberd_unique"],
            "wood",
            false
        ));
        filters.class = ClassFilter::All;
        filters.rarity = RarityFilter::Only("unique");
        filters.removable = Some(false);
        let personal = &items["3k_main_ancillary_armour_lu_bus_armour_unique"];
        assert!(filters.matches(personal, "wood", false));
        assert!(!filters.matches(&items["3k_main_ancillary_mount_red_hare"], "wood", false));
        let bow = &items["3k_main_ancillary_weapon_composite_bow_common"];
        assert!(bow.modes.includes(EquipmentMode::Romance));
        assert!(!bow.modes.includes(EquipmentMode::Records));
        let mut character = CharacterBuild::default();
        for (slot, key) in [
            ("weapon", "3k_main_ancillary_weapon_halberd_unique"),
            (
                "armour",
                "3k_main_ancillary_armour_heavy_armour_wood_unique",
            ),
        ] {
            character
                .starting_ancillaries
                .insert(slot.into(), key.into());
        }
        assert_eq!(
            equipped_sets(&character.starting_ancillaries, &items)
                .iter()
                .filter(|s| s.key == "3k_main_item_set_the_fortress")
                .count(),
            1
        );
        assert!(equipped_sets(&BTreeMap::new(), &items).is_empty());
        Ok(())
    }

    #[test]
    #[ignore = "requires installed Three Kingdoms"]
    fn unique_items_name_the_character_they_belong_to() -> Result<()> {
        let game =
            game::Game::open(&game::discover_game().context("Three Kingdoms installation")?)?;
        let items = super::super::CharacterCatalog::read(&game, None, &[])?
            .equipment
            .map_err(anyhow::Error::msg)?;
        let owner = |key: &str| items[key].owner.as_deref();
        assert_eq!(
            owner("3k_main_ancillary_weapon_trident_halberd"),
            Some("Lü Bu")
        );
        assert_eq!(
            owner("3k_cp01_ancillary_armour_guo_jias_armour_unique"),
            Some("Guo Jia")
        );
        assert_eq!(
            owner("3k_main_ancillary_weapon_trident_halberd_faction"),
            Some("Lü Bu")
        );
        // Generic items name nobody, even unique ones a character starts with.
        for generic in [
            "3k_main_ancillary_weapon_double_edged_sword_common",
            "3k_main_ancillary_armour_medium_armour_wood_unique",
            "3k_main_ancillary_mount_white_elite",
        ] {
            assert_eq!(owner(generic), None, "{generic}");
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires installed Three Kingdoms"]
    fn weapons_show_the_game_card_art_stats_and_contact_effect() -> Result<()> {
        let game =
            game::Game::open(&game::discover_game().context("Three Kingdoms installation")?)?;
        let items = game.equipment(None)?;
        let blade = &items["3k_main_ancillary_weapon_the_blue_blade"];
        assert!(blade.art.1.ends_with("_xlarge.png"), "{}", blade.art.1);
        assert!(
            blade
                .stats
                .battle
                .iter()
                .any(|stat| stat.starts_with("Melee attack rate ")),
            "{:?}",
            blade.stats.battle
        );
        let effect = blade.battle_effect.as_ref().context("Blue Blade effect")?;
        assert_eq!(effect.name, "Damaged Armour");
        assert_eq!(effect.stats, [("-50%".to_owned(), "Armour".to_owned())]);
        assert!(effect.icon.is_some());
        Ok(())
    }

    #[test]
    #[ignore = "requires installed Three Kingdoms and 190 Expanded"]
    fn items_name_the_abilities_they_grant() -> Result<()> {
        let game =
            game::Game::open(&game::discover_game().context("Three Kingdoms installation")?)?;
        let [region, characters] = crate::expanded::packs(&game::workshop_packs())?;
        let (region, characters) = (game::open_pack(&region)?, game::open_pack(&characters)?);
        let catalog =
            super::super::CharacterCatalog::read(&game, Some([&region, &characters]), &[])?;
        let items = catalog.equipment.map_err(anyhow::Error::msg)?;
        let skills = catalog.skills.map_err(anyhow::Error::msg)?;
        let granted = items["3k_main_ancillary_weapon_moye"]
            .stats
            .lines
            .iter()
            .find_map(|line| line.ability.clone())
            .context("Mo Ye grants an ability")?;
        let ability = skills.abilities.get(&granted).context("Ability details")?;
        assert_eq!(ability.title, "Paired Resonance");
        assert!(!ability.stats.is_empty());
        Ok(())
    }
}
