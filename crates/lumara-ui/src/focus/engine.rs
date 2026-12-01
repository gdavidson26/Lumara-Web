//! Spatial navigation: given what's on screen and a D-pad direction, pick the
//! element that should receive focus next.
//!
//! This module is pure geometry (no Dioxus, no DOM) so it can be unit-tested
//! on the host and behaves identically on every platform.
//!
//! The scoring follows Android's `FocusFinder`, which TV users already know
//! from years of Android TV and Fire TV:
//! <https://cs.android.com/android/platform/superproject/+/main:frameworks/base/core/java/android/view/FocusFinder.java>
//!
//! 1. A candidate must lie in the pressed direction.
//! 2. Candidates that overlap the current element on the *other* axis (its
//!    "beam") beat those that don't: pressing Down from a poster prefers the
//!    poster directly below over one diagonally closer.
//! 3. Otherwise the lowest `13 * major² + minor²` wins, where `major` is the
//!    edge-to-edge gap in the pressed direction and `minor` the centre offset
//!    across it. The 13 weights straight lines heavily over diagonals.
//!
//! Lumara adds **group memory** on top: entering a row from above or below
//! returns to the card that was last focused in that row, instead of whichever
//! card happens to be geometrically nearest. This is what makes long rows feel
//! natural on a remote.

/// A rectangle in CSS pixels, origin top-left.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    /// Left edge.
    pub x: f64,
    /// Top edge.
    pub y: f64,
    /// Width (≥ 0).
    pub w: f64,
    /// Height (≥ 0).
    pub h: f64,
}

impl Rect {
    /// Creates a rectangle.
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }
    fn right(&self) -> f64 {
        self.x + self.w
    }
    fn bottom(&self) -> f64 {
        self.y + self.h
    }
    fn cx(&self) -> f64 {
        self.x + self.w / 2.0
    }
    fn cy(&self) -> f64 {
        self.y + self.h / 2.0
    }
    /// Zero-area rects belong to hidden elements and are never focus targets.
    fn is_empty(&self) -> bool {
        self.w <= 0.0 || self.h <= 0.0
    }
}

/// A D-pad direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Up arrow.
    Up,
    /// Down arrow.
    Down,
    /// Left arrow.
    Left,
    /// Right arrow.
    Right,
}

impl Direction {
    fn is_horizontal(self) -> bool {
        matches!(self, Direction::Left | Direction::Right)
    }
}

/// One focusable element as seen by the engine.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate<'a> {
    /// Stable element id.
    pub id: &'a str,
    /// Its on-screen rectangle.
    pub rect: Rect,
    /// The group (e.g. a home row) it belongs to, if any.
    pub group: Option<&'a str>,
}

/// Why a candidate won, for the dev panel's focus debugger.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Choice {
    /// Index into the candidate slice.
    pub index: usize,
    /// Its geometric score (lower is better).
    pub score: f64,
    /// `true` if group memory overrode pure geometry.
    pub from_memory: bool,
}

/// Is `dest` in direction `dir` from `src`? Mirrors `FocusFinder.isCandidate`.
fn in_direction(src: &Rect, dest: &Rect, dir: Direction) -> bool {
    match dir {
        Direction::Left => (src.right() > dest.right() || src.x >= dest.right()) && src.x > dest.x,
        Direction::Right => (src.x < dest.x || src.right() <= dest.x) && src.right() < dest.right(),
        Direction::Up => (src.bottom() > dest.bottom() || src.y >= dest.bottom()) && src.y > dest.y,
        Direction::Down => {
            (src.y < dest.y || src.bottom() <= dest.y) && src.bottom() < dest.bottom()
        }
    }
}

/// Do `a` and `b` overlap on the axis *perpendicular* to `dir`?
fn in_beam(a: &Rect, b: &Rect, dir: Direction) -> bool {
    if dir.is_horizontal() {
        a.y < b.bottom() && b.y < a.bottom()
    } else {
        a.x < b.right() && b.x < a.right()
    }
}

/// Edge-to-edge distance in the direction of travel (never negative).
fn major_distance(src: &Rect, dest: &Rect, dir: Direction) -> f64 {
    let d = match dir {
        Direction::Left => src.x - dest.right(),
        Direction::Right => dest.x - src.right(),
        Direction::Up => src.y - dest.bottom(),
        Direction::Down => dest.y - src.bottom(),
    };
    d.max(0.0)
}

/// Centre-to-centre offset across the direction of travel.
fn minor_distance(src: &Rect, dest: &Rect, dir: Direction) -> f64 {
    if dir.is_horizontal() {
        (src.cy() - dest.cy()).abs()
    } else {
        (src.cx() - dest.cx()).abs()
    }
}

fn score(src: &Rect, dest: &Rect, dir: Direction) -> f64 {
    let major = major_distance(src, dest, dir);
    let minor = minor_distance(src, dest, dir);
    13.0 * major * major + minor * minor
}

/// Picks the next focus target from `from` in `dir`, or `None` at an edge.
///
/// `current_group` is the group of the element focus is leaving.
/// `remembered` returns the last-focused element id for a group, which is
/// preferred when focus *enters* a different group.
pub fn next<'a>(
    from: Rect,
    current_group: Option<&str>,
    dir: Direction,
    candidates: &[Candidate<'a>],
    remembered: impl Fn(&str) -> Option<&'a str>,
) -> Option<Choice> {
    // Best candidate: in-beam beats out-of-beam, then the lowest score.
    let mut best: Option<(usize, bool, f64)> = None;
    for (i, c) in candidates.iter().enumerate() {
        if c.rect.is_empty() || c.rect == from || !in_direction(&from, &c.rect, dir) {
            continue;
        }
        let beam = in_beam(&from, &c.rect, dir);
        let s = score(&from, &c.rect, dir);
        let better = match best {
            None => true,
            Some((_, best_beam, best_score)) => {
                (beam && !best_beam) || (beam == best_beam && s < best_score)
            }
        };
        if better {
            best = Some((i, beam, s));
        }
    }
    let (index, _, score) = best?;

    // Group memory: entering a different group lands on its remembered child,
    // as long as that child is still on screen.
    let target_group = candidates[index].group;
    if let Some(group) = target_group
        && target_group != current_group
        && let Some(id) = remembered(group)
        && let Some(mem) = candidates
            .iter()
            .position(|c| c.id == id && c.group == Some(group) && !c.rect.is_empty())
    {
        return Some(Choice {
            index: mem,
            score,
            from_memory: true,
        });
    }
    Some(Choice {
        index,
        score,
        from_memory: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 3-row grid of 200×300 posters with 20px gaps, like a home screen.
    fn grid() -> Vec<(String, Rect, String)> {
        let mut v = Vec::new();
        for row in 0..3 {
            for col in 0..5 {
                let id = format!("r{row}c{col}");
                let rect = Rect::new(col as f64 * 220.0, row as f64 * 340.0, 200.0, 300.0);
                v.push((id, rect, format!("row{row}")));
            }
        }
        v
    }

    fn cands(g: &[(String, Rect, String)]) -> Vec<Candidate<'_>> {
        g.iter()
            .map(|(id, r, gr)| Candidate {
                id,
                rect: *r,
                group: Some(gr),
            })
            .collect()
    }

    fn go(g: &[(String, Rect, String)], from: &str, dir: Direction) -> Option<String> {
        let c = cands(g);
        let src = c.iter().find(|c| c.id == from)?;
        next(src.rect, src.group, dir, &c, |_| None).map(|ch| c[ch.index].id.to_string())
    }

    #[test]
    fn moves_in_straight_lines() {
        let g = grid();
        assert_eq!(go(&g, "r1c2", Direction::Right).as_deref(), Some("r1c3"));
        assert_eq!(go(&g, "r1c2", Direction::Left).as_deref(), Some("r1c1"));
        assert_eq!(go(&g, "r1c2", Direction::Up).as_deref(), Some("r0c2"));
        assert_eq!(go(&g, "r1c2", Direction::Down).as_deref(), Some("r2c2"));
    }

    #[test]
    fn stops_at_edges() {
        let g = grid();
        assert_eq!(go(&g, "r0c0", Direction::Up), None);
        assert_eq!(go(&g, "r0c0", Direction::Left), None);
        assert_eq!(go(&g, "r2c4", Direction::Right), None);
        assert_eq!(go(&g, "r2c4", Direction::Down), None);
    }

    #[test]
    fn prefers_in_beam_over_closer_diagonal() {
        // A wide button above-left that's diagonally close, and a card directly
        // above but further away: Up must pick the one in the beam.
        let from = Rect::new(500.0, 500.0, 100.0, 100.0);
        let c = vec![
            Candidate {
                id: "diag",
                rect: Rect::new(380.0, 430.0, 100.0, 50.0),
                group: None,
            },
            Candidate {
                id: "above",
                rect: Rect::new(500.0, 200.0, 100.0, 100.0),
                group: None,
            },
        ];
        let pick = next(from, None, Direction::Up, &c, |_| None).map(|ch| c[ch.index].id);
        assert_eq!(pick, Some("above"));
    }

    #[test]
    fn remembers_position_when_re_entering_a_row() {
        let g = grid();
        let c = cands(&g);
        // Focus is on r0c1; row1's last-focused card was r1c4.
        let from = c.iter().find(|c| c.id == "r0c1").map(|c| c.rect);
        let pick = from.and_then(|r| {
            next(r, Some("row0"), Direction::Down, &c, |grp| {
                (grp == "row1").then_some("r1c4")
            })
        });
        assert_eq!(
            pick.map(|ch| (c[ch.index].id, ch.from_memory)),
            Some(("r1c4", true))
        );
    }

    #[test]
    fn memory_is_not_used_within_the_same_row() {
        let g = grid();
        let c = cands(&g);
        let from = c.iter().find(|c| c.id == "r1c1").map(|c| c.rect);
        let pick = from.and_then(|r| next(r, Some("row1"), Direction::Right, &c, |_| Some("r1c4")));
        assert_eq!(pick.map(|ch| c[ch.index].id), Some("r1c2"));
    }

    #[test]
    fn hidden_elements_are_skipped() {
        let from = Rect::new(0.0, 0.0, 100.0, 100.0);
        let c = vec![
            Candidate {
                id: "hidden",
                rect: Rect::new(120.0, 0.0, 0.0, 0.0),
                group: None,
            },
            Candidate {
                id: "visible",
                rect: Rect::new(300.0, 0.0, 100.0, 100.0),
                group: None,
            },
        ];
        let pick = next(from, None, Direction::Right, &c, |_| None).map(|ch| c[ch.index].id);
        assert_eq!(pick, Some("visible"));
    }

    #[test]
    fn sidebar_to_content_lands_on_nearest_row() {
        // Settings layout: a section list on the left, rows on the right.
        let from = Rect::new(0.0, 300.0, 300.0, 60.0);
        let c = vec![
            Candidate {
                id: "row-top",
                rect: Rect::new(360.0, 100.0, 900.0, 60.0),
                group: None,
            },
            Candidate {
                id: "row-mid",
                rect: Rect::new(360.0, 300.0, 900.0, 60.0),
                group: None,
            },
            Candidate {
                id: "row-low",
                rect: Rect::new(360.0, 500.0, 900.0, 60.0),
                group: None,
            },
        ];
        let pick = next(from, None, Direction::Right, &c, |_| None).map(|ch| c[ch.index].id);
        assert_eq!(pick, Some("row-mid"));
    }
}
