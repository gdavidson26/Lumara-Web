//! Small pure helpers for the details page: dates, file sizes, the facts
//! line, links to public databases and format badges. Kept apart from the
//! screen so they're easy to test (and reused by the player's pause screen).

use lumara_core::model::{ItemKind, MediaItem};
use lumara_core::playback::{MediaStream, StreamKind, VideoRange};

use crate::i18n::t;

/// "4 May 2022" from `YYYY-MM-DD` (in the device's own format on the web).
pub fn long_date(iso: &str) -> Option<String> {
    // A month or day out of range is a bad date from the server: show none.
    let m: u32 = iso.get(5..7)?.parse().ok()?;
    let d: u32 = iso.get(8..10)?.parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let days = crate::time::days_of_ymd(iso)?;
    Some(crate::time::date_text(days, crate::time::DateStyle::Long))
}

/// "12.4 GB" / "830 MB" / "15 KB" (decimal units, as drives are sold).
/// Also used by the Server screen for log files and free space.
pub fn file_size(bytes: u64) -> String {
    let gb = bytes as f64 / 1_000_000_000.0;
    if gb >= 1.0 {
        format!("{} GB", crate::i18n::decimal(gb, 1, 1))
    } else if bytes >= 1_000_000 {
        format!("{:.0} MB", bytes as f64 / 1_000_000.0)
    } else {
        format!("{} KB", bytes.div_ceil(1000))
    }
}

/// Release date, critics' score and file size, as short phrases. (Genres
/// and studios are links of their own, see `TagLinks`.)
pub fn detail_facts(item: &MediaItem) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(d) = item.premiere.as_deref().and_then(long_date) {
        let key = if item.kind == ItemKind::Episode {
            "details.aired"
        } else {
            "details.released"
        };
        out.push(t(key).replace("{d}", &d));
    }
    if let Some(c) = item.critic_rating.filter(|c| *c > 0.0) {
        out.push(t("details.critics").replace("{n}", &format!("{c:.0}")));
    }
    if let Some(b) = item.file_size {
        out.push(file_size(b));
    }
    out
}

/// Links to the title on public databases (IMDb, TMDB, TVDB, Letterboxd).
pub fn external_links(item: &MediaItem) -> Vec<(&'static str, String)> {
    let e = &item.external;
    let tv = matches!(
        item.kind,
        ItemKind::Series | ItemKind::Season | ItemKind::Episode
    );
    let mut out = Vec::new();
    if let Some(id) = &e.imdb {
        out.push(("IMDb", format!("https://www.imdb.com/title/{id}/")));
    }
    if let Some(id) = &e.tmdb {
        let kind = if tv { "tv" } else { "movie" };
        out.push(("TMDB", format!("https://www.themoviedb.org/{kind}/{id}")));
        if item.kind == ItemKind::Movie {
            out.push(("Letterboxd", format!("https://letterboxd.com/tmdb/{id}")));
        }
    }
    if let Some(id) = &e.tvdb
        && tv
    {
        out.push((
            "TVDB",
            format!("https://thetvdb.com/dereferrer/series/{id}"),
        ));
    }
    // Ids come from the server's metadata: keep only plain ids, so nothing
    // odd can end up in a link.
    out.retain(|(_, url)| {
        url.chars()
            .all(|c| c.is_ascii_alphanumeric() || ":/.-_".contains(c))
    });
    out
}

/// Short labels for what's in the file: resolution, dynamic range, video
/// codec and the main audio format, e.g. `["4K", "Dolby Vision", "HEVC",
/// "Dolby Atmos 7.1"]`. Empty for items without streams (shows, seasons).
pub fn format_badges(streams: &[MediaStream]) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(v) = streams.iter().find(|s| s.kind == StreamKind::Video) {
        let res = crate::media::quality_label(v.width.unwrap_or(0), v.height.unwrap_or(0));
        out.extend(res.map(str::to_string));
        match v.range {
            VideoRange::DolbyVision => out.push("Dolby Vision".into()),
            VideoRange::Hdr10 => out.push("HDR10".into()),
            VideoRange::Hlg => out.push("HLG".into()),
            VideoRange::Sdr => {}
        }
        let codec = match v.codec.as_str() {
            "hevc" | "h265" => "HEVC".to_string(),
            "h264" | "avc" => "H.264".to_string(),
            "av1" => "AV1".to_string(),
            "vp9" => "VP9".to_string(),
            "mpeg2video" => "MPEG-2".to_string(),
            "vc1" => "VC-1".to_string(),
            other => other.to_uppercase(),
        };
        if !codec.is_empty() {
            out.push(codec);
        }
    }
    // The default audio track, else the first.
    let audio = streams.iter().filter(|s| s.kind == StreamKind::Audio).fold(
        None::<&MediaStream>,
        |best, s| match best {
            Some(b) if b.is_default || !s.is_default => Some(b),
            _ => Some(s),
        },
    );
    if let Some(a) = audio {
        let profile = a.profile.as_deref().unwrap_or("").to_ascii_lowercase();
        let name = if profile.contains("atmos") {
            "Dolby Atmos".to_string()
        } else {
            match a.codec.as_str() {
                "truehd" => "Dolby TrueHD".to_string(),
                "eac3" => "Dolby Digital+".to_string(),
                "ac3" => "Dolby Digital".to_string(),
                "dts" if profile.contains("ma") => "DTS-HD MA".to_string(),
                "dts" if profile.contains("x") => "DTS:X".to_string(),
                "dts" => "DTS".to_string(),
                "aac" => "AAC".to_string(),
                "flac" => "FLAC".to_string(),
                other => other.to_uppercase(),
            }
        };
        let channels = match a.channels {
            Some(8) => " 7.1",
            Some(6) => " 5.1",
            Some(2) => " stereo",
            Some(1) => " mono",
            _ => "",
        };
        if !name.is_empty() {
            out.push(format!("{name}{channels}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(kind: StreamKind, codec: &str) -> MediaStream {
        MediaStream {
            index: 0,
            kind,
            codec: codec.into(),
            language: None,
            display_title: String::new(),
            channels: None,
            width: None,
            height: None,
            bit_depth: None,
            frame_rate: None,
            profile: None,
            range: VideoRange::Sdr,
            is_default: false,
            is_forced: false,
            is_external: false,
            is_text: false,
            delivery_url: None,
        }
    }

    #[test]
    fn badges_for_a_4k_dolby_vision_atmos_film() {
        let mut v = s(StreamKind::Video, "hevc");
        v.width = Some(3840);
        v.height = Some(1606);
        v.range = VideoRange::DolbyVision;
        let mut a = s(StreamKind::Audio, "truehd");
        a.profile = Some("Dolby TrueHD + Dolby Atmos".into());
        a.channels = Some(8);
        a.is_default = true;
        let mut other = s(StreamKind::Audio, "ac3");
        other.channels = Some(6);
        assert_eq!(
            format_badges(&[v, other, a]),
            vec!["4K", "Dolby Vision", "HEVC", "Dolby Atmos 7.1"]
        );
    }

    #[test]
    fn dates_and_sizes() {
        assert_eq!(long_date("2022-05-04").as_deref(), Some("4 May 2022"));
        assert_eq!(long_date("2022-13-04"), None);
        assert_eq!(long_date("nope"), None);
        assert_eq!(file_size(12_400_000_000), "12.4 GB");
        assert_eq!(file_size(830_000_000), "830 MB");
        assert_eq!(file_size(15_586), "16 KB");
        assert_eq!(file_size(830_000_000), "830 MB");
    }

    #[test]
    fn scope_1080p_and_plain_audio() {
        let mut v = s(StreamKind::Video, "h264");
        v.width = Some(1920);
        v.height = Some(804);
        let mut a = s(StreamKind::Audio, "ac3");
        a.channels = Some(6);
        assert_eq!(
            format_badges(&[v, a]),
            vec!["1080p", "H.264", "Dolby Digital 5.1"]
        );
        assert!(format_badges(&[]).is_empty());
    }

    #[test]
    fn poster_audio_tag() {
        let mut item: MediaItem = serde_json::from_value(serde_json::json!({
            "id": "x", "kind": "Movie", "title": "x", "year": null, "overview": null,
            "tagline": null, "official_rating": null, "community_rating": null,
            "critic_rating": null, "runtime_minutes": null, "genres": [],
            "primary": null, "backdrop": null, "logo": null, "thumb": null,
            "series_primary": null, "episode": null,
            "user": {"played": false, "favorite": false, "progress_percent": null,
                     "resume_seconds": null, "unplayed_count": null},
            "people": [], "child_count": null
        }))
        .unwrap();
        assert_eq!(crate::media::audio_tag(&item), None);
        let mut a = s(StreamKind::Audio, "eac3");
        a.channels = Some(6);
        item.streams = vec![a.clone()];
        assert_eq!(crate::media::audio_tag(&item), Some("5.1"));
        a.profile = Some("Dolby Digital Plus + Dolby Atmos".into());
        item.streams = vec![a];
        assert_eq!(crate::media::audio_tag(&item), Some("Atmos"));
        let mut stereo = s(StreamKind::Audio, "aac");
        stereo.channels = Some(2);
        item.streams = vec![stereo];
        assert_eq!(crate::media::audio_tag(&item), None);
    }
}
