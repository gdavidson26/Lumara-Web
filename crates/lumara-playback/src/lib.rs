//! # lumara-playback
//!
//! The heart of Lumara's **direct play first** promise.
//!
//! Pipeline:
//! 1. **Capability probe** ([`caps`]): this crate defines exactly which
//!    formats to ask the device about; each platform runs the questions
//!    (`canPlayType` / `MediaSource.isTypeSupported` in browsers; AVPlay on
//!    Tizen and `MediaCodecList` on Android in later phases) and hands the raw
//!    answers back, which [`caps::DeviceCapabilities::from_probe`] interprets.
//! 2. **Device profile** ([`profile`]): capabilities plus the viewer's
//!    preferences become the profile sent to the server, which then decides
//!    what can be sent as-is.
//! 3. **Decision ladder** ([`decision`]): Direct Play, then Direct Stream
//!    (remux, no re-encode), then audio-only conversion, then video conversion,
//!    which always shows why. "Never convert video" refuses the last rung with
//!    an explanation instead.
//!
//! Quirk tables keyed by OS and model year (webOS, Tizen, Android TV) arrive
//! with those platform phases. Desktop browsers answer the probe truthfully
//! for the formats asked here, so the web build needs no corrections yet; every
//! future entry must cite its source and carry a test.
//!
//! Rust never decodes video frames itself: decoding always happens in the
//! platform's native pipeline (the browser's `<video>` element here).
//!
//! [`ass`] reads and lays out styled ASS/SSA subtitles, so they're drawn on
//! the device instead of burned into the picture by the server.

pub mod ass;
pub mod caps;
pub mod decision;
pub mod profile;

pub use caps::{DeviceCapabilities, ProbeQuery, ProbeReport, probe_queries};
pub use decision::{Plan, PlanError, Reason, Rung, StreamTarget, decide, direct_play_holds};
pub use profile::{PlaybackPrefs, SubtitleRenderers, build_profile, live_tv_profile};
