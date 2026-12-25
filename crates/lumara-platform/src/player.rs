//! Video playback bridge: the one place that drives the platform's player.
//!
//! The UI holds a [`Video`] handle and calls plain methods (load, play,
//! seek...). On the web it wraps an `HTMLVideoElement`:
//!
//! - **Files** go straight into `video.src`, and so does HLS on browsers
//!   without Media Source Extensions (older iPhones), which play it natively.
//! - **HLS everywhere else** goes through hls.js (preferred over the
//!   browser's own HLS player, which stalls on some HEVC/HDR streams), loaded
//!   on first use with a dynamic
//!   `import()` from a hashed asset URL the UI passes in. Its worker is loaded
//!   from a file (`workerPath`), not a blob URL, so the strict CSP
//!   (`script-src 'self'`, no `blob:` workers) still holds.
//! - **PGS subtitles** go through libpgs the same way.
//!
//! Errors inside hls.js are reported by setting `data-lm-error` on the element
//! and firing an `error` event, so the UI's ordinary `onerror` handler sees
//! both native media errors and hls.js failures.
//!
//! TV players (webOS Starfish, Tizen AVPlay, Android Media3) implement the
//! same surface in their platform phases.

/// Where the vendored player libraries live (hashed asset URLs from the UI).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlayerLibraries {
    /// hls.js ES module.
    pub hls_module: String,
    /// hls.js worker script.
    pub hls_worker: String,
    /// libpgs ES module.
    pub pgs_module: String,
    /// libpgs worker script.
    pub pgs_worker: String,
}

/// What to load.
#[derive(Debug, Clone, PartialEq)]
pub struct VideoSource {
    /// Full URL (file or HLS playlist).
    pub url: String,
    /// The URL is an HLS playlist.
    pub hls: bool,
    /// Where to start, in seconds.
    pub start_seconds: f64,
}

/// A handle on the platform video element.
#[derive(Clone)]
pub struct Video {
    #[cfg(target_arch = "wasm32")]
    el: web_sys::HtmlVideoElement,
}

impl PartialEq for Video {
    fn eq(&self, other: &Self) -> bool {
        #[cfg(target_arch = "wasm32")]
        {
            self.el == other.el
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = other;
            true
        }
    }
}

#[cfg(target_arch = "wasm32")]
impl Video {
    /// Wraps a mounted `<video>` element. Returns `None` for anything else.
    pub fn from_element(el: web_sys::Element) -> Option<Video> {
        use wasm_bindgen::JsCast;
        el.dyn_into::<web_sys::HtmlVideoElement>()
            .ok()
            .map(|el| Video { el })
    }

    /// Loads a source and resolves once it's ready to play (HLS manifest
    /// parsed or file metadata loaded).
    pub async fn load(&self, src: &VideoSource, libs: &PlayerLibraries) -> Result<(), String> {
        let p = web::lm_attach(
            &self.el,
            &src.url,
            src.hls,
            &libs.hls_module,
            &libs.hls_worker,
            src.start_seconds,
        );
        wasm_bindgen_futures::JsFuture::from(p)
            .await
            .map(|_| ())
            .map_err(js_message)
    }

    /// Stops loading and frees hls.js. Safe to call twice.
    pub fn unload(&self) {
        web::lm_detach(&self.el);
    }

    /// Starts playback. Browsers can refuse without a user gesture; the error
    /// is returned so the UI can show a play button instead.
    pub async fn play(&self) -> Result<(), String> {
        match self.el.play() {
            Ok(p) => wasm_bindgen_futures::JsFuture::from(p)
                .await
                .map(|_| ())
                .map_err(js_message),
            Err(e) => Err(js_message(e)),
        }
    }

    /// Pauses.
    pub fn pause(&self) {
        let _ = self.el.pause();
    }

    /// Paused right now.
    pub fn paused(&self) -> bool {
        self.el.paused()
    }

    /// Current position in seconds.
    pub fn position(&self) -> f64 {
        self.el.current_time()
    }

    /// Seeks to `seconds`.
    pub fn seek(&self, seconds: f64) {
        self.el.set_current_time(seconds.max(0.0));
    }

    /// Duration in seconds, if known (HLS reports it once the playlist loads).
    pub fn duration(&self) -> Option<f64> {
        let d = self.el.duration();
        (d.is_finite() && d > 0.0).then_some(d)
    }

    /// End of the buffered range that contains the playhead, in seconds.
    pub fn buffered_until(&self) -> f64 {
        let t = self.el.current_time();
        let b = self.el.buffered();
        (0..b.length())
            .filter_map(|i| Some((b.start(i).ok()?, b.end(i).ok()?)))
            .find(|(s, e)| *s <= t + 0.5 && t <= *e)
            .map(|(_, e)| e)
            .unwrap_or(t)
    }

    /// Volume 0.0–1.0.
    pub fn volume(&self) -> f64 {
        self.el.volume()
    }

    /// Sets volume 0.0–1.0.
    pub fn set_volume(&self, v: f64) {
        self.el.set_volume(v.clamp(0.0, 1.0));
    }

    /// Muted.
    pub fn muted(&self) -> bool {
        self.el.muted()
    }

    /// Mutes or unmutes.
    pub fn set_muted(&self, m: bool) {
        self.el.set_muted(m);
    }

    /// Playback speed (1.0 = normal).
    pub fn set_rate(&self, rate: f64) {
        self.el.set_playback_rate(rate);
    }

    /// The last error: hls.js details or the native MediaError code.
    pub fn error_message(&self) -> Option<String> {
        if let Some(m) = self.el.get_attribute("data-lm-error") {
            return Some(m);
        }
        self.el.error().map(|e| format!("media error {}", e.code()))
    }

    /// Toggles full screen on the player's container (the element's parent),
    /// so overlays and subtitles stay visible. On an iPhone, which has no
    /// full screen for page elements, the video alone goes full screen in
    /// Apple's own player.
    pub fn toggle_fullscreen(&self) {
        web::lm_fullscreen(&self.el, 0);
    }

    /// Enters full screen when the browser allows it (it must follow a click
    /// or key press). Does nothing on an iPhone, where only Apple's own player
    /// can be full screen and Lumara's subtitles wouldn't show.
    pub fn enter_fullscreen(&self) {
        web::lm_fullscreen(&self.el, 1);
    }

    /// Leaves full screen if the page is in it.
    pub fn leave_fullscreen(&self) {
        web::lm_fullscreen(&self.el, 2);
    }

    /// The browser can show this video picture-in-picture (Chrome, Edge,
    /// Safari; not Firefox, which has its own button, or TV engines).
    pub fn pip_supported(&self) -> bool {
        web::lm_pip_supported(&self.el)
    }

    /// Opens or closes picture-in-picture. Must follow a click or key press.
    /// Lumara's own subtitles are drawn over the page, so they don't appear
    /// in the floating window.
    pub fn toggle_pip(&self) {
        web::lm_pip(&self.el);
    }

    /// The video is in picture-in-picture right now.
    pub fn pip_active(&self) -> bool {
        web::lm_pip_active(&self.el)
    }

    /// Attaches a PGS renderer for an image subtitle file.
    pub async fn attach_pgs(&self, url: &str, libs: &PlayerLibraries) -> Result<(), String> {
        let p = web::lm_pgs(&self.el, url, &libs.pgs_module, &libs.pgs_worker);
        wasm_bindgen_futures::JsFuture::from(p)
            .await
            .map(|_| ())
            .map_err(js_message)
    }

    /// Removes the PGS renderer and its canvas, including one whose file is
    /// still loading. Does nothing when there is none.
    pub fn detach_pgs(&self) {
        web::lm_pgs_clear(&self.el);
    }
}

/// Native builds have no video element; every call is a no-op so shared UI
/// code compiles and unit tests run.
#[cfg(not(target_arch = "wasm32"))]
#[allow(missing_docs, clippy::unused_async)]
impl Video {
    pub async fn load(&self, _src: &VideoSource, _libs: &PlayerLibraries) -> Result<(), String> {
        Err("no video element outside a browser".into())
    }
    pub fn unload(&self) {}
    pub async fn play(&self) -> Result<(), String> {
        Ok(())
    }
    pub fn pause(&self) {}
    pub fn paused(&self) -> bool {
        true
    }
    pub fn position(&self) -> f64 {
        0.0
    }
    pub fn seek(&self, _seconds: f64) {}
    pub fn duration(&self) -> Option<f64> {
        None
    }
    pub fn buffered_until(&self) -> f64 {
        0.0
    }
    pub fn volume(&self) -> f64 {
        1.0
    }
    pub fn set_volume(&self, _v: f64) {}
    pub fn muted(&self) -> bool {
        false
    }
    pub fn set_muted(&self, _m: bool) {}
    pub fn set_rate(&self, _rate: f64) {}
    pub fn error_message(&self) -> Option<String> {
        None
    }
    pub fn toggle_fullscreen(&self) {}
    pub fn pip_supported(&self) -> bool {
        false
    }
    pub fn toggle_pip(&self) {}
    pub fn pip_active(&self) -> bool {
        false
    }
    pub fn enter_fullscreen(&self) {}
    pub fn leave_fullscreen(&self) {}
    pub async fn attach_pgs(&self, _url: &str, _libs: &PlayerLibraries) -> Result<(), String> {
        Err("no video element outside a browser".into())
    }
    pub fn detach_pgs(&self) {}
}

#[cfg(target_arch = "wasm32")]
fn js_message(v: wasm_bindgen::JsValue) -> String {
    use wasm_bindgen::JsCast;
    v.dyn_ref::<js_sys::Error>()
        .map(|e| String::from(e.message()))
        .or_else(|| v.as_string())
        .unwrap_or_else(|| "playback failed".into())
}

#[cfg(target_arch = "wasm32")]
mod web {
    use wasm_bindgen::prelude::*;

    // Kept small and dependency-free. Library modules are imported lazily so
    // nothing loads until someone presses play.
    #[wasm_bindgen(inline_js = r#"
let HlsClass = null;
let PgsClass = null;

function fail(video, message) {
  video.setAttribute('data-lm-error', message);
  video.dispatchEvent(new Event('error'));
}

export function lm_detach(video) {
  if (video.__lmHls) { video.__lmHls.destroy(); video.__lmHls = null; }
  video.removeAttribute('data-lm-error');
  if (video.getAttribute('src')) { video.removeAttribute('src'); video.load(); }
}

// When Jellyfin copies an HDR or Dolby Vision picture as it is, its playlist
// also offers the same video converted to SDR H.264, marked with
// AllowVideoStreamCopy=false (DynamicHlsHelper, "SDR ... for backward
// compatibility"). Both claim the same bitrate, so hls.js took whichever came
// first: the converted one, which costs the server a full conversion and the
// viewer the HDR. hls.js has already dropped streams this browser can't decode,
// so when the original is still listed, the converted ones go.
export function lm_keep_original(hls) {
  const converted = (l) => /[?&]allowvideostreamcopy=false/i.test(l.uri || '');
  if (!hls.levels.some((l) => !converted(l))) return;
  for (let i = hls.levels.length - 1; i >= 0; i--) {
    if (converted(hls.levels[i])) hls.removeLevel(i);
  }
}

export async function lm_attach(video, url, isHls, hlsModule, hlsWorker, start) {
  lm_detach(video);
  // Prefer hls.js wherever Media Source Extensions exist: browsers' own HLS
  // players (Chrome's included) stall silently on some streams Jellyfin
  // sends, such as HEVC Dolby Vision in fMP4. Native HLS is the fallback for
  // browsers without MSE (older iPhones).
  const native = video.canPlayType('application/vnd.apple.mpegurl') !== '';
  const hasMse = !!(window.MediaSource || window.ManagedMediaSource);
  if (isHls && (hasMse || !native)) {
    if (!HlsClass) HlsClass = (await import(hlsModule)).default;
    if (!HlsClass.isSupported()) throw new Error('This browser cannot play converted streams.');
    const hls = new HlsClass({
      workerPath: hlsWorker,
      enableWorker: true,
      startPosition: start > 0 ? start : -1,
      maxBufferLength: 30,
      backBufferLength: 30,
      // Jellyfin holds each segment request open until ffmpeg has made that
      // segment, so the first ones after a resume or seek into a converted
      // stream can take well over hls.js's default 10 s to start arriving
      // (seen on a 4K HDR film resumed at 57 min). Wait longer before
      // calling it a failure.
      manifestLoadPolicy: { default: {
        maxTimeToFirstByteMs: 30000, maxLoadTimeMs: 60000,
        timeoutRetry: { maxNumRetry: 2, retryDelayMs: 0, maxRetryDelayMs: 0 },
        errorRetry: { maxNumRetry: 2, retryDelayMs: 1000, maxRetryDelayMs: 4000 },
      } },
      fragLoadPolicy: { default: {
        maxTimeToFirstByteMs: 45000, maxLoadTimeMs: 120000,
        timeoutRetry: { maxNumRetry: 4, retryDelayMs: 0, maxRetryDelayMs: 0 },
        errorRetry: { maxNumRetry: 6, retryDelayMs: 1000, maxRetryDelayMs: 8000 },
      } },
    });
    video.__lmHls = hls;
    let recovered = false;
    await new Promise((resolve, reject) => {
      let ready = false;
      hls.on(HlsClass.Events.MANIFEST_PARSED, () => { lm_keep_original(hls); ready = true; resolve(); });
      hls.on(HlsClass.Events.ERROR, (_e, data) => {
        if (!data.fatal) return;
        // One media-error recovery attempt, as hls.js recommends, then give up.
        if (data.type === HlsClass.ErrorTypes.MEDIA_ERROR && !recovered) {
          recovered = true;
          hls.recoverMediaError();
          return;
        }
        const message = data.details || 'stream error';
        if (ready) fail(video, message); else reject(new Error(message));
      });
      hls.loadSource(url);
      hls.attachMedia(video);
    });
    return;
  }
  await new Promise((resolve, reject) => {
    const done = () => { cleanup(); if (start > 0) video.currentTime = start; resolve(); };
    const bad = () => { cleanup(); reject(new Error(video.error ? 'media error ' + video.error.code : 'media error')); };
    const cleanup = () => {
      video.removeEventListener('loadedmetadata', done);
      video.removeEventListener('error', bad);
    };
    video.addEventListener('loadedmetadata', done);
    video.addEventListener('error', bad);
    video.src = url;
  });
}

// Picture subtitles: at most one renderer per video, owned here on the element
// rather than by the caller. libpgs draws while the file is still arriving, and
// the server can take over a minute to pull a track out of a large file, so
// "loaded" is far too late to learn there's something to remove: turning
// subtitles off during that time used to leave them on screen. Each clear
// starts a new turn, so a load that was overtaken never attaches.
export function lm_pgs_clear(video) {
  video.__lmPgsTurn = (video.__lmPgsTurn || 0) + 1;
  const r = video.__lmPgs;
  video.__lmPgs = null;
  if (r) r.dispose();
}

export async function lm_pgs(video, url, pgsModule, pgsWorker) {
  lm_pgs_clear(video);
  const turn = video.__lmPgsTurn;
  if (!PgsClass) PgsClass = (await import(pgsModule)).PgsRenderer;
  if (video.__lmPgsTurn !== turn) return;
  const r = new PgsClass({ workerUrl: pgsWorker, video, subUrl: url });
  video.__lmPgs = r;
  await r.ready;
}

// mode 0 = toggle, 1 = enter, 2 = leave. Safari before 16.4 (and iPadOS)
// only has the webkit-prefixed calls; iPhone Safari has no element full
// screen at all, only the video's own (webkitEnterFullscreen).
export function lm_fullscreen(video, mode) {
  const d = document;
  const current = d.fullscreenElement || d.webkitFullscreenElement;
  if (mode === 2 || (mode === 0 && current)) {
    if (!current) return;
    try {
      if (d.exitFullscreen) d.exitFullscreen().catch(() => {});
      else if (d.webkitExitFullscreen) d.webkitExitFullscreen();
    } catch (e) {}
    return;
  }
  if (current) return;
  const box = video.parentElement;
  try {
    if (box && box.requestFullscreen) { box.requestFullscreen().catch(() => {}); return; }
    if (box && box.webkitRequestFullscreen) { box.webkitRequestFullscreen(); return; }
    if (mode === 0 && video.webkitEnterFullscreen) video.webkitEnterFullscreen();
  } catch (e) {}
}

// Picture-in-picture (Chrome, Edge, Safari; Firefox has its own button and no
// API). lm_pip_supported: the API exists, it's allowed, and this video isn't
// opted out. lm_pip: toggles; the promise is swallowed because a refusal
// (no user gesture, metadata not loaded) just means nothing happens.
export function lm_pip_supported(video) {
  return !!(document.pictureInPictureEnabled && video.requestPictureInPicture && !video.disablePictureInPicture);
}
export function lm_pip(video) {
  try {
    if (document.pictureInPictureElement === video) {
      document.exitPictureInPicture().catch(() => {});
    } else if (video.requestPictureInPicture) {
      video.requestPictureInPicture().catch(() => {});
    }
  } catch (e) {}
}
export function lm_pip_active(video) {
  return document.pictureInPictureElement === video;
}

"#)]
    extern "C" {
        pub fn lm_attach(
            video: &web_sys::HtmlVideoElement,
            url: &str,
            is_hls: bool,
            hls_module: &str,
            hls_worker: &str,
            start: f64,
        ) -> js_sys::Promise;
        pub fn lm_detach(video: &web_sys::HtmlVideoElement);
        pub fn lm_fullscreen(video: &web_sys::HtmlVideoElement, mode: u8);
        pub fn lm_pip_supported(video: &web_sys::HtmlVideoElement) -> bool;
        pub fn lm_pip(video: &web_sys::HtmlVideoElement);
        pub fn lm_pip_active(video: &web_sys::HtmlVideoElement) -> bool;
        pub fn lm_pgs(
            video: &web_sys::HtmlVideoElement,
            url: &str,
            pgs_module: &str,
            pgs_worker: &str,
        ) -> js_sys::Promise;
        pub fn lm_pgs_clear(video: &web_sys::HtmlVideoElement);
    }
}
