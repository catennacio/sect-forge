//! The unit tooltip, laid out like the game's: portrait and class, cost, role and
//! strengths, abilities, and the battle stats from the selected campaign's data.

use gpui::{
    Context, Div, FontWeight, ObjectFit, Render, SharedString, WeakEntity, Window, div, prelude::*,
    px, relative, rgb,
};

use super::{Editor, GOLD, LINE, MUTED, PAPER, col, picture, row_ui, ui_length};
use crate::game::units::{AbilityKind, Stat, Unit};

const WIDTH: f32 = 300.;
const GOOD: u32 = 0x3fbf3f;
const FAIR: u32 = 0xe8a020;
const POOR: u32 = 0xd8401c;
const TRACK: u32 = 0x4a4844;
const BAD_BULLET: u32 = POOR;
const PANEL: u32 = 0x0d0b10;
const ABILITY_BACKDROP: u32 = 0x1c1a20;
/// The game tints the soldier at runtime, so the untinted art needs a dark backdrop.
const PORTRAIT_BACKDROP: u32 = 0x45423c;

/// A tooltip for the unit with `key`, for `StatefulInteractiveElement::tooltip`.
#[derive(Clone)]
pub(super) struct UnitTooltip {
    editor: WeakEntity<Editor>,
    key: String,
}

impl UnitTooltip {
    pub(super) fn new(editor: WeakEntity<Editor>, key: String) -> Self {
        Self { editor, key }
    }

    pub(super) fn builder(self) -> impl Fn(&mut Window, &mut gpui::App) -> gpui::AnyView {
        move |_, cx| cx.new(|_| self.clone()).into()
    }
}

impl Render for UnitTooltip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let frame = frame();
        let Some(editor) = self.editor.upgrade() else {
            return frame;
        };
        let editor = editor.read(cx);
        let Some(unit) = editor
            .unit_catalog()
            .ok()
            .and_then(|catalog| catalog.get(&self.key))
        else {
            return frame;
        };
        unit_details(editor, unit, frame)
    }
}

fn frame() -> Div {
    col()
        .w(ui_length(WIDTH))
        .p_3()
        .gap_3()
        .bg(rgb(PANEL))
        .border_1()
        .border_color(rgb(LINE))
        .rounded(px(super::PANEL_RADIUS))
        .shadow_lg()
}

/// The tooltip's contents for `unit`, added to `frame`.
pub(super) fn unit_details(editor: &Editor, unit: &Unit, frame: Div) -> Div {
    // The game's colour for the unit group, such as green for wood units.
    let tone = unit
        .group_colour
        .unwrap_or_else(|| super::military_picker::element_tone(unit.element));
    let catalog = editor.unit_catalog().ok();
    let art = |icon: Option<&(usize, String)>| {
        icon.and_then(|(source, path)| editor.catalog_art(*source, path))
    };
    let class_line = [capitalise(&unit.weight), unit.group.clone()]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let class_line = if class_line.is_empty() {
        unit.class.clone()
    } else {
        class_line
    };
    let portrait_size = 72.;
    let badge_size = 30.;
    let header = row_ui()
        .gap_3()
        .items_center()
        .child(
            div()
                .relative()
                .flex_shrink_0()
                .size(ui_length(portrait_size))
                .child(
                    div()
                        .size_full()
                        .rounded_full()
                        .overflow_hidden()
                        .bg(rgb(PORTRAIT_BACKDROP))
                        .border_1()
                        .border_color(rgb(LINE))
                        .p(ui_length(4.))
                        // The portrait art sits in a corner of a larger transparent image;
                        // it is trimmed and shown whole inside the circle.
                        .child(picture(
                            art(unit.portrait.as_ref())
                                .map(|art| format!("{art}{}", super::TRIM_SUFFIX))
                                .or_else(|| {
                                    unit.card
                                        .as_ref()
                                        .and_then(|card| editor.catalog_art(unit.card_source, card))
                                }),
                            "?",
                            ObjectFit::Contain,
                        )),
                )
                .child(
                    div()
                        .absolute()
                        .right(ui_length(-4.))
                        .bottom(ui_length(-4.))
                        .size(ui_length(badge_size))
                        .rounded_full()
                        .bg(rgb(tone))
                        .border_2()
                        .border_color(rgb(PANEL))
                        .p(ui_length(3.))
                        .child(picture(
                            art(unit.group_icon.as_ref()),
                            "",
                            ObjectFit::Contain,
                        )),
                ),
        )
        .child(
            col()
                .min_w_0()
                .gap_0p5()
                .child(
                    div()
                        .text_size(ui_length(super::TEXT_CAPTION))
                        .text_color(rgb(PAPER))
                        .child(class_line.to_uppercase()),
                )
                .child(
                    div()
                        .text_size(ui_length(super::TEXT_NAME))
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .text_color(rgb(PAPER))
                        .child(unit.title.to_uppercase()),
                ),
        );
    let price = |icon: Option<String>, value: i64, label: &'static str, about: &'static str| {
        row_ui()
            .id(label)
            .tooltip(InfoTip::new(label, None, about).builder())
            .gap_1()
            .items_center()
            .child(
                div()
                    .size(ui_length(22.))
                    .child(picture(icon, label, ObjectFit::Contain)),
            )
            .child(
                div()
                    .text_size(ui_length(super::TEXT_BASE))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(PAPER))
                    .child(value.to_string()),
            )
    };
    let costs = row_ui()
        .gap_4()
        .items_center()
        .child(
            row_ui()
                .id("unit-tier")
                .tooltip(
                    InfoTip::new(
                        format!("Tier {}", unit.tier),
                        None,
                        "Higher tiers are stronger units that cost more to recruit and keep.",
                    )
                    .builder(),
                )
                .size(ui_length(24.))
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(rgb(tone))
                .text_size(ui_length(super::TEXT_SMALL))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(PAPER))
                .child(unit.tier.to_string()),
        )
        .child(price(
            art(catalog.and_then(|catalog| catalog.upkeep_icon.as_ref())),
            unit.upkeep,
            "Upkeep",
            "Paid every turn to keep the unit, before campaign modifiers.",
        ))
        .child(price(
            art(catalog.and_then(|catalog| catalog.cost_icon.as_ref())),
            unit.cost,
            "Recruitment cost",
            "Paid once to recruit the unit, before campaign modifiers.",
        ));
    let bullets = col()
        .gap_1p5()
        .children(unit.bullets.iter().enumerate().map(|(index, bullet)| {
            row_ui()
                .id(("unit-bullet", index))
                .when(!bullet.tooltip.is_empty(), |line| {
                    line.tooltip(
                        InfoTip::new(bullet.text.clone(), None, bullet.tooltip.clone()).builder(),
                    )
                })
                .gap_2()
                .items_center()
                .child(
                    div()
                        .size(ui_length(12.))
                        .flex_shrink_0()
                        .rounded_full()
                        .bg(rgb(if bullet.positive { GOOD } else { BAD_BULLET })),
                )
                .child(
                    div()
                        .text_size(ui_length(super::TEXT_BODY))
                        .text_color(rgb(PAPER))
                        .child(bullet.text.clone()),
                )
        }));
    let abilities = row_ui()
        .flex_wrap()
        .gap_1p5()
        .children(unit.abilities.iter().enumerate().map(|(index, ability)| {
            let icon = div()
                .id(("unit-ability", index))
                .tooltip(
                    InfoTip::new(
                        ability.name.clone(),
                        Some(ability.kind_label.clone()).filter(|kind| !kind.is_empty()),
                        ability.description.clone(),
                    )
                    .note(if ability.locked {
                        Some("Needs a skill, research or another campaign effect to unlock.")
                    } else if ability.description.is_empty() {
                        Some("The game gives no description for this ability.")
                    } else {
                        None
                    })
                    .builder(),
                )
                .when(ability.locked, |icon| icon.opacity(0.4))
                .size(ui_length(34.))
                .flex_shrink_0()
                .rounded_full()
                .overflow_hidden();
            let icon = match ability.kind {
                // Attribute art is already a gold medallion.
                AbilityKind::Attribute => icon,
                AbilityKind::Formation => icon
                    .bg(rgb(ABILITY_BACKDROP))
                    .border_2()
                    .border_color(rgb(GOLD)),
                AbilityKind::Ability => icon
                    .bg(rgb(ability.colour.unwrap_or(ABILITY_BACKDROP)))
                    .border_2()
                    .border_color(rgb(0x55524c)),
            };
            icon.child(picture(art(ability.icon.as_ref()), "•", ObjectFit::Contain))
        }));
    // Two columns, filled row by row as the game lists them.
    let stats = col()
        .gap(ui_length(10.))
        .children(unit.stats.chunks(2).map(|pair| {
            row_ui()
                .gap(ui_length(18.))
                .children(pair.iter().map(|stat| {
                    stat_cell(stat, art(stat.icon.as_ref()))
                        .id(SharedString::from(format!("unit-stat-{}", stat.name)))
                        .tooltip(
                            InfoTip::new(stat.label.clone(), None, stat.tooltip.clone()).builder(),
                        )
                }))
                .when(pair.len() == 1, |row| row.child(div().flex_1()))
        }));
    frame
        .child(header)
        .child(div().h(px(1.)).w_full().bg(rgb(TRACK)))
        .child(costs)
        .when(!unit.bullets.is_empty(), |frame| frame.child(bullets))
        .when(!unit.abilities.is_empty(), |frame| frame.child(abilities))
        .child(stats)
        .when(!unit.description.is_empty(), |frame| {
            frame.child(
                div()
                    .text_size(ui_length(super::TEXT_SMALL))
                    .text_color(rgb(MUTED))
                    .child(unit.description.clone()),
            )
        })
}

fn stat_cell(stat: &Stat, icon: Option<String>) -> Div {
    let ratio = if stat.max > 0. {
        (stat.value / stat.max).clamp(0., 1.) as f32
    } else {
        0.
    };
    let empty = stat.value == 0.;
    let tone = if ratio >= 0.5 {
        GOOD
    } else if ratio >= 0.25 {
        FAIR
    } else {
        POOR
    };
    let tick = |colour: u32| div().w(px(2.)).h(px(7.)).flex_shrink_0().bg(rgb(colour));
    col()
        .flex_1()
        .min_w_0()
        .gap_1()
        .child(
            row_ui()
                .gap_2()
                .items_center()
                .child(
                    div()
                        .size(ui_length(20.))
                        .flex_shrink_0()
                        .when(empty, |icon| icon.opacity(0.4))
                        .child(picture(icon, "•", ObjectFit::Contain)),
                )
                .child(
                    div()
                        .text_size(ui_length(super::TEXT_BASE))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(if empty { 0x6e6b66 } else { PAPER }))
                        .child(format_value(stat)),
                ),
        )
        // The game's bar: a thin track between two upturned ends.
        .child(
            row_ui()
                .w_full()
                .items_end()
                .child(tick(if empty { TRACK } else { tone }))
                .child(
                    div()
                        .flex_1()
                        .h(px(2.))
                        .bg(rgb(TRACK))
                        .child(div().h_full().w(relative(ratio)).bg(rgb(tone))),
                )
                .child(tick(if ratio >= 1. { tone } else { TRACK })),
        )
}

fn format_value(stat: &Stat) -> String {
    let value = stat.value.round();
    if stat.percent {
        format!("{value}%")
    } else if value >= 10_000. {
        format!("{}K", (value / 1000.).round())
    } else {
        format!("{value}")
    }
}

fn capitalise(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// A tooltip naming one part of the unit tooltip, as the game's do: a title, an optional
/// kind under it, then what it does.
#[derive(Clone)]
struct InfoTip {
    title: SharedString,
    kind: Option<SharedString>,
    body: SharedString,
    note: Option<&'static str>,
}

impl InfoTip {
    fn new(
        title: impl Into<SharedString>,
        kind: Option<String>,
        body: impl Into<SharedString>,
    ) -> Self {
        Self {
            title: title.into(),
            kind: kind.map(Into::into),
            body: body.into(),
            note: None,
        }
    }

    /// A line under the text, in gold.
    fn note(mut self, note: Option<&'static str>) -> Self {
        self.note = note;
        self
    }

    fn builder(self) -> impl Fn(&mut Window, &mut gpui::App) -> gpui::AnyView {
        move |_, cx| cx.new(|_| self.clone()).into()
    }
}

impl Render for InfoTip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        // A set width, so long text wraps inside the box.
        col()
            .w(ui_length(WIDTH))
            .p_3()
            .gap_2()
            .bg(rgb(PANEL))
            .border_1()
            .border_color(rgb(LINE))
            .rounded(px(super::PANEL_RADIUS))
            .shadow_lg()
            .child(
                col()
                    .child(
                        div()
                            .text_size(ui_length(super::TEXT_BODY))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(PAPER))
                            .child(self.title.to_uppercase()),
                    )
                    .when_some(self.kind.clone(), |title, kind| {
                        title.child(
                            div()
                                .text_size(ui_length(super::TEXT_SMALL))
                                .text_color(rgb(MUTED))
                                .child(kind),
                        )
                    }),
            )
            .when(!self.body.is_empty(), |tip| {
                tip.child(
                    div()
                        .w_full()
                        .text_size(ui_length(super::TEXT_BODY))
                        .text_color(rgb(PAPER))
                        .child(self.body.clone()),
                )
            })
            .when_some(self.note, |tip, note| {
                tip.child(
                    div()
                        .w_full()
                        .text_size(ui_length(super::TEXT_SMALL))
                        .text_color(rgb(GOLD))
                        .child(note),
                )
            })
    }
}
