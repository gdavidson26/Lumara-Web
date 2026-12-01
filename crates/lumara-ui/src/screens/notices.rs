//! The notifications list behind the bell in the top bar: newest first, each
//! one opening what it's about. Opening the screen marks them seen; "Clear"
//! empties the list. What shows up is chosen in Settings > Notifications.

use dioxus::prelude::*;
use lumara_core::notify::{Notice, NoticeTarget};

use crate::app::{Route, use_initial_focus};
use crate::components::Button;
use crate::focus::Focusable;
use crate::i18n::t;
use crate::notices::use_notices;

/// Where a notification leads.
fn route_for(target: &NoticeTarget) -> Route {
    match target {
        NoticeTarget::Item(id) => Route::Details { id: id.clone() },
        NoticeTarget::Title(media, tmdb) => Route::RequestTitle {
            media: media.clone(),
            tmdb: *tmdb,
        },
        NoticeTarget::Requests => Route::Requests {
            tab: "requests".to_string(),
        },
        NoticeTarget::Server => Route::Admin {},
    }
}

/// The notifications screen.
#[component]
pub fn Notices() -> Element {
    let notices = use_notices();
    let nav = navigator();
    use_initial_focus("");
    // Seen once on screen, including ones that arrive while it's open.
    use_effect(move || {
        let _ = notices.list.read();
        notices.mark_all_read();
    });
    let list: Vec<Notice> = notices.list.read().clone();
    rsx! {
        section { class: "lm-form lm-glass lm-notices",
            header { class: "lm-page-head lm-notices-head",
                h1 { "{t(\"notices.title\")}" }
                if !list.is_empty() {
                    Button { id: "notices-clear", label: t("notices.clear").to_string(),
                        onactivate: move |_| notices.clear() }
                }
            }
            if list.is_empty() {
                p { class: "lm-empty", "{t(\"notices.none\")}" }
                p { class: "lm-setting-help", "{t(\"notices.none_help\")}" }
            }
            ul { class: "lm-plain-list", role: "list",
                for n in list {
                    li { key: "{n.id}", class: "lm-notice-item",
                        {
                            let target = n.target.clone();
                            let when = crate::time::local_clock(n.at);
                            let day = crate::time::local_day(n.at);
                            rsx! {
                                Focusable { id: format!("notice-{}", n.id), group: "notices".to_string(),
                                    class: "lm-plain-row lm-notice-row", role: if target.is_some() { "link" } else { "button" },
                                    onactivate: move |_| if let Some(t) = &target { nav.push(route_for(t)); },
                                    span { class: "lm-plain-main", "{n.text}" }
                                    span { class: "lm-plain-detail", "{day} {when}" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_lead_somewhere_sensible() {
        assert_eq!(
            route_for(&NoticeTarget::Item("x".into())),
            Route::Details { id: "x".into() }
        );
        assert_eq!(
            route_for(&NoticeTarget::Title("movie".into(), 603)),
            Route::RequestTitle {
                media: "movie".into(),
                tmdb: 603
            }
        );
        assert_eq!(route_for(&NoticeTarget::Server), Route::Admin {});
    }
}
