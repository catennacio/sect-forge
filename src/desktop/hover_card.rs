//! Hover cards with the full details of a selected career or trait.

use gpui::{Context, Div, ObjectFit, WeakEntity, Window, div, prelude::*, px, rgb};

use super::{CARD, Editor, GOLD, LINE, PAPER, body, caption, col, picture, row_ui, ui_length};

/// Flavour text colour, like the game's gold italics.
pub(super) const FLAVOUR: u32 = 0xc8a85a;

pub(super) fn divider() -> Div {
    div().h(px(1.)).w_full().bg(rgb(LINE))
}

/// Effect lines as the game's tooltips draw them: each effect's icon, its text, and the
/// condition it applies under on a second line.
pub(super) fn game_effect_lines<'a>(
    editor: &Editor,
    lines: impl IntoIterator<Item = &'a crate::game::EffectLine>,
) -> Div {
    col().gap_2().children(lines.into_iter().map(|line| {
        effect_row(
            editor,
            line.icon.as_ref(),
            &line.label,
            line.scope.as_deref(),
        )
    }))
}

/// One effect: its icon, its text, and its scope underneath.
pub(super) fn effect_row(
    editor: &Editor,
    icon: Option<&(usize, String)>,
    label: &str,
    scope: Option<&str>,
) -> Div {
    row_ui()
        .gap_3()
        .items_center()
        .child(div().size(ui_length(30.)).flex_shrink_0().child(picture(
            icon.and_then(|(index, path)| editor.catalog_art(*index, path)),
            "•",
            ObjectFit::Contain,
        )))
        .child(
            col()
                .flex_1()
                .min_w_0()
                .child(description(label).text_color(rgb(PAPER)))
                .when_some(scope, |text, scope| {
                    text.child(description(scope).text_color(rgb(super::MUTED)))
                }),
        )
}

/// The frame shared by every hover card. Tooltips are laid out at their minimum content
/// size, so the card needs a definite width for long text to wrap to a consistent height.
pub(super) fn frame() -> Div {
    col()
        .w(ui_length(360.))
        .p_3()
        .gap_2()
        .bg(rgb(CARD))
        .border_1()
        .border_color(rgb(LINE))
        .rounded(px(6.))
        .shadow_lg()
}

pub(super) fn description(text: &str) -> Div {
    body(text.to_owned()).w_full().flex_shrink_0()
}

#[derive(Clone)]
pub(super) enum Subject {
    /// A career, as the character on the character screen would have it.
    Career(String),
    /// A career, for an officer shown elsewhere such as a Roster card: their class and
    /// whether they are legendary.
    OfficerCareer {
        key: String,
        subtype: String,
        legendary: bool,
    },
    Trait(String),
}

#[derive(Clone)]
pub(super) struct HoverCard {
    editor: WeakEntity<Editor>,
    subject: Subject,
}

impl HoverCard {
    pub(super) fn new(editor: WeakEntity<Editor>, subject: Subject) -> Self {
        Self { editor, subject }
    }

    /// A tooltip builder for `StatefulInteractiveElement::tooltip`.
    pub(super) fn builder(self) -> impl Fn(&mut Window, &mut gpui::App) -> gpui::AnyView {
        move |_, cx| cx.new(|_| self.clone()).into()
    }
}

impl Render for HoverCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(editor) = self.editor.upgrade() else {
            return frame();
        };
        subject_details(editor.read(cx), &self.subject, false)
    }
}

/// A career or trait as the game's card shows it. `wide` fills the container instead of a
/// hover card's width.
pub(super) fn subject_details(editor: &Editor, subject: &Subject, wide: bool) -> Div {
    let card = frame();
    let width = |card: Div, hover: f32| {
        if wide {
            card.w_full()
        } else {
            card.w(ui_length(hover))
        }
    };
    {
        match subject {
            Subject::Career(_) | Subject::OfficerCareer { .. } => {
                let (key, subtype, legendary) = match subject {
                    Subject::OfficerCareer {
                        key,
                        subtype,
                        legendary,
                    } => (key, subtype.as_str(), *legendary),
                    Subject::Career(key) => (
                        key,
                        editor.character().subtype.as_str(),
                        editor.member().legendary,
                    ),
                    Subject::Trait(_) => unreachable!(),
                };
                let Some(career) = editor
                    .available_careers()
                    .and_then(|careers| careers.as_ref().ok())
                    .and_then(|careers| careers.iter().find(|career| &career.key == key))
                else {
                    return card;
                };
                let class = super::CLASSES
                    .iter()
                    .find(|class| class.0 == subtype)
                    .map_or("", |class| class.1);
                let class_text = editor
                    .library
                    .as_ref()
                    .and_then(|library| library.class_text.get(subtype));
                let heading = |text: String| {
                    body(text)
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(rgb(PAPER))
                };
                // As in the game's character card: legendary standing, the class and what
                // it excels at, then the career with each effect, and its description.
                width(card, 420.)
                    .gap_3()
                    .when(legendary, |card| {
                        card.child(
                            col()
                                .gap_1()
                                .child(
                                    body("LEGENDARY CHARACTER")
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .text_color(rgb(FLAVOUR)),
                                )
                                .child(
                                    body("This character is of legendary repute.")
                                        .text_color(rgb(PAPER)),
                                ),
                        )
                    })
                    .when(!class.is_empty(), |card| {
                        let title = if legendary {
                            format!("LEGENDARY {}", class.to_uppercase())
                        } else {
                            class.to_uppercase()
                        };
                        card.child(
                            col()
                                .gap_1()
                                .child(heading(title))
                                .when_some(class_text, |block, text| {
                                    block.child(description(text).text_color(rgb(PAPER)))
                                }),
                        )
                    })
                    .child(
                        col()
                            .gap_2()
                            .child(heading(career.title.to_uppercase()))
                            .child(game_effect_lines(editor, &career.lines)),
                    )
                    .when(!career.description.is_empty(), |card| {
                        card.child(divider()).child(
                            description(&career.description)
                                .italic()
                                .text_color(rgb(FLAVOUR)),
                        )
                    })
            }
            Subject::Trait(key) => {
                let Some(item) = editor
                    .character_catalog()
                    .ok()
                    .and_then(|catalog| catalog.traits.as_ref().ok())
                    .and_then(|traits| traits.iter().find(|item| &item.key == key))
                else {
                    return card;
                };
                let icon = item
                    .icon
                    .as_deref()
                    .and_then(|path| editor.catalog_art(item.icon_source, path));
                // As in the game: icon and name, each effect with its icon and scope, the
                // opinions the trait brings, then the description.
                width(card, 400.)
                    .gap_3()
                    .child(
                        row_ui()
                            .gap_3()
                            .items_center()
                            .child(div().flex_shrink_0().size(ui_length(48.)).child(picture(
                                icon,
                                "◇",
                                ObjectFit::Contain,
                            )))
                            .child(
                                body(item.title.to_uppercase())
                                    .text_size(ui_length(16.))
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(rgb(PAPER)),
                            ),
                    )
                    .child(game_effect_lines(editor, &item.lines))
                    .when(!item.opinions.is_empty(), |card| {
                        card.child(divider()).child(col().gap_1().children(
                            item.opinions.iter().map(|(title, liked)| {
                                row_ui()
                                    .gap_2()
                                    .items_center()
                                    .child(
                                        div()
                                            .w(ui_length(18.))
                                            .flex_shrink_0()
                                            .text_color(rgb(if *liked {
                                                0x6fbf5a
                                            } else {
                                                0xd05a4e
                                            }))
                                            .font_weight(gpui::FontWeight::BOLD)
                                            .child(if *liked { "✓" } else { "✗" }),
                                    )
                                    .child(body(title.clone()).text_color(rgb(PAPER)))
                            }),
                        ))
                    })
                    .when(!item.description.is_empty(), |card| {
                        card.child(divider()).child(
                            description(&item.description)
                                .italic()
                                .text_color(rgb(FLAVOUR)),
                        )
                    })
            }
        }
    }
}

/// A titled list of labelled values, such as where an attribute's points come from.
#[derive(Clone)]
pub(super) struct Breakdown {
    title: String,
    lines: Vec<(String, String)>,
    total: String,
    /// What the total does in the campaign.
    effects: Option<CampaignEffects>,
}

/// An attribute's campaign effects, laid out like the game's attribute tooltip.
#[derive(Clone)]
pub(super) struct CampaignEffects {
    pub(super) heading: String,
    pub(super) rows: Vec<AttributeEffectRow>,
    /// The game's description of the attribute, in gold italics at the bottom.
    pub(super) description: Option<String>,
}

#[derive(Clone)]
pub(super) struct AttributeEffectRow {
    pub(super) icon: Option<String>,
    pub(super) label: String,
    pub(super) scope: Option<String>,
    /// Whether the value helps: a green badge, otherwise red.
    pub(super) good: bool,
}

/// The game's green and red effect badges, and their pale rim.
const GOOD_BADGE: u32 = 0x2f9a2c;
const BAD_BADGE: u32 = 0xb0322a;
const BADGE_RIM: u32 = 0xe6e4d8;

impl AttributeEffectRow {
    fn render(&self) -> Div {
        // The game sets the value, such as "+5" or "-8%", in bold.
        let value_end = self
            .label
            .split_once(' ')
            .filter(|(value, _)| {
                value.starts_with(['+', '-']) || value.starts_with(char::is_numeric)
            })
            .map_or(0, |(value, _)| value.len());
        let label = gpui::StyledText::new(self.label.clone()).with_highlights([(
            0..value_end,
            gpui::HighlightStyle {
                font_weight: Some(gpui::FontWeight::BOLD),
                ..Default::default()
            },
        )]);
        row_ui()
            .w_full()
            .gap_2()
            .items_start()
            .child(
                div()
                    .size(ui_length(28.))
                    .flex_shrink_0()
                    .rounded_full()
                    .border(px(1.5))
                    .border_color(rgb(BADGE_RIM))
                    .bg(rgb(if self.good { GOOD_BADGE } else { BAD_BADGE }))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(div().size(ui_length(22.)).child(picture(
                        self.icon.clone(),
                        "•",
                        ObjectFit::Contain,
                    ))),
            )
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .pt(px(4.))
                    .child(
                        div()
                            .w_full()
                            .text_size(ui_length(13.))
                            .text_color(rgb(PAPER))
                            .child(label),
                    )
                    .when_some(self.scope.as_deref(), |text, scope| {
                        text.children(
                            scope
                                .lines()
                                .map(|line| description(line).text_color(rgb(super::MUTED))),
                        )
                    }),
            )
    }
}

impl Breakdown {
    pub(super) fn new(title: String, lines: Vec<(String, String)>, total: String) -> Self {
        Self {
            title,
            lines,
            total,
            effects: None,
        }
    }

    pub(super) fn effects(mut self, effects: CampaignEffects) -> Self {
        self.effects = Some(effects);
        self
    }

    pub(super) fn builder(self) -> impl Fn(&mut Window, &mut gpui::App) -> gpui::AnyView {
        move |_, cx| cx.new(|_| self.clone()).into()
    }
}

impl Render for Breakdown {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let line = |label: String, value: String| {
            row_ui()
                .w_full()
                .justify_between()
                .gap_3()
                .child(caption(label))
                .child(body(value).text_color(rgb(PAPER)))
        };
        frame()
            .w(ui_length(if self.effects.is_some() { 320. } else { 220. }))
            .gap_1()
            .child(
                body(self.title.clone())
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(rgb(PAPER)),
            )
            .children(
                self.lines
                    .iter()
                    .map(|(label, value)| line(label.clone(), value.clone())),
            )
            .child(
                row_ui()
                    .w_full()
                    .justify_between()
                    .pt_1()
                    .border_t_1()
                    .border_color(rgb(LINE))
                    .child(caption("Total"))
                    .child(body(self.total.clone()).text_color(rgb(GOLD))),
            )
            .when_some(self.effects.as_ref(), |card, effects| {
                card.child(
                    col()
                        .pt_2()
                        .mt_1()
                        .gap_2()
                        .border_t_1()
                        .border_color(rgb(LINE))
                        .child(caption(effects.heading.clone()))
                        .when(effects.rows.is_empty(), |list| {
                            list.child(caption("No campaign effects"))
                        })
                        .children(effects.rows.iter().map(AttributeEffectRow::render)),
                )
                .when_some(effects.description.as_ref(), |card, text| {
                    card.child(
                        description(text)
                            .mt_1()
                            .pt_2()
                            .border_t_1()
                            .border_color(rgb(LINE))
                            .italic()
                            .text_color(rgb(FLAVOUR)),
                    )
                })
            })
    }
}

/// A short wrapped explanation, such as what a setting does.
#[derive(Clone)]
pub(super) struct Note {
    text: String,
}

impl Note {
    pub(super) fn new(text: String) -> Self {
        Self { text }
    }

    pub(super) fn builder(self) -> impl Fn(&mut Window, &mut gpui::App) -> gpui::AnyView {
        move |_, cx| cx.new(|_| self.clone()).into()
    }
}

impl Render for Note {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        frame()
            .w(ui_length(280.))
            .child(description(&self.text).text_color(rgb(PAPER)))
    }
}
