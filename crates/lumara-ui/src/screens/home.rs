//! Home screen.
//!
//! - Signed out: a welcome panel that leads to "Connect a server".
//! - Signed in: an optional spotlight banner taking turns between the newest
//!   films and shows (see `spotlight`), and the
//!   rows chosen in Settings → Home screen, in the chosen order. Each row
//!   loads on its own, shows placeholder cards while loading, and hides itself
//!   if it ends up empty (e.g. nothing in progress). The personalised rows
//!   come from the on-device taste engine (see `taste_rows`).

use dioxus::prelude::*;
use lumara_core::model::{ItemQuery, LibraryKind, MediaItem, SortOrder};

use crate::app::{Route, use_initial_focus};
use crate::companion::use_companion;
use crate::components::{Button, CardStyle, PlaceholderCard, Row};
use crate::i18n::{row_label, t};
use crate::media::{LibraryCard, MediaCard};
use crate::screens::spotlight::Spotlight;
use crate::session::{Status, use_connection};
use crate::state::use_app;

/// Cards per home row.
const ROW_LIMIT: u32 = 20;

/// The Home screen.
#[component]
pub fn Home() -> Element {
    let conn = use_connection();
    match *conn.status.read() {
        Status::Ready => rsx! { SignedInHome {} },
        Status::Restoring => {
            rsx! { crate::fault::screens::Loading { text: t("home.restoring").to_string() } }
        }
        Status::SignedOut => rsx! { Welcome {} },
    }
}

#[component]
fn Welcome() -> Element {
    let nav = navigator();
    let state = use_app();
    use_initial_focus("hero-connect");
    let style = card_style(&state);
    // Served by the Companion plugin: the server is known, so it's just sign-in.
    let hosted = use_hook(|| lumara_platform::hosted::hosted_server().is_some());
    let (body, action) = if hosted {
        ("home.welcome.body_hosted", "accounts.sign_in")
    } else {
        ("home.welcome.body", "home.welcome.connect")
    };
    rsx! {
        div { class: "lm-hero lm-glass",
            h1 { "{t(\"home.welcome.title\")}" }
            p { "{t(body)}" }
            Button { id: "hero-connect", label: t(action).to_string(), primary: true,
                onactivate: move |_| { nav.push(Route::Connect {}); } }
            Button { id: "hero-customize", label: t("home.welcome.customize").to_string(),
                onactivate: move |_| { nav.push(Route::Settings { section: "home".into() }); } }
        }
        // Placeholder rows show the layout settings even before signing in.
        for row in home_rows(&state) {
            Row { key: "{row}", id: row.clone(), title: row_label(&row).to_string(),
                for i in 0..8 {
                    PlaceholderCard { key: "{row}-{i}", id: format!("{row}-{i}"), group: row.clone(), style }
                }
            }
        }
    }
}

/// The card style chosen in Settings > Home screen.
pub(crate) fn card_style(state: &crate::state::AppState) -> CardStyle {
    state
        .resolve("home.card_style")
        .and_then(|r| r.value.as_str().map(CardStyle::from_id))
        .unwrap_or(CardStyle::Poster)
}

fn home_rows(state: &crate::state::AppState) -> Vec<String> {
    state
        .resolve("home.rows")
        .and_then(|r| r.value.as_list().map(<[String]>::to_vec))
        .unwrap_or_default()
}

#[component]
fn SignedInHome() -> Element {
    let state = use_app();
    let hero_on = state
        .resolve("home.hero")
        .and_then(|r| r.value.as_str().map(|s| s == "spotlight"))
        .unwrap_or(true);
    let mut rows = home_rows(&state);
    // Kid profiles don't get the request rows (Discover is behind the PIN).
    if crate::kids::use_kids().locked() {
        rows.retain(|r| r != "watchlist" && r != "discover_trending");
    }
    use_initial_focus(if hero_on { "hero-details" } else { "" });
    // Load the library list once; the spotlight and rows read it from the
    // connection instead of each asking the server.
    let mut conn = use_connection();
    use_future(move || async move { conn.ensure_libraries().await });
    let hero_count = state
        .resolve("home.hero_count")
        .and_then(|r| r.value.as_int())
        .unwrap_or(5)
        .clamp(2, 10) as usize;
    let hero_mix = state.choice("home.hero_mix", "mixed");
    let hero_interval = state
        .choice("home.hero_interval", "8")
        .parse::<u64>()
        .unwrap_or(8);
    rsx! {
        if hero_on {
            // Keyed list (a key on a lone child is ignored): a new count or
            // mix setting remounts the spotlight so it fetches again.
            for k in [hero_count] {
                Spotlight { key: "{k}-{hero_mix}", count: k, interval: hero_interval, mix: hero_mix.clone() }
            }
        }
        for row in rows {
            if row == "bookmarks" {
                crate::screens::bookmarks_row::BookmarksRow { key: "{row}" }
            } else if row == "server_lists" {
                crate::screens::list_rows::ServerListRows { key: "{row}" }
            } else if row == "watching_now" {
                crate::screens::household::WatchingNowRow { key: "{row}" }
            } else if row == "watchlist" {
                crate::requests::cards::WatchlistRow { key: "{row}" }
            } else if let Some(kind) = crate::screens::taste_rows::TasteRowKind::from_id(&row) {
                crate::screens::taste_rows::TasteRow { key: "{row}", kind }
            } else if row == "discover_trending" {
                crate::requests::cards::DiscoverRowView { key: "{row}", row: lumara_integrations::DiscoverRow::Trending,
                    title: crate::i18n::row_label("discover_trending").to_string() }
            } else {
                HomeRow { key: "{row}", row: row.clone() }
            }
        }
    }
}

/// "2012 · 12 min · PG · ★ 6.2" style line.
pub fn meta_line(item: &MediaItem) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(e) = &item.episode {
        if let (Some(s), Some(n)) = (e.season, e.episode) {
            parts.push(format!("{} · S{s} E{n}", e.series_name));
        }
    } else if let Some(y) = item.year {
        parts.push(y.to_string());
    }
    if let Some(m) = item.runtime_minutes {
        parts.push(if m >= 60 {
            format!("{}h {}m", m / 60, m % 60)
        } else {
            format!("{m} min")
        });
    }
    if let Some(r) = &item.official_rating {
        parts.push(r.clone());
    }
    if let Some(c) = item.community_rating {
        parts.push(format!("★ {}", crate::i18n::decimal(c.into(), 1, 1)));
    }
    parts.join(" · ")
}

/// One home row, loaded independently.
#[component]
fn HomeRow(row: String) -> Element {
    let conn = use_connection();
    let companion = use_companion();
    let state = use_app();
    let style = card_style(&state);
    let row_for_load = row.clone();
    let actions = crate::item_actions::use_item_actions();
    let data = use_resource(move || {
        let row = row_for_load.clone();
        // Reload after a change from the actions menu (watched, favorite...).
        let _ = actions.revision.read();
        async move {
            let server = conn.server()?;
            // Only rows that need the shared library list subscribe to it
            // (read before any await, so they re-run when it arrives). Other
            // rows must not, or they'd fetch twice.
            let needs_libs = matches!(
                row.as_str(),
                "recently_added_movies"
                    | "recently_added_shows"
                    | "recently_added_music"
                    | "libraries"
            );
            let libs = if needs_libs {
                conn.libraries.read().clone()
            } else {
                None
            };
            if needs_libs && libs.is_none() {
                return Some(RowData::Loading);
            }
            let libs = libs.unwrap_or_default();
            let lib_of = |kind: LibraryKind| libs.iter().find(|l| l.kind == kind).cloned();
            let items = match row.as_str() {
                "continue_watching" => server.continue_watching(ROW_LIMIT).await.ok()?,
                "next_up" => server.next_up(ROW_LIMIT).await.ok()?,
                "recently_added_movies" | "recently_added_shows" | "recently_added_music" => {
                    let kind = match row.as_str() {
                        "recently_added_movies" => LibraryKind::Movies,
                        "recently_added_shows" => LibraryKind::Shows,
                        _ => LibraryKind::Music,
                    };
                    // Hidden when the person has no library of that kind.
                    let first = lib_of(kind)?;
                    // Across all of that kind's libraries; one library on
                    // servers that can't do that.
                    match server.latest_of_kind(kind, ROW_LIMIT).await {
                        Err(lumara_core::CoreError::Unsupported { .. }) => {
                            server.latest(&first.id, ROW_LIMIT).await.ok()?
                        }
                        other => other.ok()?,
                    }
                }
                "favorites" => {
                    let q = ItemQuery {
                        favorites: true,
                        sort: SortOrder::Title,
                        limit: ROW_LIMIT,
                        ..Default::default()
                    };
                    server.items(&q).await.ok()?.items
                }
                "libraries" => return Some(RowData::Libraries(libs.clone())),
                _ => return None,
            };
            Some(RowData::Items(items))
        }
    });
    let title = row_label(&row).to_string();
    // Continue watching and Next up also leave out titles the viewer removed
    // from those rows (Companion plugin); other rows only skip hidden ones.
    let resume_row = row == "continue_watching" || row == "next_up";
    let shows = move |i: &MediaItem| {
        if resume_row {
            companion.visible(i) && companion.visible_in_resume(i)
        } else {
            companion.visible(i)
        }
    };
    match data.read().clone() {
        None | Some(Some(RowData::Loading)) => rsx! {
            Row { id: row.clone(), title,
                for i in 0..6 { PlaceholderCard { key: "{i}", id: format!("{row}-ph-{i}"), group: row.clone(), style } }
            }
        },
        Some(None) => rsx! {},
        Some(Some(RowData::Items(items))) if !items.iter().any(shows) => rsx! {},
        Some(Some(RowData::Items(items))) => {
            // Rows of episodes read better as landscape stills.
            let row_style = if row == "continue_watching" || row == "next_up" {
                CardStyle::Landscape
            } else {
                style
            };
            rsx! {
                Row { id: row.clone(), title,
                    for item in items.into_iter().filter(|i| shows(i)) {
                        MediaCard { key: "{item.id}", item: item.clone(), style: row_style, group: row.clone() }
                    }
                }
            }
        }
        Some(Some(RowData::Libraries(libs))) => rsx! {
            Row { id: row.clone(), title,
                for lib in libs { LibraryCard { key: "{lib.id}", library: lib.clone(), group: row.clone() } }
                crate::screens::pick::PickTile { group: row.clone() }
            }
        },
    }
}

#[derive(Clone, PartialEq)]
enum RowData {
    /// Waiting for shared data (the library list).
    Loading,
    Items(Vec<MediaItem>),
    Libraries(Vec<lumara_core::model::Library>),
}
