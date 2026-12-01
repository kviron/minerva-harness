//! A small, process-local read cache. Delivery receipts never enter it.
use openidea_plugin::Error;
use serde::Serialize;
use serde_json::Value;
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Freshness {
    pub hit: bool,
    pub age_ms: u64,
    pub ttl_ms: u64,
}
pub(super) struct Cached {
    pub data: Value,
    pub freshness: Freshness,
}
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};
const MAX_ENTRIES: usize = 32;
const MAX_BYTES: usize = 8 * 1024 * 1024;
#[derive(Default)]
pub(super) struct Cache {
    entries: BTreeMap<String, Entry>,
    bytes: usize,
}
struct Entry {
    value: Value,
    loaded: Instant,
    size: usize,
}
impl Cache {
    pub fn clear(&mut self) {
        self.entries.clear();
        self.bytes = 0;
    }
    fn remove(&mut self, key: &str) {
        if let Some(e) = self.entries.remove(key) {
            self.bytes -= e.size;
        }
    }
    pub fn read(
        &mut self,
        key: String,
        ttl: Duration,
        refresh: bool,
        fetch: impl FnOnce() -> Result<Value, Error>,
    ) -> Result<Cached, Error> {
        if !refresh
            && let Some(e) = self.entries.get(&key)
            && e.loaded.elapsed() < ttl
        {
            return Ok(Cached {
                data: e.value.clone(),
                freshness: Freshness {
                    hit: true,
                    age_ms: e.loaded.elapsed().as_millis() as u64,
                    ttl_ms: ttl.as_millis() as u64,
                },
            });
        }
        self.remove(&key);
        let value = fetch()?;
        let size = value.to_string().len();
        if !ttl.is_zero() && size <= MAX_BYTES {
            while self.entries.len() >= MAX_ENTRIES || self.bytes + size > MAX_BYTES {
                let oldest = self.entries.iter().min_by_key(|(_, e)| e.loaded).map(|(k, _)| k.clone());
                if let Some(key) = oldest {
                    self.remove(&key);
                } else {
                    break;
                }
            }
            self.bytes += size;
            self.entries.insert(key, Entry { value: value.clone(), loaded: Instant::now(), size });
        }
        Ok(Cached { data: value, freshness: Freshness { hit: false, age_ms: 0, ttl_ms: ttl.as_millis() as u64 } })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn hits_refresh_errors_and_expiry() {
        let mut c = Cache::default();
        let ttl = Duration::from_secs(60);
        c.read("a".into(), ttl, false, || Ok(json!({"v":1}))).unwrap();
        assert!(c.read("a".into(), ttl, false, || panic!("network")).unwrap().freshness.hit);
        assert!(c.read("a".into(), ttl, true, || Err(Error::Cancelled)).is_err());
        assert!(c.entries.is_empty());
        c.read("a".into(), ttl, false, || Ok(json!({}))).unwrap();
        c.entries.get_mut("a").unwrap().loaded = Instant::now() - ttl;
        assert_eq!(c.read("a".into(), ttl, false, || Ok(json!({"v":2}))).unwrap().data["v"], 2);
    }
    #[test]
    fn bounds_entries_and_bypasses_zero_ttl() {
        let mut c = Cache::default();
        for n in 0..40 {
            c.read(n.to_string(), Duration::from_secs(60), false, || Ok(json!({}))).unwrap();
        }
        assert_eq!(c.entries.len(), MAX_ENTRIES);
        c.read("live".into(), Duration::ZERO, false, || Ok(json!({}))).unwrap();
        assert!(!c.entries.contains_key("live"));
    }
}
