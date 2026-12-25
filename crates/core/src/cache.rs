//! A size-capped cache that drops whatever was seen longest ago.

use std::{collections::HashMap, hash::Hash};

struct Entry<V> {
    value: V,
    bytes: usize,
    last_used: u64,
}

pub struct CappedCache<K, V> {
    entries: HashMap<K, Entry<V>>,
    bytes: usize,
    cap: usize,
}

impl<K: Hash + Eq + Clone, V> CappedCache<K, V> {
    pub fn new(cap: usize) -> Self {
        Self { entries: HashMap::new(), bytes: 0, cap }
    }

    pub fn set_cap(&mut self, cap: usize) {
        self.cap = cap;
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Looks up `key` and marks it as used at `now` (any increasing number).
    pub fn get(&mut self, key: &K, now: u64) -> Option<&V> {
        let entry = self.entries.get_mut(key)?;
        entry.last_used = now;
        Some(&entry.value)
    }

    pub fn insert(&mut self, key: K, value: V, bytes: usize, now: u64) {
        if let Some(old) = self.entries.insert(key, Entry { value, bytes, last_used: now }) {
            self.bytes -= old.bytes;
        }
        self.bytes += bytes;
    }

    /// Evicts the oldest entries until under the cap. Anything used at or after
    /// `keep_since` stays, so what is on screen is never dropped.
    pub fn trim(&mut self, keep_since: u64) -> usize {
        if self.bytes <= self.cap {
            return 0;
        }
        let mut old: Vec<_> = self
            .entries
            .iter()
            .filter(|(_, e)| e.last_used < keep_since)
            .map(|(k, e)| (e.last_used, k.clone()))
            .collect();
        old.sort_unstable_by_key(|(used, _)| *used);
        let mut evicted = 0;
        for (_, key) in old {
            if self.bytes <= self.cap {
                break;
            }
            if let Some(entry) = self.entries.remove(&key) {
                self.bytes -= entry.bytes;
                evicted += 1;
            }
        }
        evicted
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.bytes = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evicts_oldest_but_never_what_is_visible() {
        let mut cache = CappedCache::new(100);
        for (now, key) in ["a", "b", "c"].into_iter().enumerate() {
            cache.insert(key, (), 50, now as u64);
        }
        cache.get(&"a", 10);
        assert_eq!(cache.trim(10), 1);
        assert!(cache.get(&"b", 11).is_none(), "b was used longest ago");
        assert_eq!((cache.bytes(), cache.len()), (100, 2));

        cache.insert("d", (), 500, 12);
        assert_eq!(cache.trim(0), 0, "everything counts as visible");
        cache.insert("d", (), 10, 13);
        assert_eq!(cache.bytes(), 110, "replacing an entry replaces its size");
    }
}
