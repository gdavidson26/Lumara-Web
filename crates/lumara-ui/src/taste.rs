//! The signed-in person's on-device taste profile, shared by every screen.
//!
//! - **Loaded per account** from IndexedDB (`lumara_platform::local_db`, key
//!   `taste.v1.<server id>:<user id>`) when the active account changes, and
//!   saved back after every change. It is never sent anywhere: not to the
//!   media server, not to the Companion plugin, not in settings sync
//!   (CLAUDE.md §10, privacy policy §8).
//! - **Events** come from the player (finished / watched / stopped early),
//!   favorite and review changes, and lingering on a details page. Episodes
//!   are recorded against their show. Nothing is recorded while
//!   recommendations are off or learning is paused (Settings > Privacy).
//! - **Candidates** for the rows are one neutral request per account: up to
//!   [`POOL_SIZE`] unwatched films and shows in random order, with their
//!   people, studios and tags. The request is the same whatever the person
//!   likes, so it tells the server nothing about their taste; all scoring
//!   happens here, in `lumara-taste`.
//!
//! The rows themselves are computed on demand and cached until the profile,
//! the candidates or the part of the day change (see [`Taste::rows`]).

use std::rc::Rc;
use std::time::Duration;

use dioxus::prelude::*;
use lumara_core::model::{ItemKind, ItemQuery, MediaItem, SortOrder};
use lumara_taste::{EventKind, Profile, Rows, Title};

use crate::session::{Account, Connection, Server};
use crate::state::AppState;

/// Storage key prefix. Bump `v1` only with a migration in `lumara-taste`.
const KEY_PREFIX: &str = "taste.";

/// Candidate titles fetched per account. Enough to cover most home libraries
/// whole; a big library gets a fresh random sample each session.
const POOL_SIZE: u32 = 500;

/// Seconds on a details page before it counts as interest.
pub const DWELL_SECONDS: u64 = 12;

fn storage_key(account: &Account) -> String {
    format!("{KEY_PREFIX}v1.{}:{}", account.server_id, account.user_id)
}

/// Candidate pool state.
#[derive(Clone, PartialEq)]
enum Pool {
    /// Not asked for yet (or reset by an account switch).
    Idle,
    /// Request in flight.
    Loading,
    /// The pool (possibly empty).
    Ready(Rc<Vec<MediaItem>>),
}

/// Cached rows and what they were computed from.
struct Cached {
    revision: u64,
    pool_revision: u64,
    hour: u8,
    rows: Rc<Rows>,
}

/// Taste state shared through context.
#[derive(Clone, Copy)]
pub struct Taste {
    /// The loaded profile (empty until loaded, or when signed out).
    pub profile: Signal<Profile>,
    /// The profile for the active account has been read from storage.
    pub loaded: Signal<bool>,
    /// Bumped on every change to the profile (cache key for the rows).
    revision: Signal<u64>,
    /// Storage key of the loaded profile.
    key: Signal<Option<String>>,
    /// Display name of the loaded profile's person (erase confirmation).
    pub person: Signal<String>,
    pool: Signal<Pool>,
    pool_revision: Signal<u64>,
    /// Bumped on every account switch so slow work for the previous account
    /// can't write into the new one's profile.
    generation: Signal<u64>,
    cache: CopyValue<Option<Cached>>,
    /// Settings (on, paused, how long to remember) and the connection,
    /// held here so events can be recorded from anywhere, including a
    /// screen's drop handler, without looking contexts up.
    state: AppState,
    conn: Connection,
}

impl Taste {
    /// Empty state.
    pub fn init(state: AppState, conn: Connection) -> Self {
        Self {
            profile: Signal::new(Profile::default()),
            loaded: Signal::new(false),
            revision: Signal::new(0),
            key: Signal::new(None),
            person: Signal::new(String::new()),
            pool: Signal::new(Pool::Idle),
            pool_revision: Signal::new(0),
            generation: Signal::new(0),
            cache: CopyValue::new(None),
            state,
            conn,
        }
    }

    /// Loads the profile for `account` (or clears it when signed out). Called
    /// by the app whenever the active account changes; a no-op when it's the
    /// one already loaded.
    pub fn reload(mut self, account: Option<Account>) {
        let key = account.as_ref().map(storage_key);
        if *self.key.peek() == key {
            return;
        }
        let generation = *self.generation.peek() + 1;
        self.generation.set(generation);
        self.key.set(key.clone());
        self.person
            .set(account.map(|a| a.user_name).unwrap_or_default());
        self.loaded.set(false);
        self.pool.set(Pool::Idle);
        self.set_profile(Profile::default());
        let Some(key) = key else { return };
        let keep = keep_days(&self.state);
        spawn(async move {
            let stored = lumara_platform::local_db::get(&key).await;
            if *self.generation.peek() != generation {
                return;
            }
            let mut profile = stored.as_deref().map(Profile::parse).unwrap_or_default();
            let before = profile.events.len();
            profile.prune(crate::time::now_unix(), keep);
            let pruned = profile.events.len() != before;
            self.set_profile(profile);
            self.loaded.set(true);
            if pruned {
                self.save();
            }
        });
    }

    fn set_profile(&mut self, p: Profile) {
        self.profile.set(p);
        let r = *self.revision.peek() + 1;
        self.revision.set(r);
    }

    /// Writes the profile to device storage (in the background).
    fn save(self) {
        let Some(key) = self.key.peek().clone() else {
            return;
        };
        let json = self.profile.peek().to_json();
        dioxus::core::spawn_forever(async move {
            lumara_platform::local_db::put(&key, &json).await;
        });
    }

    /// Changes the profile, then saves it.
    fn change(mut self, f: impl FnOnce(&mut Profile)) {
        let mut p = self.profile.peek().clone();
        f(&mut p);
        self.set_profile(p);
        self.save();
    }

    /// Records an event about `item` (a film, a show, or an episode, which is
    /// recorded against its show). Does nothing while recommendations are off
    /// or learning is paused, or for things that aren't films or shows.
    ///
    /// When `item` is a list copy without people and studios (a card), or an
    /// episode, the full title is fetched from the person's own server first:
    /// it asks about a title they just acted on, which the server already
    /// knows about, and reveals nothing more.
    pub fn record(self, item: MediaItem, kind: EventKind) {
        if !self.learning() {
            return;
        }
        let Some(server) = self.conn.server() else {
            return;
        };
        let generation = *self.generation.peek();
        dioxus::core::spawn_forever(async move {
            let Some(title) = resolve(&server, item).await else {
                return;
            };
            // Wait for the stored profile, so this doesn't get overwritten
            // by it arriving a moment later.
            for _ in 0..100 {
                if *self.loaded.peek() {
                    break;
                }
                crate::time::sleep(Duration::from_millis(50)).await;
            }
            if *self.generation.peek() != generation || !*self.loaded.peek() {
                return;
            }
            let (now, hour) = (crate::time::now_unix(), local_hour());
            self.change(|p| p.record(title, kind, now, hour));
        });
    }

    /// Recommendations are on and learning isn't paused. Only asked from
    /// event handlers and tasks, never while rendering.
    fn learning(&self) -> bool {
        enabled(&self.state) && !self.state.flag("privacy.taste_paused", false)
    }

    /// A favorite was added or removed.
    pub fn favorite_changed(self, item: MediaItem, now_favorite: bool) {
        if now_favorite {
            self.record(item, EventKind::Favorited);
        } else if self.learning() {
            let id = item.id.clone();
            self.change(|p| p.unfavorite(&id));
        }
    }

    /// The person saved (`Some(score)`) or deleted (`None`) their review.
    pub fn review_changed(self, item: MediaItem, score: Option<u8>) {
        match score {
            Some(score) => self.record(item, EventKind::Rated { score }),
            None if self.learning() => {
                let id = item.id.clone();
                self.change(|p| p.unrate(&id));
            }
            None => {}
        }
    }

    /// Forgets one title (Settings > Privacy).
    pub fn forget(self, title_id: &str) {
        let id = title_id.to_string();
        self.change(|p| p.forget(&id));
    }

    /// Erases this profile's data on this device.
    pub fn erase_profile(mut self) {
        self.set_profile(Profile::default());
        if let Some(key) = self.key.peek().clone() {
            dioxus::core::spawn_forever(async move {
                lumara_platform::local_db::delete(&key).await;
            });
        }
    }

    /// Erases taste data for every account on this device, including ones
    /// signed out of (whose documents would otherwise linger).
    pub fn erase_device(mut self) {
        self.set_profile(Profile::default());
        dioxus::core::spawn_forever(async move {
            lumara_platform::local_db::delete_prefix(KEY_PREFIX).await;
        });
    }

    /// Applies a changed "Remember for" setting at once.
    pub fn apply_keep(self) {
        if !*self.loaded.peek() {
            return;
        }
        let keep = keep_days(&self.state);
        let now = crate::time::now_unix();
        let before = self.profile.peek().events.len();
        let mut after = self.profile.peek().clone();
        after.prune(now, keep);
        if after.events.len() != before {
            self.change(|p| p.prune(now, keep));
        }
    }

    /// The personalised rows for Home, or `None` while loading. Reading this
    /// subscribes the caller to the profile and the candidates, so rows
    /// update when either changes.
    pub fn rows(self) -> Option<Rc<Rows>> {
        if !*self.loaded.read() {
            return None;
        }
        let revision = *self.revision.read();
        // The rows' component starts the fetch (`ensure_pool`) from an
        // effect: writing a signal here, during render, would loop.
        let (pool, pool_revision) = match &*self.pool.read() {
            Pool::Ready(p) => (p.clone(), *self.pool_revision.read()),
            _ => return None,
        };
        let hour = local_hour();
        let mut cache = self.cache;
        if let Some(c) = cache.read().as_ref()
            && c.revision == revision
            && c.pool_revision == pool_revision
            && lumara_taste::Daypart::from_hour(c.hour) == lumara_taste::Daypart::from_hour(hour)
        {
            return Some(c.rows.clone());
        }
        let rows = Rc::new(lumara_taste::rows(
            &self.profile.peek(),
            &pool,
            crate::time::now_unix(),
            hour,
        ));
        *cache.write() = Some(Cached {
            revision,
            pool_revision,
            hour,
            rows: rows.clone(),
        });
        Some(rows)
    }

    /// Looks a candidate up by id (for the row cards).
    pub fn candidate(self, id: &str) -> Option<MediaItem> {
        match &*self.pool.peek() {
            Pool::Ready(p) => p.iter().find(|i| i.id == id).cloned(),
            _ => None,
        }
    }

    /// Starts fetching the candidate pool if nobody has yet (once per
    /// account; call from an effect, not during render).
    pub fn ensure_pool(mut self) {
        if *self.pool.peek() != Pool::Idle {
            return;
        }
        let Some(server) = self.conn.server() else {
            return;
        };
        self.pool.set(Pool::Loading);
        let generation = *self.generation.peek();
        // Outlives the Home screen: leaving Home mid-request must not leave
        // the pool stuck at Loading.
        dioxus::core::spawn_forever(async move {
            let q = ItemQuery {
                kinds: vec![ItemKind::Movie, ItemKind::Series],
                played: Some(false),
                sort: SortOrder::Random,
                limit: POOL_SIZE,
                taste_fields: true,
                ..Default::default()
            };
            let items = server.items(&q).await.map(|p| p.items).unwrap_or_default();
            if *self.generation.peek() != generation {
                return;
            }
            self.pool.set(Pool::Ready(Rc::new(items)));
            let r = *self.pool_revision.peek() + 1;
            self.pool_revision.set(r);
        });
    }
}

/// The title an item's events belong to, with full features.
async fn resolve(server: &Server, item: MediaItem) -> Option<Title> {
    let full = match item.kind {
        ItemKind::Episode => {
            let series = item.episode.as_ref()?.series_id.clone();
            server.item(&series).await.ok()?
        }
        ItemKind::Movie | ItemKind::Series if item.people.is_empty() && item.studios.is_empty() => {
            server.item(&item.id).await.unwrap_or(item)
        }
        ItemKind::Movie | ItemKind::Series => item,
        _ => return None,
    };
    Title::from_item(&full)
}

/// Recommendations are on (rows shown, and learning unless paused).
pub fn enabled(state: &AppState) -> bool {
    state.flag("privacy.taste", true)
}

/// The "Remember for" setting in days (`None` = until erased).
fn keep_days(state: &AppState) -> Option<u32> {
    state.choice("privacy.taste_keep", "365").parse().ok()
}

/// Local hour of day (UTC where the time zone isn't known yet).
pub fn local_hour() -> u8 {
    crate::time::local_hm()
        .map(|(h, _)| h as u8)
        .unwrap_or_else(|| (crate::time::now_unix().rem_euclid(86_400) / 3600) as u8)
}

/// Deletes an account's taste profile from this device (signing out
/// forgets the account here, and its viewing with it).
pub async fn forget_account(account: &Account) {
    lumara_platform::local_db::delete(&storage_key(account)).await;
}

/// The shared taste state.
pub fn use_taste() -> Taste {
    use_context::<Taste>()
}
