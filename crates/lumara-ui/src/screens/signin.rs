//! Sign in to the server chosen on the Connect screen.
//!
//! Two ways, side by side:
//! - **Quick Connect** (the default on TVs): Lumara shows a six-digit code;
//!   approve it from the Jellyfin app or website on a phone or computer. No
//!   typing a password with a remote.
//! - **Password**: user name and password. The password goes to the server
//!   once and is never stored; only the returned access token is kept, in the
//!   encrypted vault.
//!
//! With the Companion plugin, the admin's branding (logo, name, a short
//! message) and any maintenance notice show at the top. If the server lists
//! users on its sign-in screen, their tiles (with profile pictures) sit above
//! the name field: choosing one fills in the name, or signs straight in for
//! accounts without a password, like the standard Jellyfin sign-in page.

use std::time::Duration;

use dioxus::prelude::*;
use lumara_core::model::QuickConnectCode;
use lumara_core::server::MediaServer;

use crate::app::{Route, use_initial_focus};
use crate::components::Button;
use crate::focus::{Focusable, TextField, use_focus};
use crate::i18n::t;
use crate::screens::connect::StandardAppButton;
use crate::session::use_connection;
use crate::state::use_app;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Method {
    QuickConnect,
    Password,
}

/// The sign-in screen.
#[component]
pub fn SignIn() -> Element {
    let conn = use_connection();
    let app = use_app();
    // "Keep me signed in on this device" (plain-http pages only). Shared with
    // both sign-in panels, which read it when the server says yes.
    use_remember_choice();
    let Some(pending) = conn.pending.read().clone() else {
        // Arrived here without choosing a server (e.g. Back then Forward).
        return rsx! { Connect404 {} };
    };
    let tv = app.platform().is_tv();
    let hosted = use_hook(lumara_platform::hosted::hosted_server);
    let mut method = use_signal(move || {
        if tv {
            Method::QuickConnect
        } else {
            Method::Password
        }
    });
    use_initial_focus(if tv {
        "signin-method-qc"
    } else {
        "signin-user"
    });
    // Branding and maintenance notice from the plugin (public, before sign-in).
    let status = use_resource(move || async move {
        let client = conn.pending_client().ok()?;
        let info = client.companion_info().await.ok().flatten()?;
        use lumara_core::companion::BrandImage;
        let logo = client.branding_image_url(BrandImage::Logo, info.branding.logo_version);
        let banner = client.branding_image_url(BrandImage::Banner, info.branding.banner_version);
        Some((info, logo, banner))
    });
    let (branding, logo, banner, notice) = match status.read().clone().flatten() {
        Some((info, logo, banner)) => {
            let mins = info
                .maintenance
                .starts_utc
                .as_deref()
                .and_then(crate::time::minutes_until);
            let notice = crate::notice::banner_text(&info.maintenance, mins);
            (Some(info.branding), logo, banner, notice)
        }
        None => (None, None, None, None),
    };
    let server_name = branding
        .as_ref()
        .map(|b| b.name.clone())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| pending.info.name.clone());
    let welcome = branding
        .as_ref()
        .map(|b| b.message.clone())
        .filter(|m| !m.is_empty());

    rsx! {
        // The admin's banner sits behind the form, dimmed so the form stays readable.
        if let Some(src) = banner {
            div { class: "lm-signin-banner", "aria-hidden": "true",
                img { src: "{src}", alt: "", draggable: "false" }
            }
        }
        div { class: "lm-form lm-glass",
            if let Some(src) = logo {
                img { class: "lm-server-logo", src: "{src}", alt: t("signin.server_logo").replace("{name}", &server_name) }
            }
            p { class: "lm-form-kicker", "{server_name} · Jellyfin {pending.info.version}" }
            h1 { "{t(\"signin.title\")}" }
            if let Some(w) = welcome { p { class: "lm-form-intro", "{w}" } }
            if let Some(n) = notice { p { class: "lm-notice lm-notice-inline", role: "status", "{n}" } }
            div { class: "lm-segmented", role: "tablist",
                Button {
                    id: "signin-method-qc",
                    label: t("signin.quick_connect").to_string(),
                    primary: method() == Method::QuickConnect,
                    onactivate: move |_| method.set(Method::QuickConnect),
                }
                Button {
                    id: "signin-method-pw",
                    label: t("signin.password_method").to_string(),
                    primary: method() == Method::Password,
                    onactivate: move |_| method.set(Method::Password),
                }
            }
            match method() {
                Method::QuickConnect => rsx! { QuickConnectPanel {} },
                Method::Password => rsx! { PasswordPanel {} },
            }
            RememberSwitch {}
            if let Some(server) = hosted {
                p { class: "lm-form-footnote",
                    StandardAppButton { server, quiet: true }
                }
            }
        }
    }
}

/// The sign-in screen's "Keep me signed in" choice, shared with its panels.
#[derive(Clone, Copy)]
struct RememberChoice(Signal<bool>);

/// Provides the "Keep me signed in" choice to the sign-in panels below
/// (the sign-in screen and the "sign in again" sheet).
pub(crate) fn use_remember_choice() {
    use_context_provider(|| RememberChoice(Signal::new(false)));
}

/// "Keep me signed in on this device" on plain-http pages, or the note that
/// this device forgets sign-ins, under the sign-in panels.
#[component]
pub(crate) fn RememberSwitch() -> Element {
    let conn = use_connection();
    let Some(RememberChoice(mut remember)) = try_use_context::<RememberChoice>() else {
        return rsx! {};
    };
    rsx! {
        if conn.can_remember_unencrypted() {
            Focusable { id: "signin-remember", class: "lm-setting lm-signin-remember", role: "switch", current: remember(),
                label: t("signin.remember").to_string(),
                onactivate: move |_| { let now = !*remember.peek(); remember.set(now); },
                div { class: "lm-setting-line",
                    span { class: "lm-setting-label", "{t(\"signin.remember\")}" }
                    span { class: "lm-switch", "data-on": if remember() { "true" } else { "false" }, "aria-hidden": "true" }
                }
                div { class: "lm-setting-help", "{t(\"signin.remember_help\")}" }
            }
        } else if !conn.vault_is_persistent() {
            p { class: "lm-field-hint", "{t(\"signin.not_persistent\")}" }
        }
    }
}

impl RememberChoice {
    /// The choice at the moment the server accepts the sign-in.
    fn get(this: Option<Self>) -> bool {
        this.is_some_and(|r| *r.0.peek())
    }
}

/// Shown if the sign-in route is opened with no server chosen.
#[component]
fn Connect404() -> Element {
    let nav = navigator();
    rsx! {
        div { class: "lm-form lm-glass",
            p { "{t(\"signin.no_server\")}" }
            Button { id: "signin-back", label: t("connect.title").to_string(), primary: true,
                onactivate: move |_| { nav.replace(Route::Connect {}); } }
        }
    }
}

/// User name and password. In the "sign in again" sheet the name is filled
/// in, the user tiles are left out, and success stays on the current screen.
#[component]
pub(crate) fn PasswordPanel() -> Element {
    let mut conn = use_connection();
    let nav = navigator();
    let again = use_hook(try_consume_context::<crate::fault::screens::SignInAgainFor>);
    let stay = again.is_some();
    let mut user = use_signal(move || again.map(|a| a.0).unwrap_or_default());
    let mut password = use_signal(String::new);
    let mut error = use_signal(|| None::<String>);
    let mut busy = use_signal(|| false);
    let remember_ctx = use_hook(try_consume_context::<RememberChoice>);

    let mut submit = move || {
        if busy() || user().trim().is_empty() {
            return;
        }
        busy.set(true);
        error.set(None);
        let (u, p) = (user(), password());
        let remember = RememberChoice::get(remember_ctx);
        spawn(async move {
            let result = async {
                let client = conn.pending_client()?;
                let session = client.sign_in(&u, &p).await?;
                conn.complete_sign_in(session, remember).await
            }
            .await;
            match result {
                Ok(()) if stay => {}
                Ok(()) => {
                    nav.replace(Route::Home {});
                }
                Err(e) => error.set(Some(crate::fault::error_text(&e))),
            }
            // Never keep the password around longer than the request.
            password.set(String::new());
            busy.set(false);
        });
    };

    // Users the server shows on its sign-in screen, with their pictures.
    let focus = use_focus();
    let people = use_resource(move || async move {
        if stay {
            return None;
        }
        let client = conn.pending_client().ok()?;
        let list = client.public_users().await.ok()?;
        Some(
            list.into_iter()
                .map(|u| {
                    let img = client.user_image_url(&u, 160);
                    (u, img)
                })
                .collect::<Vec<_>>(),
        )
    });
    let people = people.read().clone().flatten().unwrap_or_default();

    rsx! {
        if !people.is_empty() {
            div { class: "lm-user-tiles", role: "list", "aria-label": "{t(\"signin.users\")}",
                for (u, img) in people {
                    {
                        let (name, needs_pw) = (u.name.clone(), u.has_password);
                        let f = focus.clone();
                        let initial = u.name.chars().next().unwrap_or('?').to_uppercase().to_string();
                        rsx! {
                            Focusable { key: "{u.id}", id: format!("signin-user-{}", u.id), group: "signin-users".to_string(),
                                class: "lm-user-tile", role: "listitem", current: user() == u.name, label: u.name.clone(),
                                onactivate: move |_| {
                                    user.set(name.clone());
                                    if needs_pw {
                                        let f = f.clone();
                                        spawn(async move {
                                            crate::time::sleep(Duration::from_millis(32)).await;
                                            f.focus("signin-password");
                                        });
                                    } else {
                                        // No password on this account: sign straight in.
                                        password.set(String::new());
                                        submit();
                                    }
                                },
                                match img {
                                    Some(src) => rsx! { img { class: "lm-user-avatar", src: "{src}", alt: "" } },
                                    None => rsx! { span { class: "lm-user-avatar lm-user-initial", "aria-hidden": "true", "{initial}" } },
                                }
                                span { class: "lm-user-name lm-ellipsis", "{u.name}" }
                            }
                        }
                    }
                }
            }
        }
        TextField { id: "signin-user", label: t("signin.user").to_string(), value: user(), autocomplete: "username".to_string(),
            oninput: move |v| user.set(v), onsubmit: move |_| submit() }
        TextField { id: "signin-password", label: t("signin.password").to_string(), value: password(), kind: "password".to_string(),
            autocomplete: "current-password".to_string(), oninput: move |v| password.set(v), onsubmit: move |_| submit() }
        if let Some(e) = error() {
            p { class: "lm-form-error", role: "alert", "{e}" }
        }
        div { class: "lm-form-actions",
            Button { id: "signin-submit", primary: true,
                label: if busy() { t("signin.signing_in").to_string() } else { t("signin.submit").to_string() },
                onactivate: move |_| submit() }
        }
    }
}

/// A Quick Connect code to approve from another device, polled until it is.
#[component]
pub(crate) fn QuickConnectPanel() -> Element {
    let mut conn = use_connection();
    let nav = navigator();
    let stay = use_hook(try_consume_context::<crate::fault::screens::SignInAgainFor>).is_some();
    let mut code = use_signal(|| None::<QuickConnectCode>);
    let mut error = use_signal(|| None::<String>);
    let remember = use_hook(try_consume_context::<RememberChoice>);

    // Start a code when the panel opens, then poll every 3 seconds until it's
    // approved. Leaving the screen drops the task and stops polling.
    use_future(move || async move {
        let client = match conn.pending_client() {
            Ok(c) => c,
            Err(e) => {
                error.set(Some(crate::fault::error_text(&e)));
                return;
            }
        };
        let started = match client.quick_connect_start().await {
            Ok(c) => c,
            Err(e) => {
                error.set(Some(crate::fault::error_text(&e)));
                return;
            }
        };
        code.set(Some(started.clone()));
        loop {
            crate::time::sleep(Duration::from_secs(3)).await;
            match client.quick_connect_poll(&started).await {
                Ok(Some(session)) => {
                    match conn
                        .complete_sign_in(session, RememberChoice::get(remember))
                        .await
                    {
                        Ok(()) if stay => {}
                        Ok(()) => {
                            nav.replace(Route::Home {});
                        }
                        Err(e) => error.set(Some(crate::fault::error_text(&e))),
                    }
                    return;
                }
                Ok(None) => {}
                Err(e) => {
                    error.set(Some(crate::fault::error_text(&e)));
                    return;
                }
            }
        }
    });

    rsx! {
        p { class: "lm-form-intro", "{t(\"signin.qc_body\")}" }
        div { class: "lm-qc-code", "aria-live": "polite",
            match code() {
                Some(c) => rsx! { span { "{c.code}" } },
                None => rsx! { span { class: "lm-qc-waiting", "······" } },
            }
        }
        if let Some(e) = error() {
            p { class: "lm-form-error", role: "alert", "{e}" }
        } else if code().is_some() {
            p { class: "lm-field-hint", "{t(\"signin.qc_waiting\")}" }
        }
    }
}
