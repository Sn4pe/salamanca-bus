//! The background thread that fetches what the open tab shows.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use crate::api::{self, Arrival, Client, Vehicle};

use super::Tab;
use super::map::Point;

/// The official map refreshes every 5 s; an unofficial client asks less often.
const POSITIONS_EVERY: Duration = Duration::from_secs(30);
const ARRIVALS_EVERY: Duration = Duration::from_secs(30);

const TRAIL_POINTS: usize = 24;

/// A stop's arrivals and when they were fetched.
pub(super) struct Fetched {
    pub(super) at: Instant,
    pub(super) arrivals: Vec<Arrival>,
}

/// What the UI wants fetched, and what the worker has fetched.
pub(super) struct Shared {
    pub(super) tab: Tab,
    pub(super) favourites: Vec<String>,
    pub(super) refresh: bool,
    pub(super) positions: Vec<Vehicle>,
    pub(super) positions_at: Option<Instant>,
    /// Where each vehicle has been since the map was opened, oldest first.
    pub(super) trails: HashMap<String, Vec<Point>>,
    pub(super) arrivals: HashMap<String, Fetched>,
    pub(super) error: Option<api::Error>,
}

/// Poisoned only if a thread panicked mid-update, and then the app is already going down.
pub(super) fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().expect("shared state lock poisoned")
}

/// Only fetches what the open tab shows, one request at a time.
pub(super) fn worker(client: &Client, shared: &Mutex<Shared>) {
    const POSITIONS: &str = "";
    let mut fetched: HashMap<String, Instant> = HashMap::new();
    loop {
        let (tab, favourites) = {
            let mut s = lock(shared);
            if std::mem::take(&mut s.refresh) {
                fetched.clear();
            }
            (s.tab, s.favourites.clone())
        };
        fetched.retain(|key, _| key == POSITIONS || favourites.contains(key));
        let due =
            |key: &str, every: Duration| fetched.get(key).is_none_or(|at| at.elapsed() >= every);
        let job = match tab {
            Tab::Map => due(POSITIONS, POSITIONS_EVERY).then(|| POSITIONS.to_owned()),
            Tab::Arrivals => favourites.into_iter().find(|id| due(id, ARRIVALS_EVERY)),
            Tab::Stops => None,
        };
        let Some(key) = job else {
            thread::sleep(Duration::from_millis(100));
            continue;
        };
        let error = if key == POSITIONS {
            client.positions().map(|vehicles| {
                let mut s = lock(shared);
                s.trails
                    .retain(|id, _| vehicles.iter().any(|v| v.id == *id));
                for v in &vehicles {
                    let trail = s.trails.entry(v.id.clone()).or_default();
                    if trail.last() != Some(&(v.lon, v.lat)) {
                        trail.push((v.lon, v.lat));
                    }
                    let extra = trail.len().saturating_sub(TRAIL_POINTS);
                    trail.drain(..extra);
                }
                s.positions = vehicles;
                s.positions_at = Some(Instant::now());
            })
        } else {
            client.arrivals(&key).map(|arrivals| {
                lock(shared).arrivals.insert(
                    key.clone(),
                    Fetched {
                        at: Instant::now(),
                        arrivals,
                    },
                );
            })
        }
        .err();
        fetched.insert(key, Instant::now());
        lock(shared).error = error;
    }
}
