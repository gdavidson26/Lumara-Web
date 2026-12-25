//! Shared building blocks. Screens compose these instead of styling their own
//! cards or rows (CLAUDE.md §12: one component library, used everywhere).

use std::rc::Rc;

use dioxus::html::ScrollBehavior;
use dioxus::html::geometry::PixelsVector2D;
use dioxus::prelude::*;

use crate::focus::Focusable;
use crate::i18n::t;
use crate::icons::{Icon, IconView};

/// Card shape, from the `home.card_style` setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardStyle {
    /// 2:3 poster.
    Poster,
    /// 16:9 still.
    Landscape,
    /// Small 2:3 poster.
    Compact,
}

impl CardStyle {
    /// Parses the setting's option id.
    pub fn from_id(id: &str) -> Self {
        match id {
            "landscape" => CardStyle::Landscape,
            "compact" => CardStyle::Compact,
            _ => CardStyle::Poster,
        }
    }

    fn class(self) -> &'static str {
        match self {
            CardStyle::Poster => "",
            CardStyle::Landscape => "lm-card-landscape",
            CardStyle::Compact => "lm-card-compact",
        }
    }
}

/// A horizontally scrolling row of cards with a title. `id` doubles as the
/// focus group, which enables "remember position in rows".
///
/// With a mouse, arrows appear at the row's ends while it's hovered (only on
/// a side with more to show) and scroll it by most of its width: a mouse
/// wheel only scrolls rows sideways with Shift held, which nobody knows.
#[component]
pub fn Row(id: String, title: String, children: Element) -> Element {
    let pointer = crate::state::use_app().form() == crate::form::FormFactor::Desktop;
    crate::focus::use_focus_line(&id);
    let mut track = use_signal(|| None::<Rc<MountedData>>);
    // Whether there is more to scroll to on the left and on the right.
    let mut more = use_signal(|| (false, false));
    let measure = move || {
        spawn(async move {
            let Some(m) = track.peek().clone() else {
                return;
            };
            let (Ok(off), Ok(size), Ok(rect)) = (
                m.get_scroll_offset().await,
                m.get_scroll_size().await,
                m.get_client_rect().await,
            ) else {
                return;
            };
            let next = (off.x > 4.0, off.x + rect.size.width < size.width - 4.0);
            if *more.peek() != next {
                more.set(next);
            }
        });
    };
    let page = move |dir: f64| {
        spawn(async move {
            let Some(m) = track.peek().clone() else {
                return;
            };
            let (Ok(off), Ok(rect)) = (m.get_scroll_offset().await, m.get_client_rect().await)
            else {
                return;
            };
            let x = (off.x + dir * rect.size.width * 0.8).max(0.0);
            let _ = m
                .scroll(PixelsVector2D::new(x, 0.0), ScrollBehavior::Smooth)
                .await;
        });
    };
    let (left, right) = more();
    rsx! {
        section { class: "lm-row", "aria-label": "{title}",
            onmouseenter: move |_| measure(),
            h2 { class: "lm-row-title", "{title}" }
            div { class: "lm-row-body",
                div { class: "lm-row-track", role: "list",
                    onmounted: move |e: MountedEvent| { track.set(Some(e.data())); measure(); },
                    onscroll: move |_| measure(),
                    {children}
                }
                if pointer && left {
                    button { class: "lm-row-arrow lm-row-arrow-left", r#type: "button", tabindex: "-1",
                        "aria-label": "{t(\"row.scroll_left\")}",
                        onclick: move |_| page(-1.0),
                        IconView { icon: Icon::Back }
                    }
                }
                if pointer && right {
                    button { class: "lm-row-arrow lm-row-arrow-right", r#type: "button", tabindex: "-1",
                        "aria-label": "{t(\"row.scroll_right\")}",
                        onclick: move |_| page(1.0),
                        IconView { icon: Icon::ChevronRight }
                    }
                }
            }
        }
    }
}

/// A loading/placeholder card. Real media cards (artwork, title, progress)
/// arrive with the Jellyfin adapter in Phase 2 and reuse the same shell.
#[component]
pub fn PlaceholderCard(id: String, group: String, style: CardStyle) -> Element {
    rsx! {
        Focusable {
            id: "{id}",
            group: group,
            class: "lm-card {style.class()}",
            role: "listitem",
            label: t("home.row.placeholder").to_string(),
            div { class: "lm-card-art lm-skeleton" }
            div { class: "lm-card-label lm-skeleton" }
        }
    }
}

/// A pill button. `primary` uses the accent fill; `disabled` keeps it
/// focusable (so it can explain itself) but marks it `aria-disabled`.
#[component]
pub fn Button(
    id: String,
    label: String,
    #[props(default)] primary: bool,
    #[props(default)] disabled: bool,
    /// Destructive action (delete): drawn in red.
    #[props(default)]
    danger: bool,
    /// Focus group; required inside a [`Dialog`] (its scope) so arrow keys reach it.
    #[props(default)]
    group: Option<String>,
    /// An icon before the label (toolbar buttons such as Sort and Filters).
    #[props(default)]
    icon: Option<Icon>,
    /// What screen readers say instead of `label`, when the visible word
    /// alone is ambiguous in a list ("Forget" → "Forget Dune").
    #[props(default)]
    aria_label: Option<String>,
    #[props(default)] onactivate: Option<EventHandler<()>>,
) -> Element {
    // Disabled buttons stay focusable (so the remote doesn't skip over them
    // and lose its place) but look dimmed and do nothing when pressed.
    let mut class = String::from("lm-button");
    if primary {
        class.push_str(" lm-button-primary");
    }
    if danger {
        class.push_str(" lm-button-danger");
    }
    if disabled {
        class.push_str(" lm-button-disabled");
    }
    let spoken = aria_label.unwrap_or_else(|| label.clone());
    let label_text = if disabled {
        format!("{spoken} ({})", crate::i18n::t("common.unavailable"))
    } else {
        spoken
    };
    rsx! {
        Focusable {
            id: "{id}",
            group,
            class: "{class}",
            label: label_text,
            onactivate: move |_| {
                if disabled {
                    return;
                }
                if let Some(h) = &onactivate {
                    h.call(());
                }
            },
            if let Some(icon) = icon { IconView { icon } }
            span { "{label}" }
        }
    }
}

/// A modal dialog: a glass panel over a dim scrim, used for item actions,
/// pickers and confirmations.
///
/// While it's open, arrow keys stay inside it (every focusable inside uses a
/// focus group equal to `scope` or starting with `"{scope}-"`), Back or Esc
/// closes it, as does a click or tap on the scrim, and focus returns to
/// whatever opened it. `initial` is the element to focus first. A dialog
/// with several steps passes `onback`, so the Back key steps back a level
/// while the scrim and the close button still close it outright.
#[component]
pub fn Dialog(
    scope: String,
    title: String,
    onclose: EventHandler<()>,
    #[props(default)] onback: Option<EventHandler<()>>,
    #[props(default)] initial: Option<String>,
    #[props(default)] wide: bool,
    children: Element,
) -> Element {
    let focus = crate::focus::use_focus();
    let (open_focus, open_scope) = (focus.clone(), scope.clone());
    use_hook(move || {
        open_focus.push_modal(&open_scope);
        let f = open_focus.clone();
        spawn(async move {
            // The dialog's elements register over the next few frames; keep
            // trying the intended one briefly before falling back to any.
            for _ in 0..12 {
                crate::time::sleep(std::time::Duration::from_millis(25)).await;
                if initial.as_deref().is_some_and(|i| f.focus(i)) {
                    return;
                }
                if initial.is_none() {
                    break;
                }
            }
            f.focus_first_in_group(&open_scope);
        });
    });
    let (close_focus, close_scope) = (focus.clone(), scope.clone());
    use_drop(move || close_focus.pop_modal(&close_scope));
    let class = if wide {
        "lm-dialog lm-dialog-wide lm-glass"
    } else {
        "lm-dialog lm-glass"
    };
    rsx! {
        div { class: "lm-dialog-layer",
            onkeydown: move |evt: KeyboardEvent| {
                let key = evt.key().to_string();
                // Backspace deletes text inside fields rather than closing.
                if key == "Backspace" && focus.current_is_text_input() {
                    return;
                }
                if crate::focus::keys::map(&key, crate::app::key_code(&evt))
                    == Some(crate::focus::keys::RemoteKey::Back)
                {
                    evt.prevent_default();
                    evt.stop_propagation();
                    match onback {
                        Some(back) => back.call(()),
                        None => onclose.call(()),
                    }
                }
            },
            div { class: "lm-dialog-scrim", onclick: move |_| onclose.call(()) }
            div { class: "{class}", role: "dialog", "aria-modal": "true", "aria-label": "{title}",
                div { class: "lm-dialog-head",
                    h2 { class: "lm-dialog-title", "{title}" }
                    Focusable { id: format!("{scope}-close"), group: format!("{scope}-head"), class: "lm-chip-remove",
                        label: t("dialog.close").to_string(), onactivate: move |_| onclose.call(()),
                        IconView { icon: Icon::Close }
                    }
                }
                {children}
            }
        }
    }
}

/// A yes/no confirmation: a sentence explaining what happens and two buttons,
/// with Cancel focused first so a stray OK never confirms something
/// destructive. `busy` dims both buttons while the action runs.
///
/// The work behind `onconfirm` should run in the calling screen's scope (an
/// effect watching a signal), not in a task spawned from the dialog, which
/// would end when the dialog closes (CLAUDE.md §15i).
#[component]
pub fn ConfirmDialog(
    scope: String,
    title: String,
    body: String,
    action: String,
    #[props(default)] danger: bool,
    #[props(default)] busy: bool,
    onconfirm: EventHandler<()>,
    onclose: EventHandler<()>,
) -> Element {
    let cancel = format!("{scope}-cancel");
    rsx! {
        Dialog { scope: scope.clone(), title, initial: cancel.clone(), onclose: move |_| onclose.call(()),
            p { class: "lm-dialog-text", "{body}" }
            div { class: "lm-form-actions",
                Button { id: format!("{scope}-go"), group: scope.clone(), danger, primary: !danger, disabled: busy,
                    label: action, onactivate: move |_| onconfirm.call(()) }
                Button { id: cancel, group: scope.clone(), disabled: busy,
                    label: t("reviews.cancel").to_string(), onactivate: move |_| onclose.call(()) }
            }
        }
    }
}

/// One row in a dialog's list of actions: an icon (optional, for plain lists
/// of values) and a label, optionally marked as current (a tick) or
/// dangerous (delete).
#[component]
pub fn DialogAction(
    id: String,
    group: String,
    #[props(default)] icon: Option<Icon>,
    label: String,
    #[props(default)] detail: Option<String>,
    #[props(default)] checked: bool,
    #[props(default)] danger: bool,
    onactivate: EventHandler<()>,
) -> Element {
    let class = if danger {
        "lm-dialog-action lm-dialog-danger"
    } else {
        "lm-dialog-action"
    };
    rsx! {
        Focusable { id, group, class: "{class}", label: label.clone(), current: checked, role: "menuitem",
            onactivate: move |_| onactivate.call(()),
            if let Some(icon) = icon { span { class: "lm-dialog-action-icon", IconView { icon } } }
            span { class: "lm-dialog-action-text",
                span { class: "lm-dialog-action-label", "{label}" }
                if let Some(d) = detail { span { class: "lm-dialog-action-detail", "{d}" } }
            }
            if checked { span { class: "lm-dialog-action-check", IconView { icon: Icon::Check } } }
        }
    }
}

/// A compact on/off chip for toolbars ("Wrap lines"): a small switch and a
/// label. Use the full settings row (`lm-setting` + `lm-switch`) for options
/// that need help text.
#[component]
pub fn ToggleChip(
    id: String,
    label: String,
    on: bool,
    #[props(default)] group: Option<String>,
    onchange: EventHandler<bool>,
) -> Element {
    rsx! {
        // A toggle button (aria-pressed) rather than role=switch: Focusable
        // can't set aria-checked, and screen readers read both the same way.
        Focusable { id, group, class: "lm-chip-toggle lm-toggle-chip", pressed: on,
            label: label.clone(), onactivate: move |_| onchange.call(!on),
            span { class: "lm-switch lm-switch-small", "data-on": if on { "true" } else { "false" }, "aria-hidden": "true" }
            span { "{label}" }
        }
    }
}

/// A round, icon-only button (favorite, more actions). `label` is what
/// screen readers say and what shows as a tooltip; `pressed` marks a toggle
/// that's on (a favorite), drawn in the accent colour.
#[component]
pub fn IconButton(
    id: String,
    icon: Icon,
    label: String,
    #[props(default)] pressed: bool,
    #[props(default)] group: Option<String>,
    onactivate: EventHandler<()>,
) -> Element {
    let class = if pressed {
        "lm-button lm-button-icon lm-button-pressed"
    } else {
        "lm-button lm-button-icon"
    };
    rsx! {
        Focusable { id, group, class: "{class}", label: label.clone(), current: pressed, tooltip: label.clone(),
            onactivate: move |_| onactivate.call(()),
            IconView { icon }
        }
    }
}
