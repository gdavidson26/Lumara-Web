//! The player: full-screen video with Lumara's controls.
//!
//! Flow: [`session::prepare`] asks the server how to play the item with this
//! device's profile and picks the best rung of the direct-play ladder; the
//! video element then loads the original file or the HLS stream; progress is
//! reported at start, every 10 seconds while playing, on pause/seek, and on
//! exit, which is what keeps resume points and "watched" up to date.
//!
//! Lives outside the `Shell` layout (no top bar, no backdrop) and handles its
//! own keys. Remote/keyboard behaviour follows the Apple TV model: with the
//! controls hidden, Left/Right jump and OK pauses; with them showing, the
//! D-pad moves between controls and Back hides them first, then exits.

mod bookmarks;
mod chapters;
mod controls;
mod ctl;
mod extras;
pub mod live;
pub mod session;
mod styled;
pub mod subtitles;

use std::rc::Rc;
use std::time::Duration;

use dioxus::prelude::*;
use lumara_core::playback::{
    PlayMethod, ProgressEvent, ProgressReport, StreamKind, seconds_to_ticks,
};
use lumara_platform::fonts::LoadedFont;
use lumara_platform::player::{PlayerLibraries, VideoSource};
use lumara_playback::ass::Track;
use lumara_playback::{Rung, StreamTarget};

use crate::app::Route;
use crate::focus::engine::Direction;
use crate::focus::keys::{self, RemoteKey};
use crate::focus::use_focus;
use crate::i18n::t;
use crate::session::use_connection;
use crate::shortcuts::Action;
use crate::state::use_app;
use lumara_core::health::Reach;
use session::{Failure, Prepared, Tracks};
use subtitles::{Cue, SubtitleOverlay};

use ctl::start_volume;
pub(crate) use ctl::{Ctl, Menu, VOLUME_STEP, volume_label};

// Player libraries, bundled as hashed files next to the app and imported only
// when needed. Not minified again: they ship minified and unmodified.
static HLS_MODULE: Asset = asset!(
    "/assets/vendor/hls.js-1.7.3/hls.esm.min.js",
    AssetOptions::js().with_minify(false).with_preload(false)
);
static HLS_WORKER: Asset = asset!(
    "/assets/vendor/hls.js-1.7.3/hls.worker.js",
    AssetOptions::js().with_minify(false).with_preload(false)
);
static PGS_MODULE: Asset = asset!(
    "/assets/vendor/libpgs-0.9.0/libpgs.js",
    AssetOptions::js().with_minify(false).with_preload(false)
);
static PGS_WORKER: Asset = asset!(
    "/assets/vendor/libpgs-0.9.0/libpgs.worker.js",
    AssetOptions::js().with_minify(false).with_preload(false)
);

pub(crate) fn libraries() -> PlayerLibraries {
    PlayerLibraries {
        hls_module: HLS_MODULE.to_string(),
        hls_worker: HLS_WORKER.to_string(),
        pgs_module: PGS_MODULE.to_string(),
        pgs_worker: PGS_WORKER.to_string(),
    }
}

/// Seconds between progress reports while playing (Jellyfin's own clients
/// report about every 10 seconds).
const REPORT_EVERY: u32 = 10;
/// Seconds without progress before a direct play is retried as a stream.
const STALL_SECONDS: u32 = 10;
/// Subtitles usually arrive at once; only say they're loading after this.
const SUBS_SLOW: Duration = Duration::from_millis(1500);
/// How long the notes about loading subtitles stay up: a sentence to read.
const SUBS_NOTE: Duration = Duration::from_secs(4);

/// Route component. Moving to the next episode reuses this route with a new
/// id; rendering the screen as a one-item keyed list makes Dioxus replace it
/// (a `key` on a lone child is ignored), so the next episode starts with a
/// fresh player instead of this one's state.
#[component]
pub fn Player(id: String, start: u64) -> Element {
    rsx! {
        for key in [id] {
            PlayerScreen { key: "{key}", id: key.clone(), start }
        }
    }
}

#[component]
fn PlayerScreen(id: String, start: u64) -> Element {
    let conn = use_connection();
    // Move the play queue on (or drop it) now that this title is playing.
    let queue = crate::queue::use_play_queue();
    let arrive_id = id.clone();
    use_hook(move || {
        queue.arrive(&arrive_id);
        // A film or episode takes over the screen and the speakers.
        if let Some(music) = try_consume_context::<crate::music::MusicPlayer>() {
            music.pause();
        }
    });
    let app = use_app();
    let nav = navigator();
    let focus = use_focus();
    let prefs = use_hook(|| session::prefs(&app));
    let never_convert_video = prefs.never_transcode_video;
    let step = use_hook(|| session::seek_step(&app));
    let skip_mode = use_hook(|| app.choice("playback.skip_segments", "button"));
    // Plain bools so the event closures below stay Copy.
    let auto_skip = skip_mode == "auto";
    let skip_button = skip_mode == "button";
    let autoplay = use_hook(|| app.flag("playback.autoplay_next", true));
    let sub_style = use_hook(|| subtitles::SubtitleStyle::from_settings(&app));
    let styled_subs = use_hook(|| app.flag("playback.styled_subtitles", true));
    let letter_keys = use_hook(|| app.flag("navigation.keyboard_shortcuts", true));
    let start_fullscreen = use_hook(|| {
        app.form() != crate::form::FormFactor::Tv && app.flag("playback.start_fullscreen", true)
    });
    // On touch screens a tap shows or hides the controls instead of pausing.
    let touch = use_hook(|| app.form() == crate::form::FormFactor::Touch);

    let ctl = use_context_provider(|| Ctl {
        video: Signal::new(None),
        prepared: Signal::new(None),
        position: Signal::new(start as f64),
        duration: Signal::new(0.0),
        buffered: Signal::new(0.0),
        paused: Signal::new(true),
        waiting: Signal::new(true),
        visible: Signal::new(true),
        activity: Signal::new(0),
        menu: Signal::new(None),
        tracks: Signal::new(Tracks::default()),
        subtitle: Signal::new(None),
        resume_at: Signal::new(start as f64),
        preview: Signal::new(None),
        up_next_cancelled: Signal::new(false),
        needs_gesture: Signal::new(false),
        started: Signal::new(false),
        error: Signal::new(None),
        fill: Signal::new(app.choice("playback.picture_fit", "fit") == "fill"),
        bar_h: Signal::new(0.0),
        pause_idle: Signal::new(false),
        pause_screen: app.flag("playback.pause_screen", true),
        subs_loading: Signal::new(false),
        toast: Signal::new(None),
        volume: Signal::new(start_volume(&app)),
        muted: Signal::new(false),
    });
    let Ctl {
        video,
        mut prepared,
        mut position,
        mut duration,
        mut buffered,
        mut paused,
        mut waiting,
        mut started,
        mut error,
        mut needs_gesture,
        ..
    } = ctl;
    let mut cues = use_signal(Vec::<Cue>::new);
    // Counts subtitle choices, so a slow reply to an earlier one is dropped.
    let mut subs_turn = use_hook(|| CopyValue::new(0_u64));
    let mut ass = use_signal(|| None::<Rc<Track>>);
    // Fonts attached to the video, loaded once for its first styled track.
    let mut fonts = use_signal(Vec::<LoadedFont>::new);
    let mut fonts_requested = use_signal(|| false);
    let mut skipped = use_signal(Vec::<f64>::new);
    // For the on-device taste profile: seconds actually played (not seeked
    // over), and whether the video ran to its end. Read when leaving.
    let taste = crate::taste::use_taste();
    let mut watched = use_signal(|| 0.0_f64);
    let mut ended = use_signal(|| false);

    // The Stopped report for `prepared` has been made (see below). Off again
    // with every newly prepared stream.
    let closed = use_hook(|| CopyValue::new(false));

    // Builds a report for the current prepared playback.
    let build_report = move |event: ProgressEvent| {
        let server = conn.server()?;
        let Some(Ok(p)) = prepared.peek().clone() else {
            return None;
        };
        // A playback is closed once, and nothing follows. Leaving a converted
        // film reports Stopped in `leave` and comes past here again when the
        // screen is dropped; by then `started` is off, so that second report
        // would carry the place where playback began and undo the first.
        if *closed.peek() {
            return None;
        }
        if event == ProgressEvent::Stopped {
            let mut closed = closed;
            closed.set(true);
        }
        let v = video.peek().clone();
        let r = ProgressReport {
            event,
            item_id: p.item.id.clone(),
            media_source_id: p.source.id.clone(),
            play_session_id: p.play_session_id.clone(),
            // Before the first frame the element still says 0:00, which
            // would wipe the resume point; report where playback began.
            position_ticks: seconds_to_ticks(if *started.peek() {
                v.as_ref().map(|v| v.position()).unwrap_or(*position.peek())
            } else {
                *ctl.resume_at.peek()
            }),
            paused: v.as_ref().map(|v| v.paused()).unwrap_or(true),
            muted: v.as_ref().map(|v| v.muted()).unwrap_or(false),
            volume: v
                .as_ref()
                .map(|v| (v.volume() * 100.0).round() as u32)
                .unwrap_or(100),
            audio_index: p.audio,
            subtitle_index: *ctl.subtitle.peek(),
            method: p.plan.rung.method(),
            live_stream_id: p.source.live_stream_id.clone(),
        };
        Some((server, r))
    };
    // Sends a report in the background (outlives this screen).
    let report = move |event: ProgressEvent| {
        if let Some((server, r)) = build_report(event) {
            dioxus::core::spawn_forever(async move {
                let _ = server.report_playback(&r).await;
            });
        }
    };

    // (Re)prepare whenever the track choice changes. The previous playback
    // is closed first so the server doesn't count it twice.
    let item_id = id.clone();
    use_effect(move || {
        let tracks = (ctl.tracks)();
        let item_id = item_id.clone();
        let prefs = prefs.clone();
        if *started.peek() {
            report(ProgressEvent::Stopped);
            started.set(false);
        }
        spawn(async move {
            let Some(server) = conn.server() else { return };
            let start = *ctl.resume_at.peek();
            let queued = queue.next_after(&item_id);
            let version = queue.version_for(&item_id);
            let result = session::prepare(
                server.as_ref(),
                &item_id,
                start,
                tracks,
                &prefs,
                queued,
                version,
            )
            .await;
            if let Ok(p) = &result {
                ctl.subtitle.clone().set(p.subtitle);
            }
            let mut closed = closed;
            closed.set(false);
            prepared.set(Some(result));
        });
    });

    // The server went out of reach: pause instead of running out of buffer
    // mid-scene, and carry on by itself when it's back (crate::fault).
    let health = crate::fault::use_health();
    let mut paused_for_net = use_signal(|| false);
    use_effect(move || {
        let reach = *health.reach.read();
        let Some(v) = ctl.video.peek().clone() else {
            return;
        };
        match reach {
            Reach::Unreachable if *started.peek() && !v.paused() => {
                v.pause();
                paused_for_net.set(true);
            }
            Reach::Ok if *paused_for_net.peek() => {
                paused_for_net.set(false);
                spawn(async move {
                    let _ = v.play().await;
                });
            }
            _ => {}
        }
    });

    // Load the stream once both the plan and the video element exist.
    use_effect(move || {
        let (Some(Ok(p)), Some(v)) = (prepared.read().clone(), video.read().clone()) else {
            return;
        };
        let start = *ctl.resume_at.peek();
        spawn(async move {
            waiting.set(true);
            error.set(None);
            let src = VideoSource {
                url: p.url.clone(),
                hls: matches!(p.plan.target, StreamTarget::Hls(_)),
                start_seconds: start,
            };
            if let Err(e) = v.load(&src, &libraries()).await {
                if !ctl.fall_back_to_stream() {
                    error.set(Some(e));
                }
                return;
            }
            if v.play().await.is_err() {
                // Autoplay blocked (no user gesture yet): show a play prompt.
                needs_gesture.set(true);
                paused.set(true);
            }
            started.set(true);
            report(ProgressEvent::Started);
            // Watching a title again brings it back to Continue watching if
            // the viewer had removed it (the title itself or its show).
            let mut ids = vec![p.item.id.as_str()];
            if let Some(ep) = p.item.episode.as_ref() {
                ids.push(ep.series_id.as_str());
            }
            consume_context::<crate::companion::Companion>().restore_to_resume(&ids);
        });
    });

    // Subtitles: styled ASS, text cues or a PGS renderer for the chosen track.
    use_effect(move || {
        let (chosen, source, item_id) = match prepared.read().as_ref() {
            Some(Ok(p)) => (
                (ctl.subtitle)().and_then(|i| p.source.stream(i).cloned()),
                Some(p.source.clone()),
                p.item.id.clone(),
            ),
            _ => (None, None, String::new()),
        };
        let v = video.read().clone();
        if let Some(v) = v.as_ref() {
            v.detach_pgs();
        }
        cues.set(Vec::new());
        ass.set(None);
        let mut loading = ctl.subs_loading;
        loading.set(false);
        let turn = {
            let mut t = subs_turn.write();
            *t += 1;
            *t
        };
        let current = move || *subs_turn.peek() == turn;
        let (Some(stream), Some(v)) = (chosen, v) else {
            return;
        };
        let Some(rel) = stream.delivery_url.clone() else {
            return;
        };
        loading.set(true);
        spawn(async move {
            crate::time::sleep(SUBS_SLOW).await;
            if current() && *loading.peek() {
                ctl.flash_for(t("player.subtitles_loading").to_string(), SUBS_NOTE);
            }
        });
        spawn(async move {
            let Some(server) = conn.server() else { return };
            if styled_subs
                && styled::is_styled(&stream)
                && let Some(track) = styled::load_track(&*server, &rel, &stream.codec).await
            {
                if !current() {
                    return;
                }
                loading.set(false);
                let wanted = track.script().font_names();
                ass.set(Some(Rc::new(track)));
                if !*fonts_requested.peek()
                    && let Some(source) = source
                {
                    fonts_requested.set(true);
                    styled::load_fonts(&*server, &item_id, &source, &wanted, fonts).await;
                }
                return;
            }
            // The styled file above may have taken a while to fail.
            if !current() {
                return;
            }
            let loaded = if stream.is_text {
                // Ask for WebVTT whatever the source format: the server
                // converts SRT and ASS on the fly, and that's what we draw.
                match server.subtitle_text(&session::as_vtt(&rel)).await {
                    Ok(text) if current() => {
                        cues.set(subtitles::parse_vtt(&text));
                        true
                    }
                    other => other.is_ok(),
                }
            } else if stream.codec == "pgssub" {
                v.attach_pgs(&server.absolute_url(&rel), &libraries())
                    .await
                    .is_ok()
            } else {
                // Other picture formats are part of the video (burned in).
                true
            };
            if current() {
                loading.set(false);
                if !loaded {
                    ctl.flash_for(t("player.subtitles_failed").to_string(), SUBS_NOTE);
                }
            }
        });
    });

    // Progress every REPORT_EVERY seconds of actual playback.
    // Also watches for a stuck direct play: some files load their metadata
    // but never decode (a codec the browser half-supports), which looks like
    // an endless spinner. No progress for STALL_SECONDS → ask for a stream.
    use_future(move || async move {
        let mut since = 0;
        let mut stuck = 0;
        let mut last = -1.0;
        loop {
            crate::time::sleep(Duration::from_secs(1)).await;
            if !*started.peek() || *paused.peek() {
                stuck = 0;
                continue;
            }
            let now = video.peek().as_ref().map(|v| v.position()).unwrap_or(0.0);
            if (now - last).abs() < 0.25 {
                stuck += 1;
                if stuck >= STALL_SECONDS && ctl.fall_back_to_stream() {
                    started.set(false);
                    stuck = 0;
                }
            } else {
                stuck = 0;
                // Normal playback moves about a second per tick (more at
                // higher speeds); bigger jumps are seeks and don't count.
                let step = now - last;
                if last >= 0.0 && step > 0.0 && step <= 3.0 {
                    *watched.write() += step;
                }
            }
            last = now;
            since += 1;
            if since >= REPORT_EVERY {
                since = 0;
                report(ProgressEvent::Progress);
            }
        }
    });

    // Leaving the player: final report, stop any conversion, free hls.js.
    use_drop(move || {
        // Tell the taste engine how this viewing went (it ignores anything
        // that isn't a film or an episode, and anything while it's off).
        if let Some(Ok(p)) = prepared.peek().as_ref() {
            let length = *duration.peek();
            let at = video
                .peek()
                .as_ref()
                .map(|v| v.position())
                .unwrap_or(*position.peek());
            if length > 0.0
                && let Some(kind) = lumara_taste::classify_play(
                    start as f64 / length,
                    at / length,
                    *watched.peek(),
                    length,
                    *ended.peek(),
                )
            {
                taste.record(p.item.clone(), kind);
            }
        }
        if let Some(v) = video.peek().as_ref() {
            v.leave_fullscreen();
        }
        if let Some(v) = video.peek().as_ref() {
            v.detach_pgs();
        }
        for f in fonts.write().drain(..) {
            f.remove();
        }
        let converting = matches!(prepared.peek().as_ref(), Some(Ok(p)) if p.plan.rung.method() == PlayMethod::Transcode);
        // Jellyfin 12 ends a conversion only when it gets the Stopped report
        // for its play session, so send it even when leaving before the first
        // frame (still loading, or after an error); otherwise ffmpeg keeps
        // running on the server until its idle timeout.
        if *started.peek() || converting {
            report(ProgressEvent::Stopped);
        }
        if converting && let (Some(server), Some(Ok(p))) = (conn.server(), prepared.peek().clone())
        {
            dioxus::core::spawn_forever(async move {
                let _ = server.stop_encoding(&p.play_session_id).await;
            });
        }
        if let Some(v) = video.peek().as_ref() {
            v.unload();
        }
    });

    // Leaves the player after the final report has reached the server (up to
    // 1.5 s), so the screen we return to shows the new resume point.
    // Refreshes the screen we return to once the final report has landed
    // (see `leave`).
    let actions = crate::item_actions::use_item_actions();
    let mut leave = move |to: Option<Route>| {
        // Build the report while `started` is still true: once it's false,
        // `build_report` reports where playback began instead of where it is,
        // which silently put every resume point back to its starting place.
        let last = if *started.peek() {
            let r = build_report(ProgressEvent::Stopped);
            started.set(false);
            r
        } else {
            None
        };
        spawn(async move {
            if let Some((server, r)) = last {
                let done = std::rc::Rc::new(std::cell::Cell::new(false));
                let flag = done.clone();
                dioxus::core::spawn_forever(async move {
                    let _ = server.report_playback(&r).await;
                    flag.set(true);
                    // Stopping a converted stream can take longer than we
                    // wait below; when the report does land, the page we're
                    // back on (details, Home rows) reloads its resume point.
                    actions.changed();
                });
                for _ in 0..30 {
                    if done.get() {
                        break;
                    }
                    crate::time::sleep(Duration::from_millis(50)).await;
                }
            }
            match to {
                Some(route) => {
                    nav.replace(route);
                }
                None if nav.can_go_back() => nav.go_back(),
                None => {
                    nav.replace(Route::Home {});
                }
            }
        });
    };
    let mut exit = move || leave(None);
    let mut play_next = move || {
        if let Some(Ok(p)) = prepared.peek().as_ref()
            && let Some(next) = p.next.clone()
        {
            leave(Some(Route::Player {
                id: next.id,
                start: 0,
            }));
        }
    };

    let mut on_time = move || {
        let Some(v) = video.peek().clone() else {
            return;
        };
        let t = v.position();
        position.set(t);
        buffered.set(v.buffered_until());
        if let Some(d) = v.duration() {
            duration.set(d);
        }
        // Automatic skipping, once per segment so seeking back into an
        // intro lets you watch it.
        if auto_skip
            && let Some(Ok(p)) = prepared.peek().as_ref()
            && let Some(seg) = session::segment_at(&p.segments, t)
            && !skipped.peek().contains(&seg.start)
        {
            skipped.write().push(seg.start);
            v.seek(seg.end);
        }
    };

    // What each player shortcut does.
    let mut rate = use_signal(|| 1.0f64);
    // Hold Right (or press and hold the picture) for double speed.
    let mut hold = use_signal(extras::Hold::default);
    // A press that became a hold mustn't also count as a click on release.
    let mut swallow_click = use_signal(|| false);
    let mut apply_rate = move |r: f64| {
        rate.set(r);
        if let Some(v) = video.peek().as_ref() {
            v.set_rate(r);
        }
    };
    let mut hold_event = move |e: extras::HoldEvent| match e {
        extras::HoldEvent::Start => {
            apply_rate(extras::HOLD_RATE);
            ctl.flash(t("player.hold_speed").to_string());
        }
        extras::HoldEvent::Restore(r) => {
            apply_rate(r);
            ctl.flash(format!("{r}\u{00d7}"));
        }
        extras::HoldEvent::Wait | extras::HoldEvent::Tap => {}
    };
    // Frame rate of the video stream, for frame stepping.
    let fps = move || -> Option<f64> {
        match prepared.peek().as_ref() {
            Some(Ok(p)) => tracks_of(p, StreamKind::Video)
                .first()
                .and_then(|s| s.frame_rate),
            _ => None,
        }
    };
    let flash = move |text: String| ctl.flash(text);
    let mut run_action = move |action: Action| {
        let v = video.peek().clone();
        match action {
            Action::PlayPause => {
                ctl.toggle_play();
                ctl.poke();
            }
            Action::JumpBack | Action::JumpForward => {
                ctl.seek_by(if action == Action::JumpBack {
                    -step
                } else {
                    step
                });
                ctl.poke();
            }
            Action::Fullscreen => {
                if let Some(v) = v {
                    v.toggle_fullscreen();
                }
            }
            Action::Mute => {
                if v.is_some() {
                    let muted = ctl.toggle_mute();
                    flash(
                        t(if muted {
                            "player.muted"
                        } else {
                            "player.unmuted"
                        })
                        .to_string(),
                    );
                }
            }
            Action::VolumeUp | Action::VolumeDown => {
                if v.is_some() {
                    let delta = if action == Action::VolumeUp {
                        VOLUME_STEP
                    } else {
                        -VOLUME_STEP
                    };
                    // Read into a local first: a `peek()` guard kept alive
                    // across `set_volume` makes its write panic.
                    let now = *ctl.volume.peek();
                    ctl.set_volume(now + delta);
                    let mut app = app;
                    ctl.save_volume(&mut app);
                    let after = *ctl.volume.peek();
                    flash(volume_label(after));
                }
            }
            Action::Subtitles | Action::Audio => {
                let Some(Ok(p)) = prepared.peek().clone() else {
                    return;
                };
                if action == Action::Subtitles {
                    // Off, then each track in turn, then off again.
                    let mut options: Vec<Option<u32>> = vec![None];
                    options.extend(
                        tracks_of(&p, StreamKind::Subtitle)
                            .iter()
                            .map(|s| Some(s.index)),
                    );
                    let now = *ctl.subtitle.peek();
                    let at = options.iter().position(|o| *o == now).unwrap_or(0);
                    let next = options[(at + 1) % options.len()];
                    let label = next
                        .and_then(|i| p.source.stream(i))
                        .map(|s| s.label())
                        .unwrap_or_else(|| t("player.subtitles_off").to_string());
                    ctl.set_subtitle(next);
                    flash(t("player.subtitles_now").replace("{label}", &label));
                } else {
                    let audio = tracks_of(&p, StreamKind::Audio);
                    if audio.len() < 2 {
                        return;
                    }
                    let at = audio
                        .iter()
                        .position(|s| Some(s.index) == p.audio)
                        .unwrap_or(0);
                    let next = &audio[(at + 1) % audio.len()];
                    flash(t("player.audio_now").replace("{label}", &next.label()));
                    ctl.set_audio(next.index);
                }
            }
            Action::Info => {
                let mut m = ctl.menu;
                let open = *m.peek() == Some(Menu::Info);
                m.set(if open { None } else { Some(Menu::Info) });
                ctl.poke();
            }
            Action::Skip => {
                if let Some(Ok(p)) = prepared.peek().as_ref()
                    && let Some(seg) = session::segment_at(&p.segments, *position.peek())
                {
                    ctl.seek_to(seg.end);
                }
            }
            Action::Next => play_next(),
            Action::SpeedUp | Action::SpeedDown | Action::SpeedReset => {
                // Half to double speed in quarter steps, like most players.
                const RATES: [f64; 7] = [0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0];
                let now = *rate.peek();
                let at = RATES
                    .iter()
                    .position(|r| (*r - now).abs() < 0.01)
                    .unwrap_or(2);
                let next = match action {
                    Action::SpeedUp => RATES[(at + 1).min(RATES.len() - 1)],
                    Action::SpeedDown => RATES[at.saturating_sub(1)],
                    _ => 1.0,
                };
                rate.set(next);
                if let Some(v) = v {
                    v.set_rate(next);
                }
                flash(format!("{next}\u{00d7}"));
            }
            Action::Fit => {
                let mut app = app;
                let fill = ctl.toggle_fill(&mut app);
                flash(t(if fill { "player.fill" } else { "player.fit" }).to_string());
            }
            Action::Bookmark => {
                if let Some(Ok(p)) = prepared.peek().as_ref() {
                    flash(bookmarks::add_here(&p.item, *position.peek()));
                }
            }
            Action::Pip => {
                if let Some(v) = v.filter(|v| v.pip_supported()) {
                    v.toggle_pip();
                }
            }
            Action::FrameBack | Action::FrameForward => {
                if let Some(v) = v {
                    // Frame stepping only makes sense while paused.
                    if !v.paused() {
                        v.pause();
                    }
                    let target = extras::frame_step(
                        v.position(),
                        action == Action::FrameForward,
                        fps(),
                        *duration.peek(),
                    );
                    v.seek(target);
                    ctl.poke();
                }
            }
            Action::Search | Action::Home | Action::Help => {}
        }
    };

    let keydown = move |evt: KeyboardEvent| {
        let key = evt.key().to_string();
        let k = keys::map(&key, crate::app::key_code(&evt));
        let showing = *ctl.visible.peek();
        let menu_open = ctl.menu.peek().is_some();
        // Space always plays and pauses, on any keyboard.
        if key == " " {
            evt.prevent_default();
            ctl.toggle_play();
            ctl.poke();
            return;
        }
        // Keyboard shortcuts from Settings (none of them can be arrows,
        // Enter or Esc, so they never collide with remote keys).
        let action = if letter_keys {
            crate::shortcuts::press(&evt)
                .and_then(|b| crate::shortcuts::find(&app, &b, &Action::PLAYER))
        } else {
            None
        };
        if let Some(action) = action {
            evt.prevent_default();
            run_action(action);
            return;
        }
        // Shift+1 .. Shift+9: jump to 10 % .. 90 % (by physical key, since
        // Shift+1 types a different character on each keyboard layout).
        if letter_keys
            && let Some(to) = extras::percent_target(
                &evt.code().to_string(),
                evt.modifiers().shift(),
                *duration.peek(),
            )
        {
            evt.prevent_default();
            ctl.seek_to(to);
            let pct = (to / *duration.peek() * 100.0).round();
            ctl.flash(t("player.at_percent").replace("{n}", &pct.to_string()));
            ctl.poke();
            return;
        }
        let Some(k) = k else { return };
        // Any other key ends a hold whose key-up went missing.
        if k != RemoteKey::Right && hold.peek().active() {
            let e = hold.write().release();
            hold_event(e);
        }
        match k {
            RemoteKey::Back => {
                evt.prevent_default();
                if menu_open {
                    ctl.menu.clone().set(None);
                    focus.focus("player-play");
                } else if showing && !*paused.peek() {
                    ctl.visible.clone().set(false);
                } else {
                    exit();
                }
            }
            RemoteKey::PlayPause => {
                ctl.toggle_play();
                ctl.poke();
            }
            // Right with the controls hidden: a tap jumps forward on release,
            // holding it plays at double speed (extras::Hold).
            RemoteKey::Right if !showing => {
                evt.prevent_default();
                let now = js_now();
                let r = *rate.peek();
                let e = hold.write().press(now, r);
                hold_event(e);
            }
            RemoteKey::Left if !showing => {
                evt.prevent_default();
                ctl.seek_by(-step);
                ctl.poke();
            }
            RemoteKey::Select if !showing => {
                evt.prevent_default();
                ctl.toggle_play();
                ctl.poke();
            }
            RemoteKey::Up | RemoteKey::Down | RemoteKey::Left | RemoteKey::Right => {
                evt.prevent_default();
                if !showing {
                    ctl.poke();
                    return;
                }
                ctl.poke();
                let dir = match k {
                    RemoteKey::Up => Direction::Up,
                    RemoteKey::Down => Direction::Down,
                    RemoteKey::Left => Direction::Left,
                    _ => Direction::Right,
                };
                let f = focus.clone();
                spawn(async move {
                    f.navigate(dir, false, false).await;
                });
            }
            _ => ctl.poke(),
        }
    };

    let state = prepared.read().clone();
    let p_ok = match &state {
        Some(Ok(p)) => Some(p.clone()),
        _ => None,
    };
    let near_end = p_ok.as_ref().is_some_and(|p| {
        p.next.is_some()
            && *duration.read() > 0.0
            && *position.read() >= session::up_next_from(&p.segments, *duration.read())
    });
    let segment = p_ok
        .as_ref()
        .and_then(|p| session::segment_at(&p.segments, *position.read()).cloned())
        .filter(|_| skip_button);
    let raised = *ctl.visible.read() || near_end;

    rsx! {
        div {
            class: "lm-player",
            // The player is always dark: its title and controls sit over the
            // picture on black, so the Light theme's dark text would vanish.
            // OLED keeps its own (darker) tokens.
            "data-theme": if app.appearance().theme == "oled" { "oled" } else { "dark" },
            "data-controls": if *ctl.visible.read() { "shown" } else { "hidden" },
            "data-pause-screen": if (ctl.pause_idle)() && paused() { "true" } else { "false" },
            style: if *ctl.bar_h.read() > 0.0 { format!("--lm-bar-h: {}px", *ctl.bar_h.read()) } else { String::new() },
            tabindex: "-1",
            onkeydown: keydown,
            onkeyup: move |evt: KeyboardEvent| {
                let k = keys::map(&evt.key().to_string(), crate::app::key_code(&evt));
                if k == Some(RemoteKey::Right) {
                    let e = hold.write().release();
                    if e == extras::HoldEvent::Tap {
                        ctl.seek_by(step);
                        ctl.poke();
                    }
                    hold_event(e);
                }
            },
            onmousemove: move |_| ctl.poke(),
            video {
                class: "lm-player-video",
                "data-fit": if (ctl.fill)() { "fill" } else { "fit" },
                "playsinline": "true",
                onmounted: move |evt: MountedEvent| {
                    #[cfg(target_arch = "wasm32")]
                    if let Some(el) = evt.data().downcast::<web_sys::Element>().cloned() {
                        let mut v = video;
                        let handle = lumara_platform::player::Video::from_element(el);
                        if let Some(h) = handle.as_ref() {
                            let start = *ctl.volume.peek();
                            h.set_volume(start);
                        }
                        // Still inside the Play click's user activation, which
                        // browsers require before going full screen.
                        if start_fullscreen && let Some(h) = handle.as_ref() {
                            h.enter_fullscreen();
                        }
                        v.set(handle);
                    }
                    #[cfg(not(target_arch = "wasm32"))]
                    let _ = (evt, start_fullscreen);
                },
                // Press and hold the picture for double speed (touch and mouse).
                onpointerdown: move |e: PointerEvent| {
                    // First finger or the main mouse button only (same rule
                    // as the scrub bar).
                    if !e.is_primary() || e.trigger_button().is_some_and(|b| b != dioxus::html::input_data::MouseButton::Primary) {
                        return;
                    }
                    let r = *rate.peek();
                    hold.write().press(js_now(), r);
                    spawn(async move {
                        crate::time::sleep(Duration::from_millis(extras::HOLD_MS as u64 + 20)).await;
                        let r = *rate.peek();
                        let e = hold.write().tick(js_now(), r);
                        hold_event(e);
                    });
                },
                onpointerup: move |_| {
                    let e = hold.write().release();
                    if matches!(e, extras::HoldEvent::Restore(_)) {
                        swallow_click.set(true);
                    }
                    hold_event(e);
                },
                onpointercancel: move |_| {
                    let e = hold.write().release();
                    hold_event(e);
                },
                // Pressed, then dragged off the picture: its pointerup goes
                // elsewhere, so leaving ends the hold (no click follows).
                onpointerleave: move |_| {
                    let e = hold.write().release();
                    hold_event(e);
                },
                onclick: move |_| {
                    if *swallow_click.peek() {
                        swallow_click.set(false);
                        return;
                    }
                    if touch && *ctl.visible.peek() {
                        ctl.visible.clone().set(false);
                    } else if touch {
                        ctl.poke();
                    } else {
                        ctl.toggle_play();
                        ctl.poke();
                    }
                },
                ontimeupdate: move |_| on_time(),
                ondurationchange: move |_| on_time(),
                onplaying: move |_| { paused.set(false); waiting.set(false); },
                onplay: move |_| {
                    paused.set(false);
                    needs_gesture.set(false);
                    if *started.peek() { report(ProgressEvent::Progress); }
                    ctl.poke();
                },
                onpause: move |_| {
                    paused.set(true);
                    // Shows the controls and starts the pause screen timer.
                    ctl.poke();
                    if *started.peek() { report(ProgressEvent::Progress); }
                },
                onwaiting: move |_| waiting.set(true),
                oncanplay: move |_| waiting.set(false),
                onseeked: move |_| { if *started.peek() { report(ProgressEvent::Progress); } },
                onended: move |_| {
                    ended.set(true);
                    let has_next = matches!(prepared.peek().as_ref(), Some(Ok(p)) if p.next.is_some());
                    if has_next && autoplay && !*ctl.up_next_cancelled.peek() { play_next(); } else { exit(); }
                },
                onerror: move |_| {
                    let msg = video.peek().as_ref().and_then(|v| v.error_message());
                    if msg.is_some() && !ctl.fall_back_to_stream() { error.set(msg); }
                },
            }
            // Music has no picture: show the cover, title and artist instead
            // of a black screen.
            if let Some(p) = p_ok.as_ref().filter(|p| p.item.kind == lumara_core::model::ItemKind::Track) {
                controls::NowPlaying { item: p.item.clone() }
            }
            SubtitleOverlay { cues, position, style: sub_style.clone(), raised, bar_h: *ctl.bar_h.read() }
            if ass.read().is_some() {
                styled::StyledOverlay {
                    track: ass,
                    video,
                    video_w: p_ok.as_ref().and_then(|p| p.source.video()).and_then(|s| s.width).map_or(0.0, f64::from),
                    video_h: p_ok.as_ref().and_then(|p| p.source.video()).and_then(|s| s.height).map_or(0.0, f64::from),
                    fill: ctl.fill,
                    raised,
                }
            }
            if let Some(text) = (ctl.toast)() {
                div { class: "lm-player-toast", role: "status", "{text}" }
            }
            // Screen readers hear when playback pauses or carries on (the
            // picture alone says nothing to someone who can't see it).
            span { class: "lm-sr-only", role: "status", "aria-live": "polite",
                if *started.read() {
                    if paused() { "{t(\"player.state_paused\")}" } else { "{t(\"player.state_playing\")}" }
                }
            }

            match (&state, error()) {
                (None, _) => rsx! { controls::Preparing {} },
                (Some(Err(Failure::Refused(reasons))), _) => rsx! { controls::Refused { reasons: reasons.clone(), onback: move |_| exit() } },
                (Some(Err(Failure::Message(m))), _) => rsx! { controls::Problem { message: m.clone(), onback: move |_| exit() } },
                (Some(Ok(p)), Some(e)) => rsx! { controls::Unplayable { prepared: p.clone(), detail: e.clone(),
                    can_convert: ctl.can_convert(never_convert_video),
                    onconvert: move |_| ctl.convert(), onback: move |_| exit() } },
                (Some(Ok(p)), None) => rsx! {
                    if paused_for_net() { controls::Status { text: t("player.connection_lost").to_string(), busy: false } }
                    else if *waiting.read() && (!*paused.read() || !*started.read()) { controls::Status { text: String::new(), busy: true } }
                    if *needs_gesture.read() { controls::Status { text: t("player.tap_to_play").to_string(), busy: false } }
                    controls::Chrome { prepared: p.clone(), step, onback: move |_| exit() }
                    if (ctl.pause_idle)() && paused() {
                        controls::PauseScreen {
                            prepared: p.clone(),
                            remaining: (*duration.read() - *position.read()).max(0.0),
                        }
                    }
                    if let Some(seg) = segment {
                        controls::SkipButton { kind: seg.kind, onskip: move |_| ctl.seek_to(seg.end) }
                    }
                    if near_end && autoplay && !*ctl.up_next_cancelled.read() && let Some(next) = p.next.clone() {
                        controls::UpNext {
                            next,
                            remaining: (*duration.read() - *position.read()).max(0.0),
                            onplay: move |_| play_next(),
                            oncancel: move |_| ctl.up_next_cancelled.clone().set(true),
                        }
                    }
                },
            }
        }
    }
}

/// Human label for the ladder rung (for the info panel and debug overlay).
pub(crate) fn rung_key(r: Rung) -> &'static str {
    match r {
        Rung::DirectPlay => "player.method.DirectPlay",
        Rung::DirectStream => "player.method.DirectStream",
        Rung::AudioConversion => "player.method.AudioConversion",
        Rung::VideoConversion => "player.method.VideoConversion",
    }
}

/// Audio and subtitle choices for the menus.
/// Milliseconds from the page clock, for telling a tap from a hold.
fn js_now() -> f64 {
    #[cfg(target_arch = "wasm32")]
    {
        js_sys::Date::now()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        0.0
    }
}

pub(crate) fn tracks_of(p: &Prepared, kind: StreamKind) -> Vec<lumara_core::playback::MediaStream> {
    p.source.streams_of(kind).cloned().collect()
}
