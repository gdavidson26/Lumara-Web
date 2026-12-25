//! # Focus: D-pad navigation for every remote
//!
//! - [`engine`]: pure spatial-navigation geometry (unit-tested).
//! - [`keys`]: platform key codes → [`keys::RemoteKey`].
//! - This module: the Dioxus glue. [`FocusManager`] keeps a registry of
//!   mounted focusable elements; [`Focusable`] registers one; and
//!   [`FocusManager::navigate`] measures them, asks the engine for the next
//!   target, focuses it and scrolls it into view.
//!
//! Focus is real DOM focus, so CSS `:focus` styles it, screen readers follow
//! it, and moving it doesn't re-render any component.

pub mod engine;
mod field;
mod focusable;
pub mod keys;

pub use field::TextField;
pub use focusable::Focusable;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use dioxus::html::geometry::euclid::Rect as EuclidRect;
use dioxus::html::{ScrollBehavior, ScrollLogicalPosition, ScrollToOptions};
use dioxus::prelude::*;

use engine::{Candidate, Direction, Rect};

/// Group of the main buttons on a title, album or person page.
pub const ACTIONS: &str = "details-actions";

/// Focus groups that are always one line across the screen (see the engine's
/// module notes). Rows of cards announce themselves instead, through
/// [`use_focus_line`], because their names come from the content.
const LINES: &[&str] = &[
    "nav",
    "hero",
    ACTIONS,
    "details-tags",
    "title-companies",
    "seasons",
    "browse-tools",
    "alpha",
    "admin-tabs",
    "music-tabs",
    "requests-tabs",
    "livetv-tabs",
];

/// One registered focusable element.
struct Entry {
    mounted: Rc<MountedData>,
    group: Option<String>,
    /// Text fields keep Left/Right (caret) and Backspace (delete) for themselves.
    text_input: bool,
}

#[derive(Default)]
struct Inner {
    entries: HashMap<String, Entry>,
    current: Option<String>,
    /// Last focused element id per group, for "remember position in rows".
    memory: HashMap<String, String>,
    /// Rows of cards on screen, by group, with how many are mounted: while a
    /// row's placeholders give way to its cards, two exist for a moment.
    rows: HashMap<String, u32>,
    /// Debug info about the last move, shown by the dev panel's focus debugger.
    last_move: Option<String>,
    /// Last pointer position in *screen* coordinates (see `pointer_moved`).
    last_pointer: Option<(f64, f64)>,
    /// Scroll instantly instead of gliding (Lite and Off motion tiers).
    instant_scroll: bool,
    /// A mouse is in use (desktop only): an element loses its glow when the
    /// pointer leaves it, as hover does everywhere else on the web.
    pointer_mode: bool,
    /// Last pointer position seen by the app root, separate from
    /// `last_pointer` so both checks see the same event as a real move.
    root_pointer: Option<(f64, f64)>,
    /// Open dialogs, innermost last: (focus group scope, element to focus
    /// again when it closes). While one is open, arrow keys only reach
    /// elements whose group is the scope or starts with "scope-".
    modals: Vec<(String, Option<String>)>,
}

/// Shared focus state, provided as context by the app root.
#[derive(Clone, Default)]
pub struct FocusManager(Rc<RefCell<Inner>>);

impl PartialEq for FocusManager {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl FocusManager {
    /// Glide or jump when focus scrolls a row or page (follows the motion tier).
    pub fn set_smooth_scroll(&self, smooth: bool) {
        self.0.borrow_mut().instant_scroll = !smooth;
    }

    fn register(
        &self,
        id: String,
        group: Option<String>,
        mounted: Rc<MountedData>,
        text_input: bool,
    ) {
        self.0.borrow_mut().entries.insert(
            id,
            Entry {
                mounted,
                group,
                text_input,
            },
        );
    }

    /// Whether `group` reads as one line across the screen.
    fn is_line(&self, group: &str) -> bool {
        LINES.contains(&group) || self.0.borrow().rows.contains_key(group)
    }

    fn add_row(&self, group: &str) {
        *self
            .0
            .borrow_mut()
            .rows
            .entry(group.to_string())
            .or_default() += 1;
    }

    fn remove_row(&self, group: &str) {
        let mut inner = self.0.borrow_mut();
        if let Some(n) = inner.rows.get_mut(group) {
            *n -= 1;
            if *n == 0 {
                inner.rows.remove(group);
            }
        }
    }

    /// Whether the focused element is a text field. The global key handler
    /// then leaves Left/Right and Backspace to the field.
    pub fn current_is_text_input(&self) -> bool {
        let inner = self.0.borrow();
        inner
            .current
            .as_ref()
            .and_then(|c| inner.entries.get(c))
            .is_some_and(|e| e.text_input)
    }

    fn unregister(&self, id: &str) {
        let mut inner = self.0.borrow_mut();
        inner.entries.remove(id);
        if inner.current.as_deref() == Some(id) {
            inner.current = None;
        }
    }

    /// Records that `id` received focus (from a key move, pointer or touch).
    fn did_focus(&self, id: &str) {
        let mut inner = self.0.borrow_mut();
        inner.current = Some(id.to_string());
        if let Some(group) = inner.entries.get(id).and_then(|e| e.group.clone()) {
            inner.memory.insert(group, id.to_string());
        }
    }

    /// Id of the focused element, if any.
    pub fn current(&self) -> Option<String> {
        self.0.borrow().current.clone()
    }

    /// Number of registered focusable elements (dev panel).
    pub fn count(&self) -> usize {
        self.0.borrow().entries.len()
    }

    /// Whether the element currently focused is still on screen.
    pub fn current_is_registered(&self) -> bool {
        let inner = self.0.borrow();
        inner
            .current
            .as_ref()
            .is_some_and(|c| inner.entries.contains_key(c))
    }

    /// Whether anything outside the top bar (focus group "nav") is registered:
    /// a screen's own content has mounted.
    pub fn has_content(&self) -> bool {
        self.0
            .borrow()
            .entries
            .values()
            .any(|e| e.group.as_deref() != Some("nav"))
    }

    /// Human-readable description of the last move (dev panel).
    pub fn last_move(&self) -> Option<String> {
        self.0.borrow().last_move.clone()
    }

    /// Records input from the app root: a real mouse move (on desktop) turns
    /// pointer mode on, a key press turns it off. Returns the new mode.
    pub fn note_input(&self, pointer_at: Option<(f64, f64)>, desktop: bool) -> bool {
        let mut inner = self.0.borrow_mut();
        match pointer_at {
            Some((x, y)) => {
                let moved = inner
                    .root_pointer
                    .is_none_or(|(px, py)| (px - x).abs() > 1.0 || (py - y).abs() > 1.0);
                inner.root_pointer = Some((x, y));
                if moved && desktop {
                    inner.pointer_mode = true;
                }
            }
            None => inner.pointer_mode = false,
        }
        inner.pointer_mode
    }

    /// The pointer left `id`: in pointer mode it stops glowing. It stays the
    /// remembered position, so the next key press carries on from it.
    fn pointer_left(&self, id: &str) {
        let inner = self.0.borrow();
        if !inner.pointer_mode || inner.current.as_deref() != Some(id) {
            return;
        }
        if let Some(m) = inner.entries.get(id).map(|e| e.mounted.clone()) {
            spawn(async move {
                let _ = m.set_focus(false).await;
            });
        }
    }

    /// Returns `true` if the pointer really moved since the last event.
    ///
    /// Browsers fire hover events when content scrolls under a pointer that's
    /// standing still. On a TV that's the LG Magic Remote cursor parked on the
    /// screen: without this check, every D-pad scroll would let the card under
    /// the idle cursor steal focus. Screen coordinates don't change when the
    /// page scrolls, so comparing them filters those events out.
    fn pointer_moved(&self, x: f64, y: f64) -> bool {
        let mut inner = self.0.borrow_mut();
        let moved = inner
            .last_pointer
            .is_none_or(|(px, py)| (px - x).abs() > 1.0 || (py - y).abs() > 1.0);
        inner.last_pointer = Some((x, y));
        moved
    }

    /// Forgets remembered row positions (e.g. when "remember position" is off).
    pub fn clear_memory(&self) {
        self.0.borrow_mut().memory.clear();
    }

    /// A dialog opened: keep arrow keys inside `scope` until [`Self::pop_modal`].
    pub fn push_modal(&self, scope: &str) {
        let mut inner = self.0.borrow_mut();
        let back = inner.current.clone();
        inner.modals.push((scope.to_string(), back));
    }

    /// A dialog closed: release the scope and put focus back where it was.
    pub fn pop_modal(&self, scope: &str) {
        let back = {
            let mut inner = self.0.borrow_mut();
            let at = inner.modals.iter().rposition(|(s, _)| s == scope);
            at.and_then(|i| inner.modals.remove(i).1)
        };
        // Called while the dialog is being removed: a task spawned from its
        // scope would be cancelled with it, so this one is detached.
        let mounted =
            back.and_then(|id| self.0.borrow().entries.get(&id).map(|e| e.mounted.clone()));
        if let Some(m) = mounted {
            dioxus::core::spawn_forever(async move {
                let _ = m.set_focus(true).await;
            });
        }
    }

    /// Whether a dialog currently holds focus.
    pub fn in_modal(&self) -> bool {
        !self.0.borrow().modals.is_empty()
    }

    /// Whether `group` is inside the innermost open dialog (always true when
    /// no dialog is open).
    fn in_scope(&self, group: Option<&str>) -> bool {
        let inner = self.0.borrow();
        match inner.modals.last() {
            None => true,
            Some((scope, _)) => group.is_some_and(|g| {
                g == scope
                    || g.strip_prefix(scope.as_str())
                        .is_some_and(|r| r.starts_with('-'))
            }),
        }
    }

    /// Focuses a specific element by id. Returns `false` if it isn't mounted.
    pub fn focus(&self, id: &str) -> bool {
        let mounted = self.0.borrow().entries.get(id).map(|e| e.mounted.clone());
        match mounted {
            Some(m) => {
                // `spawn_forever`: callers are often in a component that is
                // about to unmount (a closing dialog, a replaced view), and a
                // scoped task would be cancelled before focus moves.
                dioxus::core::spawn_forever(async move {
                    let _ = m.set_focus(true).await;
                });
                true
            }
            None => false,
        }
    }

    /// Focuses the first registered element of `group` (by on-screen order is
    /// not needed here: groups like season tabs register in render order).
    pub fn focus_first_in_group(&self, group: &str) -> bool {
        let first = {
            let inner = self.0.borrow();
            let mut ids: Vec<&String> = inner
                .entries
                .iter()
                .filter(|(_, e)| e.group.as_deref() == Some(group))
                .map(|(id, _)| id)
                .collect();
            ids.sort();
            ids.first().map(|s| s.to_string())
        };
        first.is_some_and(|id| self.focus(&id))
    }

    /// Focuses something sensible if nothing is focused yet: the element with
    /// `preferred` id if mounted, otherwise the top-left-most element.
    pub async fn ensure_focus(&self, preferred: Option<&str>) {
        if self
            .current()
            .is_some_and(|c| self.0.borrow().entries.contains_key(&c))
        {
            return;
        }
        if let Some(p) = preferred
            && self.focus(p)
        {
            return;
        }
        let rects = self.measure().await;
        let top_left = |content_only: bool| {
            rects
                .iter()
                .filter(|(_, r, g)| r.w > 0.0 && r.h > 0.0 && self.in_scope(g.as_deref()))
                // The screen's content before the top bar: otherwise the tallest
                // top-bar control (the account chip) is "first" and a TV starts
                // on it instead of on the screen.
                .filter(|(_, _, g)| !content_only || g.as_deref() != Some("nav"))
                .min_by(|a, b| {
                    (a.1.y, a.1.x)
                        .partial_cmp(&(b.1.y, b.1.x))
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .map(|(id, _, _)| id.clone())
        };
        let first = top_left(true).or_else(|| top_left(false));
        if let Some(id) = first {
            self.focus(&id);
        }
    }

    /// Measures every registered element.
    async fn measure(&self) -> Vec<(String, Rect, Option<String>)> {
        let entries: Vec<(String, Rc<MountedData>, Option<String>)> = self
            .0
            .borrow()
            .entries
            .iter()
            .map(|(id, e)| (id.clone(), e.mounted.clone(), e.group.clone()))
            .collect();
        let mut out = Vec::with_capacity(entries.len());
        for (id, m, group) in entries {
            if let Ok(r) = m.get_client_rect().await {
                out.push((id, to_rect(r), group));
            }
        }
        out
    }

    /// Moves focus one step in `dir`. Returns `true` if focus moved.
    ///
    /// `wrap_group` enables "wrap around rows": at the end of a group, focus
    /// jumps to the opposite end of the same group.
    pub async fn navigate(&self, dir: Direction, remember: bool, wrap_group: bool) -> bool {
        let mut rects = self.measure().await;
        // Inside a dialog, only its own elements are candidates.
        rects.retain(|(_, _, g)| self.in_scope(g.as_deref()));
        let current = self.current();
        let Some((from, group)) = current
            .as_ref()
            .and_then(|c| rects.iter().find(|(id, _, _)| id == c))
            .map(|(_, r, g)| (*r, g.clone()))
        else {
            self.ensure_focus(None).await;
            return true;
        };

        let candidates: Vec<Candidate<'_>> = rects
            .iter()
            .map(|(id, rect, g)| Candidate {
                id,
                rect: *rect,
                group: g.as_deref(),
            })
            .collect();
        let memory = self.0.borrow().memory.clone();
        let choice = engine::next(
            from,
            group.as_deref(),
            dir,
            &candidates,
            |g| {
                if remember {
                    memory.get(g).map(String::as_str)
                } else {
                    None
                }
            },
            |g| self.is_line(g),
        );

        let target = match choice {
            Some(ch) => {
                self.0.borrow_mut().last_move = Some(format!(
                    "{dir:?} → {} (score {:.0}{})",
                    candidates[ch.index].id,
                    ch.score,
                    if ch.from_memory {
                        ", from row memory"
                    } else {
                        ""
                    }
                ));
                Some(candidates[ch.index].id.to_string())
            }
            None if wrap_group && matches!(dir, Direction::Left | Direction::Right) => {
                // Wrap within the current group: jump to its far end.
                let siblings = candidates
                    .iter()
                    .filter(|c| c.group.is_some() && c.group == group.as_deref());
                let pick = if dir == Direction::Right {
                    siblings.min_by(|a, b| {
                        a.rect
                            .x
                            .partial_cmp(&b.rect.x)
                            .unwrap_or(std::cmp::Ordering::Equal)
                    })
                } else {
                    siblings.max_by(|a, b| {
                        a.rect
                            .x
                            .partial_cmp(&b.rect.x)
                            .unwrap_or(std::cmp::Ordering::Equal)
                    })
                };
                pick.map(|c| c.id.to_string())
            }
            None => None,
        };

        let Some(id) = target else { return false };
        let mounted = self.0.borrow().entries.get(&id).map(|e| e.mounted.clone());
        let behavior = if self.0.borrow().instant_scroll {
            ScrollBehavior::Instant
        } else {
            ScrollBehavior::Smooth
        };
        if let Some(m) = mounted {
            let _ = m.set_focus(true).await;
            // "Nearest" keeps the page still when the target is already visible
            // and scrolls rows sideways only as far as needed.
            let _ = m
                .scroll_to_with_options(ScrollToOptions {
                    behavior,
                    vertical: ScrollLogicalPosition::Nearest,
                    horizontal: ScrollLogicalPosition::Nearest,
                })
                .await;
            return true;
        }
        false
    }
}

fn to_rect<U>(r: EuclidRect<f64, U>) -> Rect {
    Rect::new(r.origin.x, r.origin.y, r.size.width, r.size.height)
}

/// Marks `group` as one line across the screen for as long as the calling
/// component is on it, so arrow keys treat a row of cards as a row.
pub fn use_focus_line(group: &str) {
    let focus = use_focus();
    let group = use_hook(|| {
        focus.add_row(group);
        group.to_string()
    });
    use_drop(move || focus.remove_row(&group));
}

/// Returns the app's [`FocusManager`].
pub fn use_focus() -> FocusManager {
    use_context::<FocusManager>()
}
