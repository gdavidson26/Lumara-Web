//! Media building blocks: artwork, cards, and the screen backdrop.
//!
//! Every screen that shows a title uses these, so cards look and behave the
//! same everywhere (CLAUDE.md §12).

use dioxus::prelude::*;
use lumara_core::model::{ImageRef, ItemKind, Library, MediaItem};
use lumara_core::server::ImageSize;

use crate::app::Route;
use crate::artwork::{Screen, placeholder_data_url, request_width};
use crate::components::CardStyle;
use crate::focus::Focusable;
use crate::i18n::t;
use crate::session::Connection;
use crate::state::AppState;

/// The image behind the whole screen. Cards set it when focused, so the room
/// takes on the colours of whatever you're looking at.
#[derive(Clone, Copy)]
pub struct Backdrop {
    /// Current backdrop image URL.
    pub url: Signal<Option<String>>,
}

/// Returns the backdrop handle from context.
pub fn use_backdrop() -> Backdrop {
    use_context::<Backdrop>()
}

/// Builds an image URL sized for an element `width_rem` wide.
///
/// Reads context directly (not a hook), so it's safe to call in loops.
pub fn sized_url(image: &ImageRef, width_rem: f64) -> Option<String> {
    let conn = consume_context::<Connection>();
    let app = consume_context::<AppState>();
    let server = conn.server()?;
    let appearance = app.appearance();
    let width = request_width(width_rem, Screen::current(), appearance.text_scale);
    Some(server.image_url(image, quality_size(width, 90, &appearance.image_quality)))
}

/// URL for art drawn across the whole screen (hero and title backdrops),
/// sized to the viewport times the pixel ratio (see
/// [`crate::artwork::full_width_request`]).
pub fn full_width_url(image: &ImageRef) -> Option<String> {
    let conn = consume_context::<Connection>();
    let app = consume_context::<AppState>();
    let server = conn.server()?;
    let appearance = app.appearance();
    let width = crate::artwork::full_width_request(Screen::current());
    Some(server.image_url(image, quality_size(width, 90, &appearance.image_quality)))
}

/// Applies the image quality setting to a request.
///
/// - Automatic: exactly the drawn size at the given quality.
/// - Data saver: 60% of the size, quality 70 (about a third of the bytes).
/// - High: 25% larger, quality 95, for sharp art on very close screens.
/// - Original: the server's full-size image (the server never upscales).
pub fn quality_size(width: u32, quality: u8, setting: &str) -> ImageSize {
    match setting {
        "saver" => ImageSize {
            width: (width as f64 * 0.6).round() as u32,
            quality: 70,
        },
        "high" => ImageSize {
            width: (width as f64 * 1.25).round() as u32,
            quality: 95,
        },
        "original" => ImageSize {
            width: 7680,
            quality: 100,
        },
        _ => ImageSize { width, quality },
    }
}

/// Backdrop URL for an item: crisp on glass tier A (live blur does the rest),
/// server-blurred on tier B so 2020 TVs don't have to blur in the browser.
pub fn backdrop_url(item: &MediaItem) -> Option<String> {
    let conn = consume_context::<Connection>();
    let app = consume_context::<AppState>();
    let server = conn.server()?;
    let image = item.backdrop.as_ref().or(item.thumb.as_ref())?;
    let screen = Screen::current();
    let appearance = app.appearance();
    Some(match appearance.tier {
        crate::theme::GlassTier::A => server.image_url(
            image,
            quality_size(
                request_width(80.0, screen, 1.0).min(1920),
                80,
                &appearance.image_quality,
            ),
        ),
        _ => server.blurred_image_url(
            image,
            ImageSize {
                width: 640,
                quality: 60,
            },
            30,
        ),
    })
}

/// Whether Spoiler Guard covers `item`: an episode not yet watched, in a
/// show the viewer guarded. Reads the Companion list, so callers re-render
/// when it changes.
pub fn spoiler_guarded(item: &MediaItem) -> bool {
    if item.kind != ItemKind::Episode || item.user.played {
        return false;
    }
    let Some(ep) = item.episode.as_ref() else {
        return false;
    };
    consume_context::<crate::companion::Companion>().is_guarded(&ep.series_id)
}

/// A heavily blurred, small copy of an image from the server, for spoilers.
/// Small and low quality on purpose: after a blur of 40 nothing more shows.
pub fn guarded_url(image: &ImageRef) -> Option<String> {
    let server = consume_context::<Connection>().server()?;
    Some(server.blurred_image_url(
        image,
        ImageSize {
            width: 320,
            quality: 50,
        },
        40,
    ))
}

/// An image with a BlurHash placeholder that fades to the real thing.
#[component]
pub fn Artwork(
    src: Option<String>,
    blurhash: Option<String>,
    /// Width / height of the slot, used to decode the placeholder.
    aspect: f64,
    #[props(default)] alt: String,
    #[props(default)] class: String,
    /// Drawn in the slot when there's no image (or it fails to load): the
    /// title on a card, initials for a person. Hidden from screen readers,
    /// which hear the name from the card itself.
    #[props(default)]
    fallback: String,
) -> Element {
    // Callers key cards by item id, so a new image always means a fresh component.
    let mut loaded = use_signal(|| false);
    let mut failed = use_signal(|| false);
    let placeholder = blurhash
        .as_deref()
        .and_then(|h| placeholder_data_url(h, aspect));
    let style = placeholder
        .map(|p| format!("background-image: url({p});"))
        .unwrap_or_default();
    rsx! {
        div { class: "lm-art {class}", style: "{style}", "data-loaded": "{loaded()}",
            if let Some(src) = src.filter(|_| !failed()) {
                img {
                    src: "{src}",
                    alt: "{alt}",
                    loading: "lazy",
                    decoding: "async",
                    draggable: "false",
                    onload: move |_| loaded.set(true),
                    onerror: move |_| failed.set(true),
                }
            } else if !fallback.is_empty() {
                span { class: "lm-art-fallback", "aria-hidden": "true", "{fallback}" }
            }
        }
    }
}

/// Up to two initials for a person or name without a picture ("Jonah Reyes"
/// gives "JR", "Cher" gives "C").
pub fn initials(name: &str) -> String {
    name.split_whitespace()
        .filter_map(|w| w.chars().find(|c| c.is_alphanumeric()))
        .take(2)
        .flat_map(char::to_uppercase)
        .collect()
}

/// "4K", "1080p", "720p" or "SD" for a picture size. Width wins: a 2.39:1
/// film at 1920x804 is still 1080p.
pub fn quality_label(width: u32, height: u32) -> Option<&'static str> {
    if width >= 3200 || height >= 1800 {
        Some("4K")
    } else if width >= 1800 || height >= 1000 {
        Some("1080p")
    } else if width >= 1200 || height >= 700 {
        Some("720p")
    } else if width > 0 {
        Some("SD")
    } else {
        None
    }
}

/// "Dolby Vision", "HDR10" or "HLG" from an item's video stream, if known.
pub fn range_label(item: &MediaItem) -> Option<&'static str> {
    use lumara_core::playback::{StreamKind, VideoRange};
    match item
        .streams
        .iter()
        .find(|s| s.kind == StreamKind::Video)?
        .range
    {
        VideoRange::DolbyVision => Some("Dolby Vision"),
        VideoRange::Hdr10 => Some("HDR10"),
        VideoRange::Hlg => Some("HLG"),
        VideoRange::Sdr => None,
    }
}

/// Short audio tag for a poster: Atmos, DTS:X or TrueHD when the main track
/// has them, else 7.1 or 5.1; nothing for stereo. Needs the item's streams
/// (rows ask for them while the HDR or audio tag is on).
pub fn audio_tag(item: &MediaItem) -> Option<&'static str> {
    use lumara_core::playback::StreamKind;
    let audio: Vec<_> = item
        .streams
        .iter()
        .filter(|s| s.kind == StreamKind::Audio)
        .collect();
    let a = audio.iter().find(|s| s.is_default).or(audio.first())?;
    let profile = a.profile.as_deref().unwrap_or("").to_ascii_lowercase();
    if profile.contains("atmos") {
        return Some("Atmos");
    }
    match (a.codec.as_str(), a.channels) {
        ("dts", _) if profile.contains("x") && !profile.contains("ma") => Some("DTS:X"),
        ("truehd", _) => Some("TrueHD"),
        (_, Some(8)) => Some("7.1"),
        (_, Some(6)) => Some("5.1"),
        _ => None,
    }
}

/// The corner tags on a poster, per the Home screen settings.
fn poster_tags(
    item: &MediaItem,
    quality: bool,
    hdr: bool,
    rating: bool,
    audio: bool,
) -> Vec<String> {
    let mut tags = Vec::new();
    if quality
        && let (Some(w), Some(h)) = (item.width, item.height)
        && let Some(q) = quality_label(w, h)
    {
        tags.push(q.to_string());
    }
    if hdr && let Some(r) = range_label(item) {
        tags.push(if r == "Dolby Vision" {
            "DV".to_string()
        } else {
            r.to_string()
        });
    }
    if audio && let Some(a) = audio_tag(item) {
        tags.push(a.to_string());
    }
    if rating && let Some(r) = item.community_rating.filter(|r| *r > 0.0) {
        tags.push(format!("\u{2605} {}", crate::i18n::decimal(r.into(), 1, 1)));
    }
    tags
}

/// Card width in rem for each style (must match the stylesheet).
fn card_width(style: CardStyle) -> f64 {
    match style {
        CardStyle::Poster => 9.0,
        CardStyle::Landscape => 15.0,
        CardStyle::Compact => 6.5,
    }
}

/// Picks the image a card should show for its style. `show_art`: the
/// viewer prefers the show's artwork to episode stills (`home.episode_art`).
pub(crate) fn card_image(
    item: &MediaItem,
    style: CardStyle,
    show_art: bool,
) -> (Option<&ImageRef>, f64) {
    match style {
        // The show's wide art: the thumb or backdrop the episode borrows
        // from its series (images owned by another item), else its own.
        CardStyle::Landscape if item.kind == ItemKind::Episode && show_art => (
            item.thumb
                .as_ref()
                .filter(|i| i.item_id != item.id)
                .or(item.backdrop.as_ref().filter(|i| i.item_id != item.id))
                .or(item.thumb.as_ref())
                .or(item.primary.as_ref()),
            16.0 / 9.0,
        ),
        // An episode's own still (its Primary image) beats the thumb it
        // borrows from its series, or every episode would look the same.
        CardStyle::Landscape if item.kind == ItemKind::Episode => (
            item.thumb
                .as_ref()
                .filter(|i| i.item_id == item.id)
                .or(item.primary.as_ref())
                .or(item.thumb.as_ref())
                .or(item.backdrop.as_ref()),
            16.0 / 9.0,
        ),
        CardStyle::Landscape => (
            item.thumb
                .as_ref()
                .or(item.backdrop.as_ref())
                .or(item.primary.as_ref()),
            16.0 / 9.0,
        ),
        _ => {
            // Episodes show their series poster in poster rows.
            let poster = if item.kind == ItemKind::Episode {
                item.series_primary.as_ref().or(item.primary.as_ref())
            } else {
                item.primary.as_ref()
            };
            // Album covers and artist photos are square.
            let aspect = if is_music(item.kind) { 1.0 } else { 2.0 / 3.0 };
            (poster, aspect)
        }
    }
}

/// Albums, artists and tracks: square artwork, artist names under titles.
pub fn is_music(kind: ItemKind) -> bool {
    matches!(kind, ItemKind::Album | ItemKind::Artist | ItemKind::Track)
}

/// The artists of an album or track, joined for display.
pub fn artist_names(item: &MediaItem) -> String {
    item.music
        .as_ref()
        .map(|m| {
            m.artists
                .iter()
                .map(|(_, name)| name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default()
}

/// Secondary line under a card title.
fn subtitle(item: &MediaItem) -> String {
    if matches!(item.kind, ItemKind::Album | ItemKind::Track) {
        let artists = artist_names(item);
        return match (artists.is_empty(), item.year) {
            (false, Some(y)) if item.kind == ItemKind::Album => format!("{artists} \u{00b7} {y}"),
            (false, _) => artists,
            (true, Some(y)) => y.to_string(),
            (true, None) => String::new(),
        };
    }
    match (&item.episode, item.year) {
        (Some(e), _) => match (e.season, e.episode) {
            (Some(s), Some(n)) => format!("{} · S{s} E{n}", e.series_name),
            _ => e.series_name.clone(),
        },
        (None, Some(y)) => y.to_string(),
        _ => String::new(),
    }
}

/// A focusable media card. OK opens the details page; focusing it sets the
/// screen backdrop.
#[component]
pub fn MediaCard(
    item: MediaItem,
    style: CardStyle,
    group: String,
    #[props(default)] focus_id: Option<String>,
    /// Extra work when the card gains focus (e.g. a grid loading its next page).
    #[props(default)]
    onfocused: Option<EventHandler<()>>,
    /// Replaces the second line (e.g. "Bookmark at 12:34").
    #[props(default)]
    sub_text: Option<String>,
    /// Plays from this second instead of opening the title's page (bookmarks).
    #[props(default)]
    play_from: Option<u64>,
    /// Where the card sits, so its actions menu can offer "Remove from ...".
    #[props(default)]
    origin: Option<crate::item_actions::Origin>,
) -> Element {
    let nav = navigator();
    let mut backdrop = use_backdrop();
    // A show's own episode list always shows stills: there, telling the
    // episodes apart is the point.
    let show_art = group != "episodes"
        && consume_context::<crate::state::AppState>().choice("home.episode_art", "episode")
            == "show";
    let (image, aspect) = card_image(&item, style, show_art);
    // Spoiler Guard: the episode's own pictures arrive already blurred by
    // the server, so the real still never reaches the screen.
    let guarded = spoiler_guarded(&item);
    let src = image.and_then(|i| {
        if guarded && i.item_id == item.id {
            guarded_url(i)
        } else {
            sized_url(i, card_width(style))
        }
    });
    let blurhash = image.and_then(|i| i.blurhash.clone());
    let bd = if guarded { None } else { backdrop_url(&item) };
    let style_class = match style {
        CardStyle::Landscape => "lm-card-landscape",
        // Album covers and artist photos are square in poster rows.
        CardStyle::Poster | CardStyle::Compact if is_music(item.kind) => match style {
            CardStyle::Compact => "lm-card-compact lm-card-square",
            _ => "lm-card-square",
        },
        CardStyle::Poster => "",
        CardStyle::Compact => "lm-card-compact",
    };
    let id = focus_id.unwrap_or_else(|| format!("{group}-{}", item.id));
    // A song opens its album (there's no page for one song, and music never
    // plays on the video player route); a channel starts playing.
    let (target, play_from) = match item.kind {
        ItemKind::Track => (
            item.music
                .as_ref()
                .and_then(|m| m.album_id.clone())
                .unwrap_or_else(|| item.id.clone()),
            play_from,
        ),
        ItemKind::Channel => (item.id.clone(), play_from.or(Some(0))),
        _ => (item.id.clone(), play_from),
    };
    let menu = consume_context::<crate::item_actions::ItemActions>();
    let menu_item = item.clone();
    let progress = shown_progress(item.user.progress_percent, item.user.played);
    let played = item.user.played;
    let unwatched = item
        .user
        .unplayed_count
        .filter(|n| *n > 0 && matches!(item.kind, ItemKind::Series | ItemKind::Season));
    let unwatched_label = unwatched
        .map(|n| crate::i18n::count(n as usize, "card.unwatched_one", "card.unwatched_count"))
        .unwrap_or_default();
    let title = item.title.clone();
    let sub = sub_text.unwrap_or_else(|| subtitle(&item));
    let app = consume_context::<crate::state::AppState>();
    let tags = poster_tags(
        &item,
        app.flag("home.tag_quality", true),
        app.flag("home.tag_hdr", false),
        app.flag("home.tag_rating", false),
        app.flag("home.tag_audio", false),
    );
    let tag_pos = app.choice("home.tag_position", "top");
    rsx! {
        Focusable {
            id: "{id}",
            group: group,
            class: "lm-card {style_class}",
            role: "listitem",
            label: format!("{title}. {sub}"),
            onfocus: move |_| {
                if bd.is_some() {
                    backdrop.url.set(bd.clone());
                }
                if let Some(h) = &onfocused {
                    h.call(());
                }
            },
            // Right-click, long press or the Menu key: the title's actions.
            oncontext: move |_| menu.open_from(menu_item.clone(), origin.clone().unwrap_or(crate::item_actions::Origin::Anywhere)),
            onactivate: move |_| {
                match play_from {
                    Some(start) => { nav.push(Route::Player { id: target.clone(), start }); }
                    None => { nav.push(Route::Details { id: target.clone() }); }
                }
            },
            div { class: "lm-card-frame",
                Artwork { src, blurhash, aspect, alt: title.clone(), class: "lm-card-art".to_string(), fallback: title.clone() }
                if let Some(p) = progress {
                    div { class: "lm-progress", div { class: "lm-progress-fill", style: "width: {p:.1}%;" } }
                }
                if played {
                    span { class: "lm-badge-played", "aria-label": "{t(\"card.watched\")}", "✓" }
                } else if let Some(n) = unwatched {
                    // Shows and seasons: how many episodes are left to watch.
                    span { class: "lm-badge-count", "aria-label": "{unwatched_label}", "{n}" }
                }
                if !tags.is_empty() {
                    div { class: "lm-card-tags", "data-pos": "{tag_pos}", "aria-hidden": "true",
                        for t in tags.iter() { span { key: "{t}", class: "lm-card-tag", "{t}" } }
                    }
                }
            }
            div { class: "lm-card-title", "{title}" }
            if !sub.is_empty() { div { class: "lm-card-sub", "{sub}" } }
        }
    }
}

/// How much of the progress bar to draw. A watched title has its check mark, so
/// a full bar says nothing more; one being watched again keeps its bar.
fn shown_progress(percent: Option<f64>, played: bool) -> Option<f64> {
    percent.filter(|p| *p > 0.0 && !(played && *p >= 99.0))
}

/// A library tile (wide card) that opens the library.
#[component]
pub fn LibraryCard(library: Library, group: String) -> Element {
    let nav = navigator();
    let src = library.image.as_ref().and_then(|i| sized_url(i, 15.0));
    let blurhash = library.image.as_ref().and_then(|i| i.blurhash.clone());
    let id = library.id.clone();
    let name = library.name.clone();
    rsx! {
        Focusable {
            id: "{group}-{id}",
            group: group,
            class: "lm-card lm-card-landscape lm-card-library",
            role: "listitem",
            label: name.clone(),
            onactivate: move |_| { nav.push(Route::Library { id: id.clone() }); },
            div { class: "lm-card-frame",
                Artwork { src, blurhash, aspect: 16.0 / 9.0, alt: name.clone(), class: "lm-card-art".to_string(), fallback: name.clone() }
                div { class: "lm-library-name", "{name}" }
            }
        }
    }
}

/// Picks the image for a hero banner: backdrop plus clear logo.
pub fn hero_images(item: &MediaItem) -> (Option<String>, Option<String>, Option<String>) {
    let back = item.backdrop.as_ref().or(item.thumb.as_ref());
    let back_url = back.and_then(full_width_url);
    let back_hash = back.and_then(|i| i.blurhash.clone());
    let logo_url = item.logo.as_ref().and_then(|i| sized_url(i, 24.0));
    (back_url, back_hash, logo_url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watched_titles_have_no_full_bar() {
        assert_eq!(shown_progress(Some(100.0), true), None);
        assert_eq!(shown_progress(Some(40.0), true), Some(40.0));
        assert_eq!(shown_progress(Some(40.0), false), Some(40.0));
        assert_eq!(shown_progress(Some(0.0), false), None);
        assert_eq!(shown_progress(None, false), None);
    }

    #[test]
    fn image_quality_settings() {
        assert_eq!(
            quality_size(400, 90, "auto"),
            ImageSize {
                width: 400,
                quality: 90
            }
        );
        assert_eq!(
            quality_size(400, 90, "saver"),
            ImageSize {
                width: 240,
                quality: 70
            }
        );
        assert_eq!(
            quality_size(400, 90, "high"),
            ImageSize {
                width: 500,
                quality: 95
            }
        );
        assert_eq!(quality_size(400, 90, "original").width, 7680);
    }
}

#[cfg(test)]
mod tag_tests {
    use super::*;

    #[test]
    fn initials_for_people_without_photos() {
        assert_eq!(initials("Jonah Reyes"), "JR");
        assert_eq!(initials("Cher"), "C");
        assert_eq!(initials("  ana   de armas "), "AD");
        assert_eq!(initials("(Narrator) Kim"), "NK");
        assert_eq!(initials(""), "");
    }

    #[test]
    fn quality_labels() {
        assert_eq!(quality_label(3840, 1606), Some("4K"));
        assert_eq!(quality_label(1920, 804), Some("1080p"));
        assert_eq!(quality_label(1280, 720), Some("720p"));
        assert_eq!(quality_label(720, 480), Some("SD"));
        assert_eq!(quality_label(0, 0), None);
    }
}
