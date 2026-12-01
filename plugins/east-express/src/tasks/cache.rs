use std::time::{Duration, Instant};

use openidea_plugin::Error;

const TTL: Duration = Duration::from_secs(60);

#[derive(Default)]
pub(super) struct Cache<T> {
    entry: Option<Entry<T>>,
}

struct Entry<T> {
    root: String,
    endpoint: String,
    loaded_at: Instant,
    page: T,
}

impl<T: Clone> Cache<T> {
    pub(super) fn load(
        &mut self,
        root: &str,
        endpoint: &str,
        refresh: bool,
        fetch: impl FnOnce() -> Result<T, Error>,
    ) -> Result<T, Error> {
        if !refresh
            && let Some(entry) = &self.entry
            && entry.root == root
            && entry.endpoint == endpoint
            && entry.loaded_at.elapsed() < TTL
        {
            return Ok(entry.page.clone());
        }

        self.entry = None;
        let page = fetch()?;
        self.entry =
            Some(Entry { root: root.into(), endpoint: endpoint.into(), loaded_at: Instant::now(), page: page.clone() });
        Ok(page)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reuses_only_fresh_data_from_the_same_project_and_endpoint() {
        let mut store = Cache::default();
        let page = json!({"count": 0, "item": []});
        assert_eq!(store.load("project", "endpoint", false, || Ok(page.clone())).unwrap(), page);
        assert_eq!(store.load("project", "endpoint", false, || panic!("unexpected fetch")).unwrap(), page);
        store.load("other", "endpoint", false, || Ok(page.clone())).unwrap();
        store.load("other", "new endpoint", false, || Ok(page.clone())).unwrap();
        store.load("other", "new endpoint", true, || Ok(page.clone())).unwrap();
        store.entry.as_mut().unwrap().loaded_at = Instant::now() - TTL;
        assert!(store.load("other", "new endpoint", false, || Err(Error::Cancelled)).is_err());
        assert!(store.entry.is_none());
    }
}
