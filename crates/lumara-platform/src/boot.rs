//! The start-up splash drawn by the HTML shell.
//!
//! `index.html` (web) and `tv/index.html` (TV packages) both contain a
//! `<div id="lm-boot">` showing the full Lumara logo. It is plain HTML, so it
//! is on screen while the WebAssembly module is still downloading, which is
//! the slow part of opening Lumara Web from a server for the first time. The
//! app keeps it up while it signs back in to the saved server and then calls
//! [`dismiss_splash`] to fade it out.
//!
//! The element lives outside the Dioxus root on purpose: Dioxus never renders
//! or diffs it, so the splash can't flicker when the first screen mounts.

/// Id of the splash element in both HTML shells.
pub const SPLASH_ID: &str = "lm-boot";

/// How long the fade-out takes. Must match the `transition` on `#lm-boot` in
/// both HTML shells; the element is removed once it has finished.
pub const FADE_MS: i32 = 320;

/// Fades the start-up splash out and removes it. Safe to call more than once
/// and when there is no splash (native shells, tests).
pub fn dismiss_splash() {
    #[cfg(target_arch = "wasm32")]
    {
        use wasm_bindgen::JsCast;
        use wasm_bindgen::closure::Closure;

        let Some(window) = web_sys::window() else {
            return;
        };
        let Some(el) = window
            .document()
            .and_then(|d| d.get_element_by_id(SPLASH_ID))
        else {
            return;
        };
        // Already fading: a second call must not schedule a second removal.
        if el.class_list().contains("lm-boot-out") {
            return;
        }
        let _ = el.class_list().add_1("lm-boot-out");
        let remove = Closure::once_into_js(move || el.remove());
        let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(
            remove.unchecked_ref(),
            FADE_MS + 40,
        );
    }
}
