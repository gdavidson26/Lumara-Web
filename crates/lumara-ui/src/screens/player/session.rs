//! Playback preparation and the small pure rules the player follows.
//!
//! [`prepare`] does everything between "Play" and the first frame: fetch the
//! item, ask the server how to play it with our device profile, run the
//! direct-play ladder, and collect skip segments, trickplay and the next
//! episode. The rest are pure helpers (settings → preferences, segment
//! lookup, time formatting) so they can be unit-tested without a browser.

use std::cell::OnceCell;

use lumara_core::model::{ItemKind, MediaItem};
use lumara_core::playback::{
    MediaSegment, MediaSource, PlaybackRequest, SegmentKind, StreamKind, TrickplayInfo,
    seconds_to_ticks,
};
use lumara_core::server::MediaServer;
use lumara_playback::{
    DeviceCapabilities, Plan, PlanError, PlaybackPrefs, StreamTarget, SubtitleRenderers,
    build_profile, decide, direct_play_holds,
};

use crate::state::AppState;

thread_local! {
    /// The device probe runs once per session; answers don't change while
    /// the app is open.
    static CAPS: OnceCell<DeviceCapabilities> = const { OnceCell::new() };
}

/// What this device can decode (probed on first use).
pub fn capabilities() -> DeviceCapabilities {
    CAPS.with(|c| {
        c.get_or_init(|| DeviceCapabilities::from_probe(&lumara_platform::media::probe()))
            .clone()
    })
}

/// Subtitle formats Lumara can show itself on this platform. PGS uses
/// libpgs. ASS and SSA are listed so the server never burns them into the
/// picture (that would convert the video); Lumara draws them with their own
/// styling (`styled.rs`), or as plain text when styled subtitles are off.
pub const RENDERERS: SubtitleRenderers = SubtitleRenderers {
    ass: true,
    pgs: true,
};

/// Rewrites a text subtitle address to ask for WebVTT (`Stream.ass` →
/// `Stream.vtt`); Jellyfin's subtitle endpoint converts on the fly.
pub fn as_vtt(relative: &str) -> String {
    with_format(relative, "vtt")
}

/// Rewrites a text subtitle address to ask for another format by its file
/// extension (`Stream.srt` → `Stream.ass`).
pub fn with_format(relative: &str, ext: &str) -> String {
    let (path, query) = match relative.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (relative, None),
    };
    let path = match path.rfind('.') {
        Some(dot) if !path[dot..].contains('/') => format!("{}.{ext}", &path[..dot]),
        _ => path.to_string(),
    };
    match query {
        Some(q) => format!("{path}?{q}"),
        None => path,
    }
}

/// Reads the viewer's playback settings.
pub fn prefs(app: &AppState) -> PlaybackPrefs {
    let max_bitrate = match app.choice("playback.max_bitrate", "auto").as_str() {
        "auto" => None,
        mbps => mbps.parse::<u64>().ok().map(|m| m * 1_000_000),
    };
    let max_audio_channels = app
        .choice("playback.audio_channels", "auto")
        .parse::<u32>()
        .unwrap_or(6);
    PlaybackPrefs {
        max_bitrate,
        never_transcode_video: app.flag("playback.never_transcode_video", false),
        max_audio_channels,
        server_tone_mapping: app.choice("playback.hdr_on_sdr", "device") == "server",
    }
}

/// Seconds Left/Right jump.
pub fn seek_step(app: &AppState) -> f64 {
    app.choice("playback.seek_step", "10")
        .parse::<f64>()
        .unwrap_or(10.0)
}

/// Track choices made in the player (None = use the server's default).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Tracks {
    /// Audio stream index.
    pub audio: Option<u32>,
    /// Subtitle stream index; `Some(None)` means "off".
    pub subtitle: Option<Option<u32>>,
    /// The original file failed to play here, so ask for a stream instead.
    pub skip_direct_play: bool,
    /// The stream failed too and the viewer asked for a converted one:
    /// no remux either, the server converts video and audio.
    pub convert: bool,
}

/// Everything the player needs once playback can start.
#[derive(Debug, Clone, PartialEq)]
pub struct Prepared {
    /// The item.
    pub item: MediaItem,
    /// The chosen version of it.
    pub source: MediaSource,
    /// How it's delivered.
    pub plan: Plan,
    /// Full URL for the player.
    pub url: String,
    /// For progress reports.
    pub play_session_id: String,
    /// Audio stream in use.
    pub audio: Option<u32>,
    /// Subtitle stream in use (None = off).
    pub subtitle: Option<u32>,
    /// Skippable parts.
    pub segments: Vec<MediaSegment>,
    /// Seek previews.
    pub trickplay: Option<TrickplayInfo>,
    /// The episode after this one.
    pub next: Option<MediaItem>,
}

/// Why playback couldn't start.
#[derive(Debug, Clone, PartialEq)]
pub enum Failure {
    /// Plain message for the viewer.
    Message(String),
    /// "Never convert video" blocked it; the reasons explain why it would.
    Refused(Vec<lumara_playback::Reason>),
}

/// The catalogue key for why the video element stopped. `detail` is the
/// player bridge's message: "media error N" for the element's own
/// `MediaError` codes (2 network, 3 decode, 4 format not supported, see
/// <https://developer.mozilla.org/en-US/docs/Web/API/MediaError/code>), or a
/// stream library's own text (hls.js), which only says the stream broke.
pub fn problem_key(detail: &str) -> &'static str {
    match detail.trim() {
        "media error 2" => "player.problem_network",
        "media error 3" => "player.problem_decode",
        "media error 4" => "player.problem_format",
        _ => "player.problem_stream",
    }
}

/// Prepares playback of `item_id` from `start` seconds.
pub async fn prepare(
    server: &dyn MediaServer,
    item_id: &str,
    start: f64,
    tracks: Tracks,
    prefs: &PlaybackPrefs,
    queued: Option<Option<MediaItem>>,
    version: Option<String>,
) -> Result<Prepared, Failure> {
    let msg = |e: lumara_core::CoreError| Failure::Message(crate::fault::error_text(&e));
    let item = server.item(item_id).await.map_err(msg)?;
    let caps = capabilities();
    // Live TV: HLS with TS segments (see `live_tv_profile`), always from
    // "now", and no "next" to offer.
    let live = item.kind == ItemKind::Channel;
    let mut profile = build_profile(&caps, prefs, RENDERERS);
    if live {
        profile = lumara_playback::live_tv_profile(profile);
    }
    let request = PlaybackRequest {
        item_id: item_id.to_string(),
        profile,
        max_bitrate: prefs.max_bitrate,
        start_ticks: (start > 0.0 && !live).then(|| seconds_to_ticks(start)),
        audio_index: tracks.audio,
        subtitle_index: tracks.subtitle.flatten(),
        subtitles_off: tracks.subtitle == Some(None),
        // The version the viewer picked on the title's page, if any.
        media_source_id: version.clone(),
        allow_direct_play: !tracks.skip_direct_play && !tracks.convert,
        allow_stream_copy: !tracks.convert,
        allow_video_transcode: !prefs.never_transcode_video,
        allow_audio_transcode: true,
    };
    let mut info = server.playback_info(&request).await.map_err(msg)?;
    // Don't take "direct play" on trust: if our own probe disagrees, ask
    // again with direct play off (see `direct_play_holds`).
    let picked = |sources: &[MediaSource]| {
        sources
            .iter()
            .find(|s| version.as_deref() == Some(s.id.as_str()))
            .or(sources.first())
            .cloned()
    };
    if let Some(first) = picked(&info.sources).as_ref()
        && first.supports_direct_play
        && request.allow_direct_play
        && !direct_play_holds(first, &caps, tracks.audio)
    {
        let retry = PlaybackRequest {
            allow_direct_play: false,
            ..request.clone()
        };
        info = server.playback_info(&retry).await.map_err(msg)?;
    }
    let Some(source) = picked(&info.sources) else {
        return Err(Failure::Message(crate::i18n::t("player.error").to_string()));
    };
    let plan = match decide(&source, prefs) {
        Ok(p) => p,
        Err(PlanError::VideoConversionRefused(reasons)) => return Err(Failure::Refused(reasons)),
        Err(PlanError::NoPlayableStream) => {
            return Err(Failure::Message(crate::i18n::t("player.error").to_string()));
        }
    };
    let url = match &plan.target {
        StreamTarget::File => server.file_stream_url(item_id, &source, &info.play_session_id),
        StreamTarget::Hls(rel) | StreamTarget::Progressive(rel) => server.absolute_url(rel),
    };

    // Optional extras: failures here never stop playback.
    let segments = server.media_segments(item_id).await.unwrap_or_default();
    let trickplay = server
        .trickplay(item_id, &source.id, 240)
        .await
        .ok()
        .flatten();
    // A play queue (Play all, Shuffle) decides what's next, even at its end;
    // otherwise it's the next episode.
    let next = match queued {
        Some(q) => q,
        None if live => None,
        None => next_episode(server, &item).await,
    };

    let audio = tracks.audio.or(source.default_audio);
    let subtitle = match tracks.subtitle {
        Some(choice) => choice,
        None => source.default_subtitle,
    };
    Ok(Prepared {
        item,
        source,
        plan,
        url,
        play_session_id: info.play_session_id,
        audio,
        subtitle,
        segments,
        trickplay,
        next,
    })
}

/// The episode after `item` in its season, then the first of the next season.
async fn next_episode(server: &dyn MediaServer, item: &MediaItem) -> Option<MediaItem> {
    if item.kind != ItemKind::Episode {
        return None;
    }
    let ep = item.episode.as_ref()?;
    let seasons = server.seasons(&ep.series_id).await.ok()?;
    let mut found = false;
    for season in seasons {
        let episodes = server.episodes(&ep.series_id, &season.id).await.ok()?;
        for e in episodes {
            if found {
                return Some(e);
            }
            if e.id == item.id {
                found = true;
            }
        }
    }
    None
}

/// The segment (intro, credits...) covering `t`, if the viewer wants to skip
/// it. Ends within the last second don't count, so the button doesn't flash.
pub fn segment_at(segments: &[MediaSegment], t: f64) -> Option<&MediaSegment> {
    segments.iter().find(|s| t >= s.start && t < s.end - 1.0)
}

/// i18n key for a segment's skip button.
pub fn skip_label(kind: SegmentKind) -> &'static str {
    match kind {
        SegmentKind::Intro => "player.skip.intro",
        SegmentKind::Outro => "player.skip.outro",
        SegmentKind::Recap => "player.skip.recap",
        SegmentKind::Preview => "player.skip.preview",
        SegmentKind::Commercial => "player.skip.commercial",
    }
}

/// When to offer the next episode: during the credits segment if there is
/// one, else in the last 30 seconds.
pub fn up_next_from(segments: &[MediaSegment], duration: f64) -> f64 {
    segments
        .iter()
        .find(|s| s.kind == SegmentKind::Outro)
        .map(|s| s.start)
        .unwrap_or(duration - 30.0)
        .max(0.0)
}

/// `1:02:03` or `2:03`.
pub fn format_time(seconds: f64) -> String {
    let s = seconds.max(0.0).floor() as u64;
    let (h, m, s) = (s / 3600, (s / 60) % 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Subtitle streams that can be shown: text (drawn by us), PGS (libpgs), or
/// anything the server can burn in.
pub fn subtitle_streams(
    source: &MediaSource,
) -> impl Iterator<Item = &lumara_core::playback::MediaStream> {
    source.streams_of(StreamKind::Subtitle)
}

/// Whether picking this subtitle needs a new stream from the server (burned
/// in) rather than a separate file.
pub fn needs_burn_in(stream: &lumara_core::playback::MediaStream) -> bool {
    !stream.is_text && !(RENDERERS.pgs && stream.codec == "pgssub")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(kind: SegmentKind, start: f64, end: f64) -> MediaSegment {
        MediaSegment { kind, start, end }
    }

    #[test]
    fn vtt_addresses() {
        assert_eq!(
            as_vtt("/Videos/a/b/Subtitles/4/0/Stream.ass?ApiKey=x"),
            "/Videos/a/b/Subtitles/4/0/Stream.vtt?ApiKey=x"
        );
        assert_eq!(
            as_vtt("/Videos/a/b/Subtitles/3/0/Stream.vtt"),
            "/Videos/a/b/Subtitles/3/0/Stream.vtt"
        );
        assert_eq!(
            as_vtt("/Videos/a.b/Subtitles/3/0/Stream.srt"),
            "/Videos/a.b/Subtitles/3/0/Stream.vtt"
        );
        assert_eq!(
            as_vtt("/Videos/a.b/Subtitles/3/0/Stream"),
            "/Videos/a.b/Subtitles/3/0/Stream"
        );
        assert_eq!(
            with_format("/Videos/a/b/Subtitles/4/0/Stream.vtt?x=1", "ssa"),
            "/Videos/a/b/Subtitles/4/0/Stream.ssa?x=1"
        );
    }

    #[test]
    fn problem_reasons() {
        assert_eq!(problem_key("media error 3"), "player.problem_decode");
        assert_eq!(problem_key("media error 4"), "player.problem_format");
        assert_eq!(problem_key("media error 2"), "player.problem_network");
        assert_eq!(problem_key("fragLoadError"), "player.problem_stream");
        for key in [
            "player.problem_decode",
            "player.problem_format",
            "player.problem_network",
            "player.problem_stream",
        ] {
            assert!(crate::i18n::has(key), "{key}");
        }
    }

    #[test]
    fn times() {
        assert_eq!(format_time(0.0), "0:00");
        assert_eq!(format_time(65.9), "1:05");
        assert_eq!(format_time(3723.0), "1:02:03");
        assert_eq!(format_time(-4.0), "0:00");
    }

    #[test]
    fn segments() {
        let s = vec![
            seg(SegmentKind::Intro, 10.0, 40.0),
            seg(SegmentKind::Outro, 1300.0, 1400.0),
        ];
        assert!(segment_at(&s, 5.0).is_none());
        assert_eq!(segment_at(&s, 12.0).unwrap().kind, SegmentKind::Intro);
        assert!(
            segment_at(&s, 39.5).is_none(),
            "last second doesn't flash the button"
        );
        assert_eq!(up_next_from(&s, 1400.0), 1300.0);
        assert_eq!(up_next_from(&[], 1400.0), 1370.0);
        assert_eq!(up_next_from(&[], 10.0), 0.0);
    }
}
