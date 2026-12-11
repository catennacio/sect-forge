//! Copy a historical officer's list: every historical build as an Officer Library card, in
//! one scrolling list. Hundreds of characters qualify, so each build is made once and kept,
//! its attributes are worked out once per loadout and level, and only cards near the
//! visible area render in full.

use std::{collections::BTreeMap, rc::Rc};

use gpui::prelude::*;
use gpui_component::Sizable as _;

use super::{
    Button, Context, Div, Editor, Gender, SharedString, Stateful, body, col, name_generator, panel,
    px, ui_length,
};
use crate::{
    config::{Officer, WarlordFamily},
    game::attributes::Points,
    startpos::Mode,
};

/// A card out of view that has not been measured yet.
const ESTIMATED_CARD_HEIGHT: f32 = 230.;

/// Historical officers built for the cards, with their attribute totals. Kept for one
/// campaign catalog and warlord family; another clears it.
#[derive(Default)]
pub(super) struct HistoricalCache {
    /// The builds' address and family the entries were made for.
    identity: Option<(usize, WarlordFamily)>,
    officers: BTreeMap<(String, Mode), Option<Rc<Officer>>>,
    totals: BTreeMap<(String, Mode, bool), Option<Points>>,
}

/// A row of Copy a historical officer: template key, name, class and build source.
pub(super) type HistoricalEntry<'a> = (&'a String, &'a String, &'a str, String);

/// Gives a copy of `name`'s build a new name of the same gender, unlike any the
/// original's: the copy is a new officer, and the original keeps their place in the
/// campaign.
pub(super) fn rename_copy(officer: &mut Officer, name: &str) {
    let (family, given) = name.split_once(' ').unwrap_or((name, ""));
    officer.surname = name_generator::family_name(family).into();
    officer.forename = name_generator::given_name(
        if officer.female {
            Gender::Female
        } else {
            Gender::Male
        },
        given,
    )
    .into();
}

impl Editor {
    /// `key`'s build in the chosen loadout, named `name`, as its card shows it.
    pub(super) fn historical_officer(&self, key: &str, name: &str) -> Option<Rc<Officer>> {
        let catalog = self.character_catalog().ok()?;
        let builds = catalog.historical.as_ref().ok()?;
        let family = self.config.character_family();
        let mode = self.attribute_mode;
        let mut cache = self.historical_cache.borrow_mut();
        let identity = Some((std::ptr::from_ref(builds) as usize, family));
        if cache.identity != identity {
            *cache = HistoricalCache {
                identity,
                ..HistoricalCache::default()
            };
        }
        cache
            .officers
            .entry((key.to_owned(), mode))
            .or_insert_with(|| {
                let (mut officer, _) = builds
                    .officer(
                        key,
                        mode,
                        catalog.attributes.as_ref().ok()?,
                        catalog.equipment.as_ref().ok()?,
                        catalog.traits.as_ref().ok()?,
                        family,
                    )
                    .ok()?;
                // The card shows the character as the campaign names them.
                let (family, given) = name.split_once(' ').unwrap_or((name, ""));
                officer.surname = family.into();
                officer.forename = given.into();
                Some(Rc::new(officer))
            })
            .clone()
    }

    /// The attribute totals `key`'s card shows, at level 10 when `at_lv10`.
    pub(super) fn historical_totals(&self, key: &str, name: &str, at_lv10: bool) -> Option<Points> {
        let officer = self.historical_officer(key, name)?;
        let slot = (key.to_owned(), self.attribute_mode, at_lv10);
        if let Some(totals) = self.historical_cache.borrow().totals.get(&slot) {
            return *totals;
        }
        let totals = self
            .officer_attributes(&officer, false, at_lv10)
            .ok()
            .map(|preview| preview.total);
        self.historical_cache
            .borrow_mut()
            .totals
            .insert(slot, totals);
        totals
    }

    /// Every entry as an Officer Library card. Cards away from the visible area stand in as
    /// empty panels of their measured height.
    pub(super) fn historical_card_list(
        &self,
        entries: &[HistoricalEntry<'_>],
        for_founder: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let keys: Vec<String> = entries.iter().map(|(key, ..)| (*key).clone()).collect();
        col()
            .gap_2()
            .children(
                entries
                    .iter()
                    .enumerate()
                    .map(|(index, (key, name, _, status))| {
                        let card = self
                            .historical_cards
                            .shows(index)
                            .then(|| self.historical_officer(key, name))
                            .flatten();
                        match card {
                            Some(officer) => {
                                self.historical_card(key, name, status, &officer, for_founder, cx)
                            }
                            None => self.historical_placeholder(key),
                        }
                    }),
            )
            .on_children_prepainted(self.historical_cards.track(
                keys,
                |editor| &mut editor.historical_cards,
                cx,
            ))
            .when(entries.is_empty(), |list| {
                list.child(body("No matching historical characters."))
            })
    }

    fn historical_card(
        &self,
        key: &str,
        name: &str,
        status: &str,
        officer: &Officer,
        for_founder: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let mut shown = officer.clone();
        shown.title = status.to_owned();
        let (template, name) = (key.to_owned(), name.to_owned());
        let copy = Button::new(SharedString::from(format!("recruit-{key}")))
            .small()
            .compact()
            .label(if for_founder {
                "Preview as founder"
            } else {
                "Use as template"
            })
            .tooltip(key.to_owned())
            .on_click(cx.listener(move |s, _, window, cx| {
                cx.stop_propagation();
                s.copy_historical_officer(&template, &name, window, cx);
            }))
            .into_any_element();
        self.roster_card(
            &format!("historical-{key}"),
            &shown,
            None,
            vec![copy],
            self.historical_at_lv10,
            cx,
        )
    }

    fn historical_placeholder(&self, key: &str) -> Stateful<Div> {
        let placeholder = panel()
            .id(SharedString::from(format!("historical-{key}-card")))
            .p_0()
            .flex_shrink_0();
        match self.historical_cards.height(key) {
            Some(height) => placeholder.h(px(height)),
            None => placeholder.h(ui_length(ESTIMATED_CARD_HEIGHT)),
        }
    }
}
