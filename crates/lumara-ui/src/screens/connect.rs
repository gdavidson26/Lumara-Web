//! Add a server: type its address, check it, continue to sign-in.
//!
//! TVs can't discover servers automatically (web apps can't use UDP), so the
//! address is typed once. The hint text shows the two common forms.
//!
//! In hosted mode (Lumara Web served by the Companion plugin) the server is
//! the one that served the page, so this screen connects by itself and only
//! shows up if that fails. The browser's content policy only allows that one
//! server anyway.

use dioxus::prelude::*;
use lumara_platform::hosted::{self, HostedServer};

use crate::app::{Route, use_initial_focus};
use crate::components::Button;
use crate::focus::{Focusable, TextField};
use crate::i18n::t;
use crate::session::use_connection;

/// The "Connect a server" screen.
#[component]
pub fn Connect() -> Element {
    let mut conn = use_connection();
    let nav = navigator();
    let mut address = use_signal(String::new);
    let mut error = use_signal(|| None::<String>);
    let mut busy = use_signal(|| false);
    // A signal (not a plain value) so the submit closure below stays Copy.
    let hosted = use_signal(hosted::hosted_server);
    use_initial_focus(if hosted.peek().is_some() {
        "connect-retry"
    } else {
        "connect-address"
    });

    let mut submit = move || {
        if busy() {
            return;
        }
        let typed = match &*hosted.peek() {
            Some(h) => h.address.clone(),
            None => address(),
        };
        busy.set(true);
        error.set(None);
        spawn(async move {
            match conn.check_server(&typed).await {
                Ok(_) => {
                    nav.push(Route::SignIn {});
                }
                Err(e) => error.set(Some(crate::fault::error_text(&e))),
            }
            busy.set(false);
        });
    };

    // Hosted: connect straight away, once. Retry is a button, never a loop.
    use_hook(move || {
        if hosted.peek().is_some() {
            submit();
        }
    });

    if let Some(server) = hosted() {
        return rsx! {
            div { class: "lm-form lm-glass",
                h1 { "{t(\"connect.hosted_title\")}" }
                match error() {
                    None => rsx! { p { class: "lm-form-intro", "aria-live": "polite", "{t(\"connect.checking\")}" } },
                    Some(e) => rsx! { p { class: "lm-form-error", role: "alert", "{e}" } },
                }
                div { class: "lm-form-actions",
                    Button { id: "connect-retry", label: t("connect.retry").to_string(), primary: true,
                        onactivate: move |_| submit() }
                    StandardAppButton { server }
                }
            }
        };
    }

    rsx! {
        div { class: "lm-form lm-glass",
            h1 { "{t(\"connect.title\")}" }
            p { class: "lm-form-intro", "{t(\"connect.body\")}" }
            TextField {
                id: "connect-address",
                label: t("connect.address").to_string(),
                value: address(),
                placeholder: "192.168.1.20:8096".to_string(),
                kind: "url".to_string(),
                oninput: move |v| address.set(v),
                onsubmit: move |_| submit(),
            }
            p { class: "lm-field-hint", "{t(\"connect.hint\")}" }
            if let Some(e) = error() {
                p { class: "lm-form-error", role: "alert", "{e}" }
            }
            div { class: "lm-form-actions",
                Button {
                    id: "connect-continue",
                    label: if busy() { t("connect.checking").to_string() } else { t("connect.continue").to_string() },
                    primary: true,
                    onactivate: move |_| submit(),
                }
            }
        }
    }
}

/// "Use the standard Jellyfin app", shown only in hosted mode. The choice
/// lasts until the browser closes (see [`hosted::open_standard_app`]).
///
/// `quiet` draws it as a small text link: on the sign-in screen it sat next to
/// the sign-in buttons as an equal choice and got clicked by mistake.
#[component]
pub fn StandardAppButton(server: HostedServer, #[props(default)] quiet: bool) -> Element {
    let label = t("hosted.standard_app").to_string();
    if quiet {
        return rsx! {
            Focusable {
                id: "use-standard-app",
                class: "lm-text-link",
                label: label.clone(),
                onactivate: move |_| hosted::open_standard_app(&server, false),
                "{label}"
            }
        };
    }
    rsx! {
        Button {
            id: "use-standard-app",
            label,
            onactivate: move |_| hosted::open_standard_app(&server, false),
        }
    }
}
