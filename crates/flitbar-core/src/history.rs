use std::collections::HashMap;

use serde::{Deserialize, Serialize};

const HALF_LIFE_SECS: f64 = 14.0 * 24.0 * 3600.0;
const MAX_QUERIES: usize = 500;

/// How often something was used, where every use counts half as much after two weeks.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
struct Usage {
    weight: f64,
    at: u64,
}

impl Usage {
    fn now(self, now: u64) -> f64 {
        self.weight * 0.5_f64.powf(now.saturating_sub(self.at) as f64 / HALF_LIFE_SECS)
    }

    fn add(&mut self, now: u64) {
        *self = Self { weight: self.now(now) + 1.0, at: now };
    }
}

/// What the user opened, and which result they picked for which query.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct History {
    used: HashMap<String, Usage>,
    picks: HashMap<String, HashMap<String, Usage>>,
}

impl History {
    pub fn from_json(text: &str) -> Self {
        serde_json::from_str(text).unwrap_or_default()
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    pub fn record(&mut self, query: &str, id: &str, now: u64) {
        self.used.entry(id.to_owned()).or_default().add(now);
        let query = normalize(query);
        if query.is_empty() {
            return;
        }
        self.picks.entry(query).or_default().entry(id.to_owned()).or_default().add(now);
        if self.picks.len() > MAX_QUERIES {
            let newest = |picks: &HashMap<String, Usage>| picks.values().map(|usage| usage.at).max();
            if let Some(oldest) =
                self.picks.iter().min_by_key(|(_, picks)| newest(picks)).map(|(query, _)| query.clone())
            {
                self.picks.remove(&oldest);
            }
        }
    }

    /// Points on top of the match score. A pick for this very query outweighs general use.
    pub fn bonus(&self, query: &str, id: &str, now: u64) -> i32 {
        let general = self.used.get(id).map_or(0.0, |usage| (1.0 + usage.now(now)).log2() * 12.0).min(60.0);
        let learned = self.picks.get(&normalize(query)).and_then(|picks| picks.get(id));
        let learned = learned.map_or(0.0, |usage| (1.0 + usage.now(now)).log2() * 80.0).min(240.0);
        (general + learned) as i32
    }

    /// Most used first.
    pub fn favourites(&self, now: u64) -> Vec<&str> {
        let mut ids: Vec<_> = self.used.iter().map(|(id, usage)| (usage.now(now), id.as_str())).collect();
        ids.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(b.1)));
        ids.into_iter().map(|(_, id)| id).collect()
    }
}

fn normalize(query: &str) -> String {
    query.trim().to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = 24 * 3600;

    #[test]
    fn a_pick_is_remembered_for_its_query() {
        let mut history = History::default();
        history.record("Te ", "terminal", DAY);
        assert!(history.bonus("te", "terminal", DAY) > history.bonus("x", "terminal", DAY));
        assert_eq!(history.bonus("te", "teams", DAY), 0);
    }

    #[test]
    fn old_habits_fade() {
        let mut history = History::default();
        for _ in 0..4 {
            history.record("", "old", 0);
        }
        history.record("", "new", 60 * DAY);
        assert_eq!(history.favourites(60 * DAY), ["new", "old"]);
    }

    #[test]
    fn survives_a_round_trip_and_garbage() {
        let mut history = History::default();
        history.record("co", "code", DAY);
        let restored = History::from_json(&history.to_json());
        assert_eq!(restored.bonus("co", "code", DAY), history.bonus("co", "code", DAY));
        assert!(History::from_json("not json").favourites(0).is_empty());
    }

    #[test]
    fn the_query_memory_stays_bounded() {
        let mut history = History::default();
        for n in 0..(MAX_QUERIES as u64 + 20) {
            history.record(&format!("q{n}"), "app", n);
        }
        assert_eq!(history.picks.len(), MAX_QUERIES);
        assert!(!history.picks.contains_key("q0"));
    }
}
