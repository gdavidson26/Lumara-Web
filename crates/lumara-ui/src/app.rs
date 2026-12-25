//! The root component, routes, and the shell every screen sits in.

use std::rc::Rc;
use std::time::Duration;

use dioxus::prelude::*;
use dioxus_history::{MemoryHistory, provide_history_context};

use crate::companion::Companion;
use crate::focus::engine::Direction;
use crate::focus::keys::{self, RemoteKey, SequenceDetector};
use crate::focus::{FocusManager, Focusable, use_focus};
use crate::i18n::t;
use crate::icons::{Icon, IconView};
use crate::media::Backdrop;
use crate::screens::accounts::Accounts;
use crate::screens::admin::Admin;
use crate::screens::connect::Connect;
use crate::screens::details::Details;
use crate::screens::discover::title::RequestTitle;
use crate::screens::discover::{Discover, DiscoverAll};
use crate::screens::home::Home;
use crate::screens::library::Library;
use crate::screens::music::Music;
use crate::screens::notices::Notices;
use crate::screens::player::Player;
use crate::screens::requests::RequestsScreen;
use crate::screens::search::Search;
use crate::screens::settings::Settings;
use crate::screens::signin::SignIn;
use crate::screens::tag::{Genre, Studio};
use crate::session::{Connection, use_connection};
use crate::shortcuts::Action;
use crate::state::{AppState, use_app};

/// The whole stylesheet, embedded so the app needs no extra network or file
/// request at start-up (faster cold start on TVs, nothing to fail offline).
const CSS: &str = include_str!("../assets/lumara.css");

// Brand images (see `assets/brand/README.md`). The small L mark is used for
// every icon; the full logo with the wordmark is the start-up splash, which
// lives in the HTML shells (it has to show before this code loads).
/// Browser tab icon (16, 32 and 48 px in one file).
static FAVICON_ICO: Asset = asset!("/assets/brand/favicon.ico");
/// Sharper tab icon for browsers that prefer PNG.
static FAVICON_PNG: Asset = asset!("/assets/brand/favicon-32.png");
/// Home-screen icon on iPhone and iPad (dark background, iOS rounds it).
static APPLE_TOUCH_ICON: Asset = asset!("/assets/brand/apple-touch-icon.png");
/// The L mark beside the name in the top bar (96 px tall, shown at ~1.75rem).
static TOPBAR_MARK: Asset = asset!("/assets/brand/lumara-mark-96.png");

/// Longest the start-up splash waits for the saved server to answer. After
/// this Home shows its own "Signing you back in" state instead, so a slow or
/// unreachable server never leaves the person looking at a still logo.
const SPLASH_MAX: std::time::Duration = std::time::Duration::from_secs(6);

/// Every screen. Navigation history lives in memory (see [`App`]).
#[derive(Routable, Clone, PartialEq, Debug)]
#[rustfmt::skip]
pub enum Route {
    #[layout(Shell)]
        /// Home screen.
        #[route("/")]
        Home {},
        /// Add a server.
        #[route("/connect")]
        Connect {},
        /// Sign in to the server chosen on Connect.
        #[route("/signin")]
        SignIn {},
        /// A library grid.
        #[route("/library/:id")]
        Library {
            /// Library id.
            id: String,
        },
        /// Item details.
        #[route("/item/:id")]
        Details {
            /// Item id.
            id: String,
        },
        /// Films and shows in one genre, across libraries.
        #[route("/genre/:name")]
        Genre {
            /// Genre name, as the server lists it.
            name: String,
        },
        /// Films and shows from one studio or network.
        #[route("/studio/:name")]
        Studio {
            /// Studio name.
            name: String,
        },
        /// Now playing: the full music player.
        #[route("/music")]
        Music {},
        /// Search.
        #[route("/search")]
        Search {},
        /// Saved accounts.
        #[route("/accounts")]
        Accounts {},
        /// In-app notifications (the bell in the top bar).
        #[route("/notifications")]
        Notices {},
        /// Server administration (admins only).
        #[route("/server")]
        Admin {},
        /// Discover: titles to request, from Seerr through the Companion plugin.
        #[route("/discover")]
        Discover {},
        /// A whole discovery list or genre (`row` is `DiscoverRow::key`).
        #[route("/discover/:row")]
        DiscoverAll {
            /// Row key, e.g. "trending" or "movie-genre-28".
            row: String,
        },
        /// A title from Seerr that may not be in the library.
        #[route("/title/:media/:tmdb")]
        RequestTitle {
            /// "movie" or "tv".
            media: String,
            /// TMDB id.
            tmdb: u64,
        },
        /// Requests, downloads, calendar and problem reports.
        #[route("/requests/:tab", RequestsScreen)]
        Requests {
            /// Tab id, see `screens::requests::Tab::id`.
            tab: String,
        },
        /// Settings, opened at one section (e.g. "appearance").
        #[route("/settings/:section")]
        Settings {
            /// Section id, see `lumara_core::settings::Section::id`.
            section: String,
        },
    #[end_layout]
    /// Full-screen player (outside the shell: no top bar or backdrop).
    #[route("/play/:id/:start")]
    Player {
        /// Item id.
        id: String,
        /// Start position in whole seconds (0 = beginning).
        start: u64,
    },
}

/// Root component. Platform binaries launch this.
#[component]
pub fn App() -> Element {
    // In-memory history: packaged TV apps load from file:// URLs where path
    // routing breaks, and there's no browser URL bar or back button anyway.
    // Back is driven by the remote (see `Shell`).
    use_hook(|| provide_history_context(Rc::new(MemoryHistory::with_initial_path("/"))));
    let state = use_context_provider(AppState::init);
    // Automatic theme, reduced motion and contrast follow the system live.
    // Only those preference fields are refreshed: the layout form and
    // performance class stay as measured at start-up.
    use_hook(move || {
        let signals = state.signals;
        lumara_platform::perf::watch_preferences(move || {
            let now = lumara_platform::perf::signals();
            // Signals are Copy; a local copy can be written from this Fn.
            let mut signals = signals;
            signals.with_mut(|s| {
                s.prefers_light = now.prefers_light;
                s.prefers_reduced_motion = now.prefers_reduced_motion;
                s.prefers_more_contrast = now.prefers_more_contrast;
            });
        });
    });
    use_context_provider(FocusManager::default);
    let health = use_context_provider(crate::fault::Health::init);
    let conn = use_context_provider(|| Connection::init(health));
    let companion = use_context_provider(|| Companion::init(state));
    let settings_sync = use_context_provider(|| crate::settings_sync::SettingsSync::init(state));
    let taste = use_context_provider(|| crate::taste::Taste::init(state, conn));
    let requests = use_context_provider(crate::requests::Requests::init);
    let actions = use_context_provider(crate::item_actions::ItemActions::init);
    let notices =
        use_context_provider(|| crate::notices::Notices::init(state, conn, actions, requests));
    use_context_provider(|| crate::kids::KidLock::init(conn));
    use_context_provider(crate::queue::PlayQueue::init);
    let music = use_context_provider(crate::music::MusicPlayer::init);
    use_context_provider(|| Backdrop {
        url: Signal::new(None),
    });
    let appearance = state.appearance();
    let vars = appearance.css_vars();
    let motion = state.motion_tier();
    let focus = use_context::<FocusManager>();
    focus.set_smooth_scroll(motion.smooth_scroll());
    let focus_input = focus.clone();
    let focus_keys = focus.clone();
    use_motion_monitor(state);
    // Rows carry each title's stream list only while the HDR poster tag is
    // shown (it more than doubles list responses).
    use_effect(move || {
        // HDR and audio tags both need each title's stream list.
        let hdr = state.flag("home.tag_hdr", false) || state.flag("home.tag_audio", false);
        if let Some(server) = conn.server() {
            server.set_list_streams(hdr);
        }
    });
    // Notifications follow the active account (socket, request checks, list).
    use_effect(move || {
        let _ = conn.active.read();
        notices.start();
    });
    // Admin-only settings (notifications about approvals and failed tasks).
    use_effect(move || {
        let admin = *conn.admin.read();
        let mut app = state;
        let mut caps = app.caps.peek().clone();
        let had = caps.has(lumara_core::settings::Capability::ServerAdmin);
        if admin != had {
            if admin {
                caps.insert(lumara_core::settings::Capability::ServerAdmin);
            } else {
                caps.remove(lumara_core::settings::Capability::ServerAdmin);
            }
            app.caps.set(caps);
        }
    });
    // Maintenance notices also go in the notifications list, once each.
    use_effect(move || {
        let info = companion.info.read().clone();
        let Some(info) = info else { return };
        let m = &info.maintenance;
        if !(m.is_scheduled() || m.is_active()) {
            return;
        }
        let mins = m.starts_utc.as_deref().and_then(crate::time::minutes_until);
        if let Some(text) = crate::notice::banner_text(m, mins) {
            notices.maintenance(m, text);
        }
    });
    // Each account's Companion lists (hidden, Spoiler Guard, bookmarks).
    use_effect(move || {
        let server = conn.server();
        companion.reload(server.clone());
        requests.reload(server.clone());
        conn.refresh_session_info(server);
    });
    // Auto-requests are a per-person choice kept on the server (the plugin
    // acts on it). `Requests::reload` copies the server's value into the
    // setting; a change made in Settings afterwards is sent back here.
    use_effect(move || {
        let on = state.flag("requests.auto_request", true);
        let f = requests.features.read().clone();
        if !*requests.loaded.read() || !(f.auto_request_seasons || f.auto_request_movies) {
            return;
        }
        if f.auto_request_opt_out != on {
            return; // already what the server has
        }
        let Some(server) = conn.server() else { return };
        let mut features = requests.features;
        spawn(async move {
            if crate::requests::gateway(&server)
                .set_auto_request(on)
                .await
                .is_ok()
            {
                features.with_mut(|f| f.auto_request_opt_out = !on);
            }
        });
    });
    // Settings follow the person through their server (Companion plugin),
    // unless they switched that off. The memo keeps every other settings
    // change from refetching.
    let sync_on = use_memo(move || state.flag("privacy.sync_settings", true));
    use_effect(move || {
        let on = sync_on();
        settings_sync.reload(conn.server(), conn.active.read().clone(), on);
    });
    use_effect(move || {
        let rev = *state.sync_rev.read();
        if rev > 0 {
            settings_sync.save_soon(rev);
        }
    });
    // The on-device taste profile follows the active account (it's stored
    // per server and user, on this device only).
    use_effect(move || taste.reload(conn.active.read().clone()));
    // A shorter "Remember for" setting applies straight away.
    use_effect(move || {
        let _ = state.choice("privacy.taste_keep", "365");
        taste.apply_keep();
    });
    // The plugin's status (maintenance notice, branding) every minute, so a
    // notice appears and a lockout lifts without reloading. One small request.
    use_future(move || async move {
        loop {
            crate::time::sleep(std::time::Duration::from_secs(60)).await;
            companion.refresh_info();
        }
    });
    // The HTML shell's splash stays up while the saved session is restored,
    // so the first thing after the logo is the person's own Home screen.
    use_effect(move || {
        if *conn.status.read() != crate::session::Status::Restoring {
            lumara_platform::boot::dismiss_splash();
        }
    });
    use_future(|| async {
        crate::time::sleep(SPLASH_MAX).await;
        lumara_platform::boot::dismiss_splash();
    });
    // Keys that land on <body> (nothing focused) still reach the app.
    use_hook(|| lumara_platform::keys::bridge_body_keys(".lm-player, .lm-root"));
    // The browser's Back (and a mouse's back button) steps back a screen.
    use_hook(|| lumara_platform::history::bridge_browser_back(".lm-player, .lm-root"));
    // TV, desktop or touch layout; also decides what 1rem is (see `form`).
    let form = state.form();
    let font_size = form.root_font_size(appearance.text_scale);

    rsx! {
        style { {CSS} }
        style { "html {{ font-size: {font_size}; }}" }
        // TVs scroll with the remote: their browsers would still draw a desktop
        // scrollbar down the right edge of the page.
        if form == crate::form::FormFactor::Tv {
            style { "html, body {{ scrollbar-width: none; }} html::-webkit-scrollbar, body::-webkit-scrollbar {{ display: none; }}" }
        }
        document::Link { rel: "icon", href: FAVICON_ICO, sizes: "48x48" }
        document::Link { rel: "icon", r#type: "image/png", href: FAVICON_PNG, sizes: "32x32" }
        document::Link { rel: "apple-touch-icon", href: APPLE_TOUCH_ICON }
        div {
            class: "lm-app",
            style: "{vars}",
            "data-theme": "{appearance.theme}",
            "data-tier": "{appearance.tier.attr()}",
            "data-motion": "{motion.attr()}",
            "data-density": "{appearance.density}",
            "data-contrast": if appearance.high_contrast { "high" } else { "normal" },
            "data-focus-style": "{appearance.focus_style}",
            "data-backdrops": if appearance.backdrops { "on" } else { "off" },
            "data-form": "{form.attr()}",
            // Pads screens so the mini player never covers their last row.
            "data-mini": if music.active() { "on" } else { "off" },
            // Mouse or keys: see `FocusManager::note_input`.
            onmousemove: move |evt: MouseEvent| {
                let p = evt.screen_coordinates();
                focus_input.note_input(Some((p.x, p.y)), form == crate::form::FormFactor::Desktop);
            },
            onkeydown: move |_| {
                focus_keys.note_input(None, false);
            },
            Router::<Route> {}
            // Outside the router so music survives every screen change.
            crate::music::MusicElement {}
        }
    }
}

/// Samples frames in the background: once at start to refine the device's
/// performance class, then a one-second window every five seconds. On
/// Automatic motion, two bad windows in a row step the tier down one level
/// for the rest of the session (CLAUDE.md §12: never back up silently).
fn use_motion_monitor(state: AppState) {
    use_future(move || async move {
        let mut state = state;
        crate::time::sleep(Duration::from_millis(1500)).await;
        let first = lumara_platform::perf::sample_frames(1000).await;
        state.refine_perf(crate::motion::FrameStats::from_deltas(&first));
        let mut monitor = crate::motion::FrameMonitor::default();
        loop {
            crate::time::sleep(Duration::from_secs(5)).await;
            let auto = state.choice("appearance.motion", "auto") == "auto";
            let tier = state.motion_tier();
            if !auto || tier <= crate::motion::MotionTier::Lite {
                continue;
            }
            let deltas = lumara_platform::perf::sample_frames(1000).await;
            if monitor.feed(&deltas) {
                let n = *state.motion_step_downs.peek();
                state.motion_step_downs.set(n + 1);
            }
        }
    });
}

/// Reads the legacy numeric `keyCode` on the web, where TV remotes put
/// buttons like Back (461 on webOS, 10009 on Tizen). Native shells map their
/// own keys before they reach the webview, so 0 there is correct.
pub(crate) fn key_code(evt: &KeyboardEvent) -> u32 {
    #[cfg(target_arch = "wasm32")]
    {
        evt.data()
            .downcast::<web_sys::KeyboardEvent>()
            .map(|e| e.key_code())
            .unwrap_or(0)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = evt;
        0
    }
}

/// Layout shared by every screen: backdrop, top bar, the screen itself, and
/// the global remote-key handler.
#[component]
fn Shell() -> Element {
    let mut state = use_app();
    let focus = use_focus();
    let nav = navigator();
    let route = use_route::<Route>();
    let mut sequence = use_signal(SequenceDetector::default);
    let mut shortcuts_open = use_signal(|| false);
    let shortcuts = state.flag("navigation.keyboard_shortcuts", true)
        && state.form() == crate::form::FormFactor::Desktop;
    let appearance = state.appearance();

    let conn = use_connection();
    let backdrop = use_context::<Backdrop>();
    let on_home = matches!(route, Route::Home {});
    let on_settings = matches!(route, Route::Settings { .. });
    let on_search = matches!(route, Route::Search {});
    let on_accounts = matches!(route, Route::Accounts {});
    let on_admin = matches!(route, Route::Admin {});
    let on_discover = matches!(
        route,
        Route::Discover {} | Route::DiscoverAll { .. } | Route::RequestTitle { .. }
    );
    let on_requests = matches!(route, Route::Requests { .. });
    let requests = crate::requests::use_requests();
    let req_features = requests.features.read().clone();
    let requests_tab = crate::screens::requests::Tab::first(&req_features);
    let admin = *conn.admin.read();
    let signed_in = conn.active.read().clone();
    // During an admins-only maintenance window the content screens would only
    // fail, so they explain instead. Settings, accounts and sign-in stay usable.
    let companion = crate::companion::use_companion();
    let locked = companion.locked_out(admin)
        && matches!(
            route,
            Route::Home {}
                | Route::Library { .. }
                | Route::Details { .. }
                | Route::Search {}
                | Route::Discover {}
                | Route::DiscoverAll { .. }
                | Route::RequestTitle { .. }
                | Route::Requests { .. }
        );
    // Connection trouble (crate::fault). Accounts, settings and sign-in stay
    // usable: they're how a person gets out of it.
    let health = crate::fault::use_health();
    let fault_free = signed_in.is_none()
        || matches!(
            route,
            Route::Accounts {} | Route::Connect {} | Route::SignIn {} | Route::Settings { .. }
        );
    let expired = *health.reach.read() == lumara_core::health::Reach::Expired;
    let down = *health.full_screen.read() && !health.is_quiet();
    let reload = *health.reload.read();
    let backdrop_url = backdrop.url.read().clone();
    // A kid profile (device PIN) keeps these screens behind the PIN gate and
    // their nav items out of sight until the PIN unlocks it (crate::kids).
    let kid_locked = crate::kids::use_kids().locked();
    let kid_gate = kid_locked
        && matches!(
            route,
            Route::Settings { .. }
                | Route::Accounts {}
                | Route::Admin {}
                | Route::Discover {}
                | Route::DiscoverAll { .. }
                | Route::RequestTitle { .. }
                | Route::Requests { .. }
        );

    rsx! {
        div {
            class: "lm-root",
            // Focusable (not tabbable) so the body key bridge can hand it keys.
            tabindex: "-1",
            // On Home the browser's Back leaves the page (see `history`).
            "data-home": if matches!(route, Route::Home {}) { "true" } else { "false" },
            onkeydown: move |evt: KeyboardEvent| {
                let key_name = evt.key().to_string();
                // Inside a text field, Left/Right move the caret and Backspace
                // deletes; only Up/Down (and the TV Back key) leave the field.
                if focus.current_is_text_input()
                    && matches!(key_name.as_str(), "ArrowLeft" | "ArrowRight" | "Backspace" | "Enter" | " ")
                {
                    return;
                }
                // Keyboard shortcuts (desktop only, never while typing). The
                // keys come from Settings → Keyboard shortcuts.
                if shortcuts && !focus.current_is_text_input() {
                    if key_name == "Escape" && *shortcuts_open.peek() {
                        evt.prevent_default();
                        shortcuts_open.set(false);
                        return;
                    }
                    let pressed = crate::shortcuts::press(&evt);
                    let action = pressed.and_then(|b| crate::shortcuts::find(&state, &b, &Action::GLOBAL));
                    match action {
                        Some(Action::Search) => {
                            evt.prevent_default();
                            nav.push(Route::Search {});
                            return;
                        }
                        Some(Action::Home) => {
                            evt.prevent_default();
                            nav.replace(Route::Home {});
                            return;
                        }
                        Some(Action::Help) => {
                            evt.prevent_default();
                            let open = *shortcuts_open.peek();
                            shortcuts_open.set(!open);
                            return;
                        }
                        _ => {}
                    }
                }
                let Some(k) = keys::map(&key_name, key_code(&evt)) else { return };

                // Maintainer dev panel: F2 or the remote sequence. In release
                // builds `devtools_enabled()` is a compile-time false.
                let unlocked = sequence.write().feed(k) || k == RemoteKey::DevToggle;
                if unlocked && crate::devtools_enabled() {
                    let open = *state.dev_open.read();
                    state.dev_open.set(!open);
                }

                let dir = match k {
                    RemoteKey::Up => Some(Direction::Up),
                    RemoteKey::Down => Some(Direction::Down),
                    RemoteKey::Left => Some(Direction::Left),
                    RemoteKey::Right => Some(Direction::Right),
                    _ => None,
                };
                if let Some(dir) = dir {
                    // Stop the browser scrolling the page natively; we scroll
                    // the focused element into view ourselves.
                    evt.prevent_default();
                    let remember = state.flag("navigation.remember_position", true);
                    let wrap = state.flag("navigation.wrap_rows", false);
                    let f = focus.clone();
                    spawn(async move {
                        f.navigate(dir, remember, wrap).await;
                    });
                    return;
                }
                // The remote's play/pause key controls the music anywhere
                // outside the full-screen player (which handles it itself).
                if k == RemoteKey::PlayPause {
                    let music = consume_context::<crate::music::MusicPlayer>();
                    if music.active() {
                        evt.prevent_default();
                        music.toggle();
                    }
                    return;
                }
                if k == RemoteKey::Back {
                    evt.prevent_default();
                    if nav.can_go_back() {
                        nav.go_back();
                    } else if !matches!(current_route(), Route::Home {}) {
                        nav.replace(Route::Home {});
                    }
                }
            },
            div { class: "lm-backdrop",
                // Keyed by URL so each new image fades in over the previous one.
                if let Some(u) = backdrop_url {
                    div { key: "{u}", class: "lm-backdrop-image", style: "background-image: url('{u}');" }
                }
            }
            div { class: "lm-layer",
                header { class: "lm-topbar",
                    div { class: "lm-brand",
                        // Decorative: the name next to it is the accessible label.
                        img { class: "lm-brand-mark", src: TOPBAR_MARK, alt: "", "aria-hidden": "true" }
                        "{t(\"app.name\")}"
                    }
                    nav { class: "lm-nav lm-glass", "aria-label": "Main",
                        Focusable {
                            id: "nav-home",
                            group: "nav".to_string(),
                            class: "lm-nav-item",
                            current: on_home,
                            onactivate: move |_| { nav.replace(Route::Home {}); },
                            "{t(\"nav.home\")}"
                        }
                        if signed_in.is_some() {
                            Focusable {
                                id: "nav-search",
                                group: "nav".to_string(),
                                class: "lm-nav-item",
                                current: on_search,
                                onactivate: move |_| { nav.push(Route::Search {}); },
                                "{t(\"nav.search\")}"
                            }
                        }
                        if signed_in.is_some() && req_features.can_discover() && !kid_locked {
                            Focusable {
                                id: "nav-discover",
                                group: "nav".to_string(),
                                class: "lm-nav-item",
                                current: on_discover,
                                onactivate: move |_| { nav.push(Route::Discover {}); },
                                "{t(\"nav.discover\")}"
                            }
                        }
                        if let Some(tab) = requests_tab.filter(|_| signed_in.is_some() && !kid_locked) {
                            Focusable {
                                id: "nav-requests",
                                group: "nav".to_string(),
                                class: "lm-nav-item",
                                current: on_requests,
                                onactivate: move |_| { nav.push(Route::Requests { tab: tab.id().to_string() }); },
                                "{t(\"nav.requests\")}"
                            }
                        }
                        if !kid_locked { Focusable {
                            id: "nav-settings",
                            group: "nav".to_string(),
                            class: "lm-nav-item",
                            current: on_settings,
                            onactivate: move |_| { nav.push(Route::Settings { section: "appearance".into() }); },
                            "{t(\"nav.settings\")}"
                        } }
                        if admin && !kid_locked {
                            Focusable {
                                id: "nav-admin",
                                group: "nav".to_string(),
                                class: "lm-nav-item",
                                current: on_admin,
                                onactivate: move |_| { nav.push(Route::Admin {}); },
                                "{t(\"nav.admin\")}"
                            }
                        }
                    }
                    div { class: "lm-topbar-end",
                        if appearance.clock { Clock {} }
                        if signed_in.is_some() { NoticesBell { current: matches!(route, Route::Notices {}) } }
                        Focusable {
                            id: "nav-account",
                            group: "nav".to_string(),
                            class: "lm-nav-item lm-account-chip",
                            current: on_accounts,
                            label: t("accounts.title").to_string(),
                            // A toggle: on the Accounts screen it goes back to where you were.
                            onactivate: move |_| {
                                if on_accounts {
                                    if nav.can_go_back() { nav.go_back(); } else { nav.replace(Route::Home {}); }
                                } else {
                                    nav.push(Route::Accounts {});
                                }
                            },
                            match signed_in {
                                Some(a) => rsx! { span { class: "lm-avatar", "aria-hidden": "true", "{a.user_name.chars().next().unwrap_or('?').to_uppercase()}" } span { class: "lm-account-name", "{a.user_name}" } },
                                None => rsx! { span { class: "lm-account-signin", "{t(\"accounts.sign_in\")}" } },
                            }
                        }
                    }
                }
                main {
                    // The sign-in screens show their own notice for the server
                    // being signed in to, and the lockout screen says it all.
                    if !locked && !matches!(route, Route::SignIn {} | Route::Connect {}) {
                        crate::notice::MaintenanceBanner {}
                    }
                    if !fault_free {
                        crate::fault::screens::ReachBanner {}
                    }
                    if expired && !fault_free {
                        crate::fault::screens::SignInAgain {}
                    } else if down && !fault_free {
                        crate::fault::screens::ServerDown {}
                    } else if locked {
                        crate::notice::LockedOut {}
                    } else if kid_gate {
                        crate::screens::pin::PinGate {}
                    } else {
                        // Keyed so the screen loads again when the server is
                        // back after an outage (or "Try again" on a slow one).
                        for key in [reload] {
                            RouteOutlet { key: "{key}" }
                        }
                    }
                }
                crate::item_actions::ItemMenuHost {}
                crate::music::mini::MiniPlayer {}
            }
            if shortcuts_open() {
                ShortcutList { onclose: move |_| shortcuts_open.set(false) }
            }
            if crate::devtools_enabled() && *state.dev_open.read() {
                crate::dev::DevOverlay {}
            }
            if crate::devtools_enabled() {
                crate::dev::DevHooks {}
            }
        }
    }
}

/// The router's outlet, as a component so the Shell can key it (a key on a
/// lone child is ignored; see `Details`).
#[component]
fn RouteOutlet() -> Element {
    rsx! { Outlet::<Route> {} }
}

/// The bell in the top bar: opens the notifications list, with the number
/// not seen yet (hidden at 0). Pressing it on the list goes back.
#[component]
fn NoticesBell(current: bool) -> Element {
    let notices = crate::notices::use_notices();
    let nav = navigator();
    let unread = notices.unread();
    let label = if unread == 0 {
        t("notices.title").to_string()
    } else {
        crate::i18n::count(unread, "notices.bell_one", "notices.bell_many")
    };
    let badge = if unread > 9 {
        "9+".to_string()
    } else {
        unread.to_string()
    };
    rsx! {
        Focusable { id: "nav-notices", group: "nav".to_string(), class: "lm-nav-item lm-bell", current,
            label: label.clone(), tooltip: label,
            onactivate: move |_| {
                if current {
                    if nav.can_go_back() { nav.go_back(); } else { nav.replace(Route::Home {}); }
                } else {
                    nav.push(Route::Notices {});
                }
            },
            IconView { icon: Icon::Bell }
            if unread > 0 { span { class: "lm-bell-badge", "aria-hidden": "true", "{badge}" } }
        }
    }
}

/// The "?" overlay listing keyboard shortcuts, with the keys currently set
/// in Settings (unassigned actions are left out).
#[component]
fn ShortcutList(onclose: EventHandler<()>) -> Element {
    let state = use_app();
    let rows = |actions: &[Action]| -> Vec<(String, String)> {
        actions
            .iter()
            .filter_map(|a| {
                let b = crate::shortcuts::binding(&state, *a);
                (!b.is_empty()).then(|| {
                    (
                        lumara_core::settings::keys::display(&b),
                        t(&a.label_key()).to_string(),
                    )
                })
            })
            .collect()
    };
    let mut everywhere = rows(&Action::GLOBAL);
    everywhere.push(("Esc".into(), t("shortcuts.back").to_string()));
    let mut player = vec![("Space".to_string(), t("shortcuts.play_pause").to_string())];
    player.extend(rows(&Action::PLAYER));
    player.push(("\u{2190}  \u{2192}".into(), t("shortcuts.jump").to_string()));
    player.push((
        "Shift+1 \u{2026} 9".into(),
        t("shortcuts.percent").to_string(),
    ));
    player.push((
        t("shortcuts.hold_key").to_string(),
        t("shortcuts.hold").to_string(),
    ));
    rsx! {
        div { class: "lm-shortcuts-scrim", onclick: move |_| onclose.call(()),
            div { class: "lm-shortcuts lm-glass", role: "dialog", "aria-label": "{t(\"shortcuts.title\")}",
                onclick: move |e| e.stop_propagation(),
                h2 { "{t(\"shortcuts.title\")}" }
                h3 { "{t(\"shortcuts.everywhere\")}" }
                dl { for (k, label) in everywhere { div { key: "{label}", class: "lm-info-row", dt { kbd { "{k}" } } dd { "{label}" } } } }
                h3 { "{t(\"shortcuts.player\")}" }
                dl { for (k, label) in player { div { key: "{label}", class: "lm-info-row", dt { kbd { "{k}" } } dd { "{label}" } } } }
            }
        }
    }
}

/// Returns the current route outside the render body (inside an event handler).
fn current_route() -> Route {
    router().current::<Route>()
}

/// Top-right clock in the device's 12- or 24-hour format, updated every 15 seconds (minute precision is enough and
/// keeps wake-ups rare on TVs).
#[component]
fn Clock() -> Element {
    let mut now = use_signal(|| crate::time::clock_in(0));
    use_future(move || async move {
        loop {
            crate::time::sleep(Duration::from_secs(15)).await;
            now.set(crate::time::clock_in(0));
        }
    });
    let text = now().unwrap_or_default();
    rsx! { div { class: "lm-clock", "aria-label": "Time", "{text}" } }
}

/// Moves focus to `id` once it's on screen, for screens whose content
/// arrives after a network call (render it together with the loaded content).
/// Only takes focus from nothing or from the top bar, so it never pulls focus
/// away from something the person already moved to.
#[component]
pub fn FocusWhenReady(id: String) -> Element {
    let focus = use_focus();
    use_hook(move || {
        let f = focus.clone();
        spawn(async move {
            for _ in 0..20 {
                let free = f.current().is_none_or(|c| c.starts_with("nav-"));
                if !free {
                    return;
                }
                if f.focus(&id) {
                    return;
                }
                crate::time::sleep(Duration::from_millis(25)).await;
            }
        });
    });
    rsx! {}
}

/// Focuses `preferred` (or the screen's first element) once it has mounted.
///
/// Screens that load their data after mounting (details pages) draw their
/// buttons later, so this waits for them instead of settling on whatever is
/// there first (the top bar), which would leave a TV starting on the account
/// button instead of Play:
/// - a control the person chose that is still on screen (a top-bar item they
///   used to switch screens) keeps focus;
/// - otherwise `preferred` is focused as soon as it appears (up to ~3 s);
/// - with no preference, or if it doesn't appear within ~1 s while other
///   content has, the screen's first control (never the top bar while there's
///   content) is focused.
pub fn use_initial_focus(preferred: impl Into<String>) {
    let focus = use_focus();
    let preferred: String = preferred.into();
    use_effect(move || {
        let f = focus.clone();
        let preferred = preferred.clone();
        spawn(async move {
            const STEP: Duration = Duration::from_millis(25);
            for i in 0..120 {
                if f.current_is_registered() {
                    return;
                }
                if !preferred.is_empty() && f.focus(&preferred) {
                    return;
                }
                let done = if preferred.is_empty() {
                    // No preference: the first content control once there is
                    // one; a screen with nothing of its own (an empty list)
                    // hands focus to the top bar after ~1 s rather than none.
                    f.has_content() || i >= 40
                } else {
                    // A preferred control that hasn't appeared after ~1 s while
                    // other content has (it isn't on this page): first content.
                    // While nothing has loaded, keep waiting (slow server).
                    i >= 40 && f.has_content()
                };
                if done {
                    break;
                }
                crate::time::sleep(STEP).await;
            }
            f.ensure_focus(Some(&preferred)).await;
        });
    });
}
