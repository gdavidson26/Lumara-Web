//! The spotlight: the large banner at the top of Home, taking turns between
//! your newest films and shows.
//!
//! - **What it shows:** films and shows, alternating between the two (so a
//!   batch of new films doesn't crowd out the shows), skipping any without
//!   backdrop art. Which titles is the `home.hero_mix` setting: by default a
//!   shuffled pool of recent additions and random picks from the library,
//!   drawn again every time Home opens (a refresh, coming back from a
//!   video), so it isn't the same five each time; "newest" keeps the latest
//!   additions; "random" draws from the whole library. How many is
//!   `home.hero_count` (2 to 10, default 5); when there are none it falls
//!   back to what you're watching.
//! - **Changing slides:** every `home.hero_interval` seconds the next title
//!   crossfades in. Pointing at the banner pauses it. Under the banner a pill
//!   marks the current title and fills up as its time runs out; a dot stands
//!   for each of the others and can be clicked to jump to it.
//! - **Cost on TVs:** only the current, previous (while it fades out) and next
//!   (so its image is ready) slides are in the page, and the timer redraws
//!   nothing until the slide changes; the pill's fill is a CSS animation.

use std::collections::VecDeque;
use std::time::Duration;

use dioxus::prelude::*;
use lumara_core::model::{ItemKind, ItemQuery, MediaItem, SortOrder};

use crate::app::Route;
use crate::companion::use_companion;
use crate::components::Button;
use crate::i18n::t;
use crate::media::{Artwork, hero_images, use_backdrop};
use crate::screens::home::meta_line;
use crate::session::use_connection;

/// How long the crossfade takes, in ms. Keep in step with
/// `.lm-hero-layer` in the CSS.
const FADE_MS: u64 = 900;

/// How often the auto-advance timer checks the clock.
const TICK_MS: u64 = 100;

/// Picks up to `n` slides from items sorted newest first: films and shows
/// alternately (falling back to whichever is left), only ones with a backdrop.
pub fn pick_slides(items: Vec<MediaItem>, n: usize) -> Vec<MediaItem> {
    let (mut films, mut shows): (VecDeque<MediaItem>, VecDeque<MediaItem>) = items
        .into_iter()
        .filter(|i| i.backdrop.is_some())
        .filter(|i| matches!(i.kind, ItemKind::Movie | ItemKind::Series))
        .partition(|i| i.kind == ItemKind::Movie);
    let mut out = Vec::with_capacity(n);
    let mut film_turn = true;
    while out.len() < n && !(films.is_empty() && shows.is_empty()) {
        let next = if film_turn {
            films.pop_front().or_else(|| shows.pop_front())
        } else {
            shows.pop_front().or_else(|| films.pop_front())
        };
        out.extend(next);
        film_turn = !film_turn;
    }
    out
}

/// Combines the recent and random lists into one pool, without repeats.
/// With `shuffle` the pool is shuffled (by `seed`), so each visit to Home
/// starts the spotlight on a different set; without it the recent list
/// keeps its newest-first order.
pub fn slide_pool(
    recent: Vec<MediaItem>,
    random: Vec<MediaItem>,
    shuffle: bool,
    seed: u64,
) -> Vec<MediaItem> {
    let mut pool: Vec<MediaItem> = Vec::with_capacity(recent.len() + random.len());
    for item in recent.into_iter().chain(random) {
        if !pool.iter().any(|p| p.id == item.id) {
            pool.push(item);
        }
    }
    if shuffle {
        crate::queue::shuffle_in_place(&mut pool, seed);
    }
    pool
}

/// The banner. `count` and `interval` (seconds) come from Settings; Home
/// remounts this when `count` changes so the slides are fetched again.
#[component]
pub fn Spotlight(count: usize, interval: u64, mix: String) -> Element {
    let conn = use_connection();
    let nav = navigator();
    let mut backdrop = use_backdrop();
    let companion = use_companion();
    let slides = use_resource(move || {
        // Read outside the future so hiding a title picks new slides.
        let hidden = companion.hidden.read().clone();
        let mix = mix.clone();
        async move {
            let server = conn.server()?;
            // Extra in each list, since some won't have backdrop art.
            let query = |sort, limit: usize| ItemQuery {
                kinds: vec![ItemKind::Movie, ItemKind::Series],
                sort,
                limit: limit as u32,
                ..Default::default()
            };
            let recent = if mix == "random" {
                Vec::new()
            } else {
                // "newest" needs just enough; the mix draws from a wider
                // recent pool so it varies between visits.
                let n = if mix == "newest" {
                    count * 4
                } else {
                    count * 6
                };
                server
                    .items(&query(SortOrder::DateAdded, n))
                    .await
                    .map(|p| p.items)
                    .unwrap_or_default()
            };
            let random = if mix == "newest" {
                Vec::new()
            } else {
                server
                    .items(&query(SortOrder::Random, count * 4))
                    .await
                    .map(|p| p.items)
                    .unwrap_or_default()
            };
            let pool: Vec<MediaItem> =
                slide_pool(recent, random, mix != "newest", crate::queue::seed())
                    .into_iter()
                    .filter(|i| !hidden.contains(&i.id))
                    .collect();
            let mut picked = pick_slides(pool, count);
            if picked.is_empty() {
                picked = server.continue_watching(1).await.unwrap_or_default();
            }
            Some(picked)
        }
    });

    let mut index = use_signal(|| 0usize);
    // The slide fading out, kept in the page until its fade ends.
    let mut leaving = use_signal(|| None::<usize>);
    let mut hovering = use_signal(|| false);

    let mut go_to = move |next: usize| {
        let cur = *index.peek();
        if next == cur {
            return;
        }
        leaving.set(Some(cur));
        index.set(next);
        spawn(async move {
            crate::time::sleep(Duration::from_millis(FADE_MS)).await;
            if *leaving.peek() == Some(cur) {
                leaving.set(None);
            }
        });
    };

    // Auto-advance. Time only counts while the pointer isn't on the banner,
    // and starts over whenever the slide changes (a click on a dot too).
    use_future(move || async move {
        let mut seen = *index.peek();
        let mut elapsed = 0u64;
        loop {
            crate::time::sleep(Duration::from_millis(TICK_MS)).await;
            let n = slides
                .peek()
                .as_ref()
                .and_then(|s| s.as_ref())
                .map_or(0, Vec::len);
            let cur = *index.peek();
            if cur != seen {
                seen = cur;
                elapsed = 0;
            }
            if n < 2 || *hovering.peek() {
                continue;
            }
            elapsed += TICK_MS;
            if elapsed >= interval * 1000 {
                go_to((cur + 1) % n);
            }
        }
    });

    let list = match slides.read().clone() {
        Some(Some(list)) if !list.is_empty() => list,
        _ => return rsx! { div { class: "lm-spotlight lm-spotlight-empty" } },
    };
    let n = list.len();
    let cur = index().min(n - 1);
    let next = (cur + 1) % n;
    let out = leaving().filter(|i| *i < n && *i != cur);
    let item = list[cur].clone();
    let (back, _, logo) = hero_images(&item);
    // The spotlight also tints the whole screen.
    if let Some(b) = back
        && backdrop.url.peek().as_ref() != Some(&b)
    {
        backdrop.url.set(Some(b));
    }
    let meta = meta_line(&item);
    let open_list = list.clone();

    rsx! {
        section {
            class: "lm-spotlight",
            "aria-label": "{item.title}",
            "aria-roledescription": "carousel",
            onmouseenter: move |_| hovering.set(true),
            onmouseleave: move |_| hovering.set(false),
            for (i, slide) in list.iter().enumerate() {
                if i == cur || Some(i) == out || i == next {
                    {
                        let (art, hash, _) = hero_images(slide);
                        let state = if i == cur { "active" } else if Some(i) == out { "out" } else { "next" };
                        rsx! {
                            div { key: "{slide.id}", class: "lm-hero-layer", "data-state": state, "aria-hidden": "true",
                                Artwork { src: art, blurhash: hash, aspect: 16.0 / 9.0, alt: String::new(), class: "lm-spotlight-art".to_string() }
                            }
                        }
                    }
                }
            }
            div { class: "lm-spotlight-shade" }
            div { class: "lm-spotlight-body",
                // Keyed by title so each one animates in; the button below
                // stays put, so focus on it survives a slide change.
                for k in [item.id.clone()] {
                    div { key: "{k}", class: "lm-hero-text",
                        if let Some(l) = logo.clone() {
                            img { class: "lm-logo", src: "{l}", alt: "{item.title}" }
                        } else {
                            h1 { class: "lm-spotlight-title", "{item.title}" }
                        }
                        p { class: "lm-meta", "{meta}" }
                        if let Some(o) = item.overview.clone() { p { class: "lm-overview lm-clamp-3", "{o}" } }
                    }
                }
                Button { id: "hero-details", group: "hero".to_string(), label: t("home.more_info").to_string(), primary: true,
                    onactivate: move |_| {
                        let i = (*index.peek()).min(open_list.len() - 1);
                        nav.push(Route::Details { id: open_list[i].id.clone() });
                    } }
            }
            if n > 1 {
                div { class: "lm-hero-dots", "data-paused": if hovering() { "true" } else { "false" },
                    for i in 0..n {
                        if i == cur {
                            // Keyed by slide, so the fill starts over each time.
                            span { key: "pill-{cur}", class: "lm-hero-pill", role: "img",
                                "aria-label": t("home.spotlight_show").replace("{n}", &(i + 1).to_string()).replace("{total}", &n.to_string()),
                                span { class: "lm-hero-fill", style: "animation-duration: {interval}s" }
                            }
                        } else {
                            button { key: "dot-{i}", class: "lm-hero-dot", r#type: "button", tabindex: "-1",
                                "aria-label": t("home.spotlight_show").replace("{n}", &(i + 1).to_string()).replace("{total}", &n.to_string()),
                                onclick: move |_| go_to(i),
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumara_core::model::{ImageKind, ImageRef};

    fn item(id: &str, kind: ItemKind, art: bool) -> MediaItem {
        let mut i: MediaItem = serde_json::from_value(serde_json::json!({
            "id": id, "kind": "Movie", "title": id, "year": null, "overview": null,
            "tagline": null, "official_rating": null, "community_rating": null,
            "critic_rating": null, "runtime_minutes": null, "genres": [],
            "primary": null, "backdrop": null, "logo": null, "thumb": null,
            "series_primary": null, "episode": null,
            "user": {"played": false, "favorite": false, "progress_percent": null,
                     "resume_seconds": null, "unplayed_count": null},
            "people": [], "child_count": null
        }))
        .unwrap();
        i.kind = kind;
        if art {
            i.backdrop = Some(ImageRef {
                item_id: id.into(),
                kind: ImageKind::Backdrop,
                tag: "t".into(),
                blurhash: None,
            });
        }
        i
    }

    fn ids(v: &[MediaItem]) -> Vec<&str> {
        v.iter().map(|i| i.id.as_str()).collect()
    }

    #[test]
    fn pool_has_no_repeats_and_shuffles_by_seed() {
        let recent = vec![
            item("a", ItemKind::Movie, true),
            item("b", ItemKind::Series, true),
        ];
        let random = vec![
            item("b", ItemKind::Series, true),
            item("c", ItemKind::Movie, true),
        ];
        let plain = slide_pool(recent.clone(), random.clone(), false, 1);
        assert_eq!(ids(&plain), vec!["a", "b", "c"]);
        // Different visits (seeds) give different orders of the same titles.
        let orders: std::collections::HashSet<Vec<String>> = (1..20u64)
            .map(|s| {
                slide_pool(recent.clone(), random.clone(), true, s * 7919)
                    .iter()
                    .map(|i| i.id.clone())
                    .collect()
            })
            .collect();
        assert!(orders.len() > 1);
        assert!(orders.iter().all(|o| o.len() == 3));
    }

    #[test]
    fn alternates_films_and_shows_and_skips_missing_art() {
        let items = vec![
            item("f1", ItemKind::Movie, true),
            item("f2", ItemKind::Movie, false),
            item("f3", ItemKind::Movie, true),
            item("f4", ItemKind::Movie, true),
            item("s1", ItemKind::Series, true),
            item("e1", ItemKind::Episode, true),
        ];
        assert_eq!(ids(&pick_slides(items, 5)), vec!["f1", "s1", "f3", "f4"]);
    }

    #[test]
    fn stops_at_the_count() {
        let items = (0..20)
            .map(|i| item(&format!("f{i}"), ItemKind::Movie, true))
            .collect();
        assert_eq!(pick_slides(items, 2).len(), 2);
    }
}
