//! Scores from several sources (IMDb, Rotten Tomatoes, Metacritic,
//! Letterboxd, TMDB...), awards, and where the title is streaming, rented or
//! sold in the server's country. All come from the Companion plugin, which
//! asks MDBList, TMDB and OMDb on the viewer's behalf with keys only the
//! server holds; the device never contacts those services. Shown only when
//! the admin set one up and there's something to show; text only, no logos
//! (logos would have to come from TMDB's image servers).

use dioxus::prelude::*;
use lumara_core::companion::WatchProviders;
use lumara_core::model::MediaItem;

use crate::companion::use_companion;
use crate::i18n::t;
use crate::session::use_connection;

/// Ratings and availability for `item` (episodes use their show's).
#[component]
pub fn RatingsLine(item: MediaItem) -> Element {
    let companion = use_companion();
    let conn = use_connection();
    let id = item.id.clone();
    let loaded = use_resource(move || {
        let id = id.clone();
        // Refetches once the plugin check finishes.
        let available = *companion.available.read();
        async move {
            if !available {
                return None;
            }
            conn.server()?.ratings(&id).await.ok()
        }
    });
    let Some(Some(r)) = loaded.read().clone() else {
        return rsx! {};
    };
    if r.ratings.is_empty() && r.providers.is_none() && r.awards.is_none() {
        return rsx! {};
    }
    let where_to = r.providers.as_ref().and_then(providers_line);
    rsx! {
        if !r.ratings.is_empty() {
            div { class: "lm-ratings", "aria-label": "{t(\"ratings.title\")}",
                for e in r.ratings.iter() {
                    span { key: "{e.source}", class: "lm-rating",
                        span { class: "lm-rating-source", "{e.label}" }
                        span { class: "lm-rating-value", "{e.value}" }
                    }
                }
            }
        }
        if let Some(a) = r.awards.as_ref() { p { class: "lm-awards", "{a}" } }
        if let Some(line) = where_to { p { class: "lm-where", "{line}" } }
    }
}

/// "Stream on Netflix, Max · Rent on Apple TV", or `None` when empty.
pub fn providers_line(w: &WatchProviders) -> Option<String> {
    let mut parts = Vec::new();
    // Rent and buy usually repeat the same stores; show buy only when it adds one.
    let buy_extra: Vec<&String> = w.buy.iter().filter(|b| !w.rent.contains(b)).collect();
    if !w.stream.is_empty() {
        parts.push(t("ratings.stream").replace("{list}", &list(w.stream.iter())));
    }
    if !w.rent.is_empty() {
        parts.push(t("ratings.rent").replace("{list}", &list(w.rent.iter())));
    }
    if !buy_extra.is_empty() {
        parts.push(t("ratings.buy").replace("{list}", &list(buy_extra.into_iter())));
    }
    (!parts.is_empty()).then(|| {
        format!(
            "{} ({}): {}",
            t("ratings.where"),
            w.region,
            parts.join(" \u{00b7} ")
        )
    })
}

/// The first few names, then "and N more".
fn list<'a>(names: impl Iterator<Item = &'a String>) -> String {
    let all: Vec<&String> = names.collect();
    const SHOWN: usize = 4;
    let head = all
        .iter()
        .take(SHOWN)
        .map(|s| s.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    if all.len() > SHOWN {
        t("ratings.more")
            .replace("{list}", &head)
            .replace("{n}", &(all.len() - SHOWN).to_string())
    } else {
        head
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(stream: &[&str], rent: &[&str], buy: &[&str]) -> WatchProviders {
        let v = |x: &[&str]| x.iter().map(|s| s.to_string()).collect();
        WatchProviders {
            region: "US".into(),
            stream: v(stream),
            rent: v(rent),
            buy: v(buy),
        }
    }

    #[test]
    fn where_to_watch_wording() {
        assert_eq!(providers_line(&w(&[], &[], &[])), None);
        assert_eq!(
            providers_line(&w(&["Netflix"], &["Apple TV"], &["Apple TV", "Vudu"])).as_deref(),
            Some(
                "Where to watch (US): Stream on Netflix \u{00b7} Rent on Apple TV \u{00b7} Buy on Vudu"
            )
        );
        assert_eq!(
            providers_line(&w(&["A", "B", "C", "D", "E", "F"], &[], &[])).as_deref(),
            Some("Where to watch (US): Stream on A, B, C, D and 2 more")
        );
    }
}
