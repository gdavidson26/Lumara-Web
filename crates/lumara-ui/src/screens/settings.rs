//! Settings screen, generated from the settings schema.
//!
//! Nothing here knows about individual settings. Each row is rendered from its
//! [`SettingDef`] by kind, which is how every platform gets the same Settings
//! UI while only showing what that device supports (CLAUDE.md §13).
//!
//! Remote controls (TV): Up/Down moves between rows, Left/Right changes the
//! focused value in place, OK toggles or cycles.
//!
//! Pointer devices (desktop and touch) get controls you point at instead
//! (see [`PointerRow`]): short choices as a row of pills, longer ones as a
//! dropdown list, accent colours as clickable swatches, and ranges as a
//! draggable slider. Toggles are the whole row on both.

use dioxus::prelude::*;
use lumara_core::companion::UserList;
use lumara_core::settings::{self, Section, SettingDef, SettingKind, SettingValue, Source};

use crate::app::{Route, use_initial_focus};
use crate::focus::{Focusable, use_focus};
use crate::i18n::{section_label, t};
use crate::screens::settings_list::ListEditor;
use crate::screens::title_lists::TitleList;
use crate::state::use_app;

/// The Settings screen for one section.
#[component]
pub fn Settings(section: String) -> Element {
    let state = use_app();
    let nav = navigator();
    let platform = state.platform();
    let caps = state.caps.read().clone();
    let sections = settings::sections(platform, &caps);
    let current = Section::from_id(&section)
        .filter(|s| sections.contains(s))
        .unwrap_or(Section::Appearance);
    let defs = settings::visible_in(current, platform, &caps);
    // The open section's link, so Back/OK from a deep link lands in context.
    use_initial_focus(format!("section-{}", current.id()));

    rsx! {
        div { class: "lm-settings",
            nav { class: "lm-settings-nav lm-glass", "aria-label": "{t(\"settings.title\")}",
                h2 { "{t(\"settings.title\")}" }
                for s in sections {
                    Focusable {
                        key: "{s.id()}",
                        id: format!("section-{}", s.id()),
                        group: "settings-sections".to_string(),
                        class: "lm-section-link",
                        current: s == current,
                        onactivate: move |_| { nav.replace(Route::Settings { section: s.id().to_string() }); },
                        "{section_label(s.id())}"
                    }
                }
            }
            div { class: "lm-settings-panel lm-glass", role: "region", "aria-label": "{section_label(current.id())}",
                h3 { "{section_label(current.id())}" }
                for def in defs.iter().copied() {
                    if matches!(def.kind, SettingKind::OrderedList(_)) {
                        ListEditor { key: "{def.id}", id: def.id }
                    } else {
                        SettingRow { key: "{def.id}", id: def.id }
                    }
                    // The subtitle look, right under its last setting.
                    if def.id == "playback.subtitle_position" {
                        crate::screens::player::subtitles::SubtitlePreview { key: "{def.id}-preview" }
                    }
                }
                // Companion lists live with the settings they relate to.
                if current == Section::Home { TitleList { list: UserList::Hidden } }
                if current == Section::Playback { TitleList { list: UserList::Spoiler } }
                // What the on-device taste engine has learned, and erasing it.
                if current == Section::Privacy { crate::screens::privacy::SavedSignIns {} crate::screens::household::ShareSwitch {} crate::screens::privacy::TasteProfile {} }
                if current == Section::About {
                    crate::screens::about::About {}
                } else {
                    ResetSection { section: current }
                }
            }
        }
    }
}

/// Text shown next to a value that isn't the plain default.
fn source_label(source: &Source) -> Option<&'static str> {
    match source {
        Source::Default => None,
        Source::PlatformDefault(_) => Some(t("settings.source.platform")),
        Source::Set(_) | Source::Synced => Some(t("settings.source.set")),
        Source::ServerDefault => Some(t("settings.source.server")),
    }
}

/// A setting's value in words, for places that list values rather than edit
/// them (the admin's server defaults).
pub(crate) fn value_text(def: &SettingDef, value: &SettingValue) -> String {
    match (def.kind, value) {
        (SettingKind::Toggle, SettingValue::Bool(b)) => {
            t(if *b { "common.on" } else { "common.off" }).to_string()
        }
        (SettingKind::Choice(opts), SettingValue::Choice(c)) => opts
            .iter()
            .find(|o| o.id == c)
            .map(|o| t(o.label_key).to_string())
            .unwrap_or_default(),
        (SettingKind::Range { unit_key, .. }, SettingValue::Int(i)) => {
            format!("{i}{}", unit_key.map(t).unwrap_or(""))
        }
        (SettingKind::Color(_), SettingValue::Color(c)) => c.to_uppercase(),
        (SettingKind::Key, SettingValue::Key(k)) if k.is_empty() => {
            t("shortcuts.unset").to_string()
        }
        (SettingKind::Key, SettingValue::Key(k)) => settings::keys::display(k),
        (SettingKind::OrderedList(_), SettingValue::List(items)) if def.id == "home.rows" => items
            .iter()
            .map(|r| t(&format!("home.row.{r}")))
            .collect::<Vec<_>>()
            .join(", "),
        (SettingKind::OrderedList(_), SettingValue::List(items)) => items.join(", "),
        _ => String::new(),
    }
}

/// Moves `current` by `delta` within `0..len`, wrapping around.
fn cycle(current: usize, delta: i32, len: usize) -> usize {
    if len == 0 {
        return 0;
    }
    let len_i = len as i64;
    (((current as i64 + delta as i64) % len_i + len_i) % len_i) as usize
}

/// The value a Left/Right press (`delta` = -1 or 1) or OK (`delta` = 1)
/// should produce for this setting, or `None` if the key does nothing.
fn stepped(
    def: &SettingDef,
    value: &SettingValue,
    delta: i32,
    from_ok: bool,
) -> Option<SettingValue> {
    match (def.kind, value) {
        (SettingKind::Toggle, SettingValue::Bool(b)) => {
            Some(SettingValue::Bool(if from_ok { !*b } else { delta > 0 }))
        }
        (SettingKind::Choice(opts), SettingValue::Choice(c)) => {
            let i = opts.iter().position(|o| o.id == c).unwrap_or(0);
            opts.get(cycle(i, delta, opts.len()))
                .map(|o| SettingValue::Choice(o.id.to_string()))
        }
        (SettingKind::Range { min, max, step, .. }, SettingValue::Int(i)) if !from_ok => {
            let next = (*i + step * delta as i64).clamp(min, max);
            (next != *i).then_some(SettingValue::Int(next))
        }
        (SettingKind::Color(sw), SettingValue::Color(c)) => {
            let i = sw
                .iter()
                .position(|s| s.eq_ignore_ascii_case(c))
                .unwrap_or(0);
            sw.get(cycle(i, delta, sw.len()))
                .map(|s| SettingValue::Color(s.to_string()))
        }
        _ => None,
    }
}

/// One generated settings row (toggle, choice, range or colour).
/// The name of an accent swatch for screen readers ("Amber"), or the value
/// itself for a color Lumara doesn't offer (set elsewhere).
fn color_name(hex: &str) -> String {
    let key = format!(
        "settings.appearance.accent.{}",
        hex.trim_start_matches('#').to_ascii_lowercase()
    );
    if crate::i18n::has(&key) {
        t(&key).to_string()
    } else {
        hex.to_string()
    }
}

#[component]
fn SettingRow(id: &'static str) -> Element {
    let mut state = use_app();
    let Some(def) = settings::find(id) else {
        return rsx! {};
    };
    if matches!(def.kind, SettingKind::Key) {
        return rsx! { KeyRow { id } };
    }
    let pointer = state.form() != crate::form::FormFactor::Tv;
    if pointer
        && matches!(
            def.kind,
            SettingKind::Choice(_) | SettingKind::Color(_) | SettingKind::Range { .. }
        )
    {
        return rsx! { PointerRow { id } };
    }
    let Some(resolved) = state.resolve(id) else {
        return rsx! {};
    };
    let value = resolved.value.clone();
    let source = source_label(&resolved.source);

    let v_ok = value.clone();
    let v_key = value.clone();

    let control = match (def.kind, &value) {
        (SettingKind::Toggle, SettingValue::Bool(on)) => rsx! {
            span { class: "lm-setting-value",
                // Decorative: the row itself is the switch (role and state
                // below), so screen readers hear one control, not two.
                span { class: "lm-switch", "data-on": "{on}", "aria-hidden": "true" }
            }
        },
        (SettingKind::Choice(opts), SettingValue::Choice(c)) => {
            let label = opts
                .iter()
                .find(|o| o.id == c)
                .map(|o| t(o.label_key))
                .unwrap_or("");
            rsx! { span { class: "lm-setting-value lm-chevrons", "{label}" } }
        }
        (
            SettingKind::Range {
                min, max, unit_key, ..
            },
            SettingValue::Int(i),
        ) => {
            let pct = if max > min {
                (i - min) * 100 / (max - min)
            } else {
                0
            };
            let unit = unit_key.map(t).unwrap_or("");
            rsx! {
                span { class: "lm-setting-value",
                    span { class: "lm-meter", span { class: "lm-meter-fill", style: "width: {pct}%;" } }
                    "{i}{unit}"
                }
            }
        }
        // On TVs the whole row is the control (OK cycles the color), so the
        // swatches are a picture of the choice, read out as the current color.
        (SettingKind::Color(sw), SettingValue::Color(c)) => rsx! {
            span { class: "lm-setting-value lm-swatches", role: "img", "aria-label": "{color_name(&c)}",
                for s in sw.iter() {
                    span {
                        key: "{s}",
                        class: "lm-swatch",
                        style: "background: {s};",
                        "aria-hidden": "true",
                        "data-selected": "{s.eq_ignore_ascii_case(c)}",
                    }
                }
            }
        },
        _ => rsx! {},
    };

    // A toggle row is a switch with an on/off state; other rows are buttons
    // that step or open their value.
    let (role, pressed) = match (def.kind, &value) {
        (SettingKind::Toggle, SettingValue::Bool(on)) => ("switch", Some(*on)),
        _ => ("button", None),
    };
    rsx! {
        Focusable {
            id: "setting-{id}",
            group: "settings-rows".to_string(),
            class: "lm-setting",
            role: role.to_string(),
            pressed,
            label: t(def.label_key).to_string(),
            onactivate: move |_| {
                if let Some(next) = stepped(def, &v_ok, 1, true) {
                    state.set(id, next);
                }
            },
            onkey: move |key: String| {
                let delta = match key.as_str() {
                    "ArrowLeft" => -1,
                    "ArrowRight" => 1,
                    _ => return false,
                };
                match stepped(def, &v_key, delta, false) {
                    Some(next) => {
                        state.set(id, next);
                        true
                    }
                    // Range already at its limit: still consume, so focus
                    // doesn't jump off the row by surprise.
                    None => matches!(def.kind, SettingKind::Range { .. }),
                }
            },
            div { class: "lm-setting-line",
                span { class: "lm-setting-label",
                    "{t(def.label_key)}"
                    if let Some(src) = source { span { class: "lm-setting-source", "{src}" } }
                }
                {control}
            }
            div { class: "lm-setting-help", "{t(def.help_key)}" }
        }
    }
}

/// A keyboard shortcut: the current key, and "Change" to record a new one.
///
/// While recording, the next key press becomes the binding (Esc cancels,
/// Backspace removes it). A key another action already uses moves to this
/// one, and the row says where it came from, so two actions never share a key.
#[component]
fn KeyRow(id: &'static str) -> Element {
    let mut state = use_app();
    let focus = use_focus();
    let mut recording = use_signal(|| false);
    let mut note = use_signal(|| None::<String>);
    let Some(def) = settings::find(id) else {
        return rsx! {};
    };
    let Some(resolved) = state.resolve(id) else {
        return rsx! {};
    };
    let binding = resolved.value.as_key().unwrap_or_default().to_string();
    let shown = if binding.is_empty() {
        t("shortcuts.unset").to_string()
    } else {
        settings::keys::display(&binding)
    };
    let source = source_label(&resolved.source);
    let label = t(def.label_key);

    // Back to the Change button once recording ends.
    let refocus = move || {
        let f = focus.clone();
        spawn(async move {
            crate::time::sleep(std::time::Duration::from_millis(16)).await;
            f.focus(&format!("setting-{id}"));
        });
    };

    let record = move |evt: KeyboardEvent| {
        // Nothing reaches the app's own key handling while recording.
        evt.prevent_default();
        evt.stop_propagation();
        match evt.key().to_string().as_str() {
            "Escape" => {
                recording.set(false);
                refocus();
            }
            "Backspace" => {
                state.set(id, SettingValue::Key(String::new()));
                note.set(None);
                recording.set(false);
                refocus();
            }
            _ => match crate::shortcuts::press(&evt) {
                None => note.set(Some(t("shortcuts.reserved").to_string())),
                Some(b) => {
                    let mut moved = None;
                    for other in crate::shortcuts::all() {
                        if other.setting_id() != id && crate::shortcuts::binding(&state, other) == b
                        {
                            state.set(other.setting_id(), SettingValue::Key(String::new()));
                            moved = Some(t(&other.label_key()).to_string());
                        }
                    }
                    state.set(id, SettingValue::Key(b));
                    note.set(moved.map(|m| t("shortcuts.moved").replace("{action}", &m)));
                    recording.set(false);
                    refocus();
                }
            },
        }
    };

    rsx! {
        div { class: "lm-setting lm-setting-static", role: "group", "aria-label": "{label}",
            div { class: "lm-setting-line",
                span { class: "lm-setting-label",
                    "{label}"
                    if let Some(src) = source { span { class: "lm-setting-source", "{src}" } }
                }
                span { class: "lm-setting-value lm-key-control",
                    if recording() {
                        div {
                            class: "lm-key-capture",
                            tabindex: "0",
                            role: "textbox",
                            "aria-label": "{label}",
                            onmounted: move |e: MountedEvent| {
                                spawn(async move {
                                    let _ = e.data().set_focus(true).await;
                                });
                            },
                            onkeydown: record,
                            onblur: move |_| recording.set(false),
                            "{t(\"shortcuts.press\")}"
                        }
                    } else {
                        kbd { class: "lm-kbd", "data-unset": "{binding.is_empty()}", "{shown}" }
                        Focusable {
                            id: "setting-{id}",
                            group: "settings-rows".to_string(),
                            class: "lm-select",
                            label: t("shortcuts.change_named").replace("{action}", label),
                            onactivate: move |_| {
                                note.set(None);
                                recording.set(true);
                            },
                            "{t(\"shortcuts.change\")}"
                        }
                    }
                }
            }
            if let Some(n) = note() { div { class: "lm-setting-note", role: "status", "{n}" } }
            div { class: "lm-setting-help", "{t(def.help_key)}" }
        }
    }
}

/// Most options a choice can have and still show as a row of pills on desktop;
/// longer lists, and every choice on phones and tablets, open as a dropdown.
const MAX_PILLS: usize = 4;

/// A settings row for mouse and touch: every option is something you can
/// point at. The row itself isn't focusable; its controls are, so keyboard
/// arrows still move between them.
#[component]
fn PointerRow(id: &'static str) -> Element {
    let mut state = use_app();
    let focus = use_focus();
    let mut open = use_signal(|| false);
    let Some(def) = settings::find(id) else {
        return rsx! {};
    };
    let Some(resolved) = state.resolve(id) else {
        return rsx! {};
    };
    let value = resolved.value.clone();
    let source = source_label(&resolved.source);
    let label = t(def.label_key);

    let mut choose = move |v: SettingValue| state.set(id, v);
    // Phones get a dropdown for every choice: a row of pills wraps into a
    // block of buttons on a narrow screen (the user's review, 2026-11-23).
    let max_pills = if state.form() == crate::form::FormFactor::Touch {
        1
    } else {
        MAX_PILLS
    };
    let control = match (def.kind, &value) {
        (SettingKind::Choice(opts), SettingValue::Choice(c)) if opts.len() <= max_pills => rsx! {
            span { class: "lm-setting-value lm-choice-pills", role: "radiogroup", "aria-label": "{label}",
                for o in opts.iter() {
                    Focusable {
                        key: "{o.id}",
                        id: format!("setting-{id}-{}", o.id),
                        group: "settings-rows".to_string(),
                        class: "lm-choice-pill",
                        role: "radio",
                        current: o.id == c,
                        label: t(o.label_key).to_string(),
                        onactivate: move |_| choose(SettingValue::Choice(o.id.to_string())),
                        "{t(o.label_key)}"
                    }
                }
            }
        },
        (SettingKind::Choice(opts), SettingValue::Choice(c)) => {
            let current = opts
                .iter()
                .find(|o| o.id == c)
                .map(|o| t(o.label_key))
                .unwrap_or("");
            let selected = format!("setting-{id}-{c}");
            let focus = focus.clone();
            rsx! {
                Focusable {
                    id: "setting-{id}",
                    group: "settings-rows".to_string(),
                    class: "lm-select",
                    label: format!("{label}: {current}"),
                    current: open(),
                    onactivate: move |_| {
                        let now = !open();
                        open.set(now);
                        if now {
                            // Put focus on the current option, so the
                            // keyboard continues from there.
                            let f = focus.clone();
                            let target = selected.clone();
                            spawn(async move {
                                crate::time::sleep(std::time::Duration::from_millis(16)).await;
                                f.focus(&target);
                            });
                        }
                    },
                    span { "{current}" }
                    span { class: "lm-select-caret", "aria-hidden": "true" }
                }
            }
        }
        (SettingKind::Color(sw), SettingValue::Color(c)) => rsx! {
            span { class: "lm-setting-value lm-swatches", role: "radiogroup", "aria-label": "{label}",
                for s in sw.iter() {
                    Focusable {
                        key: "{s}",
                        id: format!("setting-{id}-{}", s.trim_start_matches('#')),
                        group: "settings-rows".to_string(),
                        class: "lm-swatch-button",
                        role: "radio",
                        current: s.eq_ignore_ascii_case(c),
                        label: color_name(s).to_string(),
                        onactivate: move |_| choose(SettingValue::Color(s.to_string())),
                        span { class: "lm-swatch", style: "background: {s};", "data-selected": "{s.eq_ignore_ascii_case(c)}" }
                    }
                }
            }
        },
        (
            SettingKind::Range {
                min,
                max,
                step,
                unit_key,
                ..
            },
            SettingValue::Int(i),
        ) => {
            let unit = unit_key.map(t).unwrap_or("");
            let pct = if max > min {
                (i - min) as f64 * 100.0 / (max - min) as f64
            } else {
                0.0
            };
            rsx! {
                span { class: "lm-setting-value lm-range-wrap",
                    // A native range input: click anywhere on it or drag the
                    // thumb, and arrow keys work once it has focus.
                    input {
                        class: "lm-range",
                        r#type: "range",
                        min: "{min}",
                        max: "{max}",
                        step: "{step}",
                        value: "{i}",
                        style: "--lm-range-fill: {pct:.1}%;",
                        "aria-label": "{label}",
                        oninput: move |e: FormEvent| {
                            if let Ok(v) = e.value().parse::<i64>() {
                                choose(SettingValue::Int(v.clamp(min, max)));
                            }
                        },
                    }
                    span { class: "lm-range-value", "{i}{unit}" }
                }
            }
        }
        _ => rsx! {},
    };

    let options = match (def.kind, &value, open()) {
        (SettingKind::Choice(opts), SettingValue::Choice(c), true) if opts.len() > max_pills => {
            let c = c.clone();
            rsx! {
                div { class: "lm-option-list lm-glass", role: "listbox", "aria-label": "{label}",
                    for (o, focus) in opts.iter().map(|o| (o, focus.clone())) {
                        Focusable {
                            key: "{o.id}",
                            id: format!("setting-{id}-{}", o.id),
                            group: format!("options-{id}"),
                            class: "lm-option",
                            role: "option",
                            current: o.id == c,
                            label: t(o.label_key).to_string(),
                            onactivate: move |_| {
                                choose(SettingValue::Choice(o.id.to_string()));
                                open.set(false);
                                let f = focus.clone();
                                spawn(async move {
                                    crate::time::sleep(std::time::Duration::from_millis(16)).await;
                                    f.focus(&format!("setting-{id}"));
                                });
                            },
                            onkey: move |key: String| {
                                if key == "Escape" {
                                    open.set(false);
                                    true
                                } else {
                                    false
                                }
                            },
                            "{t(o.label_key)}"
                        }
                    }
                }
            }
        }
        _ => rsx! {},
    };

    rsx! {
        div { class: "lm-setting lm-setting-static", role: "group", "aria-label": "{label}",
            div { class: "lm-setting-line",
                span { class: "lm-setting-label",
                    "{label}"
                    if let Some(src) = source { span { class: "lm-setting-source", "{src}" } }
                }
                {control}
            }
            {options}
            div { class: "lm-setting-help", "{t(def.help_key)}" }
        }
    }
}

/// "Reset to default" for every setting in a section.
#[component]
fn ResetSection(section: Section) -> Element {
    let mut state = use_app();
    let platform = state.platform();
    let caps = state.caps.read().clone();
    let ids: Vec<&'static str> = settings::visible_in(section, platform, &caps)
        .iter()
        .map(|d| d.id)
        .collect();
    rsx! {
        Focusable {
            id: "reset-{section.id()}",
            group: "settings-rows".to_string(),
            class: "lm-setting",
            onactivate: move |_| {
                for id in &ids {
                    state.reset(id);
                }
            },
            span { class: "lm-setting-label", "{t(\"settings.reset\")}" }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycle_wraps_both_ways() {
        assert_eq!(cycle(0, -1, 3), 2);
        assert_eq!(cycle(2, 1, 3), 0);
        assert_eq!(cycle(1, 1, 3), 2);
    }

    #[test]
    fn range_steps_and_clamps() {
        let def = settings::find("appearance.glass_intensity");
        let next = def.and_then(|d| stepped(d, &SettingValue::Int(100), 1, false));
        assert_eq!(next, None);
        let next = def.and_then(|d| stepped(d, &SettingValue::Int(70), -1, false));
        assert_eq!(next, Some(SettingValue::Int(60)));
    }

    #[test]
    fn toggle_ok_flips_and_arrows_set() {
        let def = settings::find("appearance.backdrops");
        assert_eq!(
            def.and_then(|d| stepped(d, &SettingValue::Bool(true), 1, true)),
            Some(SettingValue::Bool(false))
        );
        assert_eq!(
            def.and_then(|d| stepped(d, &SettingValue::Bool(false), -1, false)),
            Some(SettingValue::Bool(false))
        );
    }
}
