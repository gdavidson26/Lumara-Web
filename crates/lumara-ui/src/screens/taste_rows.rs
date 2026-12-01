//! The personalised Home rows, from the on-device taste engine
//! (`crate::taste`, `lumara-taste`):
//!
//! - **Recommended for you** (`taste_for_you`), each card saying why
//!   ("You like Drama", "With Jane Doe").
//! - **Because you watched X** (`taste_because`).
//! - **Your kind of evening** (`taste_daypart`; morning, afternoon or late
//!   night depending on the time).
//!
//! Like every Home row, each hides itself when it has nothing to show: on a
//! fresh profile, when recommendations are off in Settings > Privacy, or when
//! the library has nothing that fits. Titles the person hid (Companion
//! plugin) never appear.

use dioxus::prelude::*;
use lumara_taste::{Facet, Pick};

use crate::companion::use_companion;
use crate::components::{PlaceholderCard, Row};
use crate::i18n::{row_label, t};
use crate::media::MediaCard;
use crate::screens::home::card_style;
use crate::state::use_app;
use crate::taste::{enabled, use_taste};

/// Which personalised row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TasteRowKind {
    /// Recommended for you.
    ForYou,
    /// Because you watched...
    Because,
    /// Your kind of evening (or other part of the day).
    Daypart,
}

impl TasteRowKind {
    /// The row's id in the `home.rows` setting.
    pub const fn id(self) -> &'static str {
        match self {
            TasteRowKind::ForYou => "taste_for_you",
            TasteRowKind::Because => "taste_because",
            TasteRowKind::Daypart => "taste_daypart",
        }
    }

    /// The `home.rows` id for a row, if it's one of these.
    pub fn from_id(id: &str) -> Option<TasteRowKind> {
        [
            TasteRowKind::ForYou,
            TasteRowKind::Because,
            TasteRowKind::Daypart,
        ]
        .into_iter()
        .find(|k| k.id() == id)
    }
}

/// The card's second line: why it was picked.
fn reason_text(pick: &Pick) -> Option<String> {
    let r = pick.reason.as_ref()?;
    let key = match r.facet {
        Facet::Genre => "taste.reason.genre",
        Facet::Tag => "taste.reason.tag",
        Facet::Person => "taste.reason.person",
        Facet::Studio => "taste.reason.studio",
        Facet::Decade => return None,
    };
    Some(t(key).replace("{x}", &r.label))
}

/// One personalised row.
#[component]
pub fn TasteRow(kind: TasteRowKind) -> Element {
    let state = use_app();
    let taste = use_taste();
    let companion = use_companion();
    let on = enabled(&state);
    // Fetch the candidates once per account (no-op after the first row).
    use_effect(move || {
        if enabled(&state) && *taste.loaded.read() && !taste.profile.read().is_empty() {
            taste.ensure_pool();
        }
    });
    if !on {
        return rsx! {};
    }
    let row_id = kind.id().to_string();
    let style = card_style(&state);
    let Some(rows) = taste.rows() else {
        // Only "Recommended for you" holds a place while loading, and only
        // when it's likely to appear (two or more titles known): the other
        // rows often stay hidden, and a placeholder that vanishes jolts the
        // rows below it.
        let likely = kind == TasteRowKind::ForYou && taste.profile.read().titles.len() >= 2;
        return if likely {
            rsx! {
                Row { id: row_id.clone(), title: row_label(kind.id()).to_string(),
                    for i in 0..6 { PlaceholderCard { key: "{i}", id: format!("{row_id}-ph-{i}"), group: row_id.clone(), style } }
                }
            }
        } else {
            rsx! {}
        };
    };
    let (title, picks, with_reasons): (String, &[Pick], bool) = match kind {
        TasteRowKind::ForYou => (row_label(kind.id()).to_string(), &rows.for_you, true),
        TasteRowKind::Because => match &rows.because {
            Some(b) => (
                t("taste.because").replace("{title}", &b.seed_name),
                &b.picks,
                false,
            ),
            None => return rsx! {},
        },
        TasteRowKind::Daypart => match &rows.daypart {
            Some(d) => (
                t(&format!("taste.daypart.{}", d.daypart.id())).to_string(),
                &d.picks,
                true,
            ),
            None => return rsx! {},
        },
    };
    let cards: Vec<_> = picks
        .iter()
        .filter_map(|p| {
            let item = taste.candidate(&p.id).filter(|i| companion.visible(i))?;
            let sub = if with_reasons { reason_text(p) } else { None };
            Some((item, sub))
        })
        .collect();
    if cards.is_empty() {
        return rsx! {};
    }
    rsx! {
        Row { id: row_id.clone(), title,
            for (item, sub) in cards {
                MediaCard { key: "{item.id}", item: item.clone(), style, group: row_id.clone(), sub_text: sub }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumara_taste::Reason;

    #[test]
    fn row_ids_round_trip_and_are_settings_rows() {
        let allowed = match lumara_core::settings::find("home.rows").map(|d| d.kind) {
            Some(lumara_core::settings::SettingKind::OrderedList(a)) => a,
            _ => &[],
        };
        for k in [
            TasteRowKind::ForYou,
            TasteRowKind::Because,
            TasteRowKind::Daypart,
        ] {
            assert_eq!(TasteRowKind::from_id(k.id()), Some(k));
            assert!(allowed.contains(&k.id()), "{}", k.id());
        }
        assert_eq!(TasteRowKind::from_id("next_up"), None);
    }

    #[test]
    fn reasons_read_naturally() {
        let pick = |facet, label: &str| Pick {
            id: "x".into(),
            score: 1.0,
            reason: Some(Reason {
                facet,
                label: label.into(),
            }),
        };
        assert_eq!(
            reason_text(&pick(Facet::Genre, "Drama")).as_deref(),
            Some("You like Drama")
        );
        assert_eq!(
            reason_text(&pick(Facet::Person, "Jane Doe")).as_deref(),
            Some("With Jane Doe")
        );
        assert_eq!(reason_text(&pick(Facet::Decade, "1990s")), None);
    }
}
