//! Application entry point: read policy and cache invalidation around use cases.
use super::{cache::Cache, client, urls};
use openidea_plugin::Error;
use serde_json::Value;
use std::time::Duration;
#[derive(Default)]
pub struct Service {
    cache: Cache,
    client: client::Client,
    identity: Option<(Option<String>, bool)>,
}
impl Service {
    pub fn invalidate(&mut self) {
        self.cache.clear();
        self.client = client::Client::default();
        self.identity = None;
    }
    fn identity(&mut self) {
        let identity = (crate::user::oedn_login(), crate::user::password_is_set());
        if self.identity.as_ref() != Some(&identity) {
            self.invalidate();
            self.identity = Some(identity);
        }
    }
    pub fn read(&mut self, address: &str, refresh: bool) -> Result<Value, Error> {
        if refresh {
            self.invalidate();
        }
        self.identity();
        let mut url = urls::page_url(address)?;
        let mut pairs = url.query_pairs().map(|(k, v)| (k.into_owned(), v.into_owned())).collect::<Vec<_>>();
        if !pairs.is_empty() {
            pairs.sort();
            url.set_query(None);
            url.query_pairs_mut().extend_pairs(pairs);
        }
        if url.host_str() == Some("dev.oe-it.ru")
            && (crate::user::oedn_login().is_none() || !crate::user::password_is_set())
        {
            self.invalidate();
            return Err(Error::Invalid("Сохраните логин и пароль OE.".into()));
        }
        let ttl = if url.query_pairs().any(|(k, _)| k == "oequery-ident") {
            0
        } else if url.query_pairs().any(|(k, _)| k == "do") {
            15
        } else if url.path().contains("clients-connections") {
            3
        } else if url.query_pairs().any(|(k, _)| k == "hfid") {
            5
        } else if url.path().contains("scripts") {
            30
        } else {
            60
        };
        let client = &mut self.client;
        let cached = self.cache.read(url.to_string(), Duration::from_secs(ttl), refresh, || client.read(url.as_str()));
        self.finish_read(cached)
    }
    fn finish_read(&mut self, cached: Result<super::cache::Cached, Error>) -> Result<Value, Error> {
        let result = cached.and_then(super::format::cached);
        if result.is_err() {
            self.invalidate();
        }
        result
    }
    pub fn search(&mut self, query: &str, limit: usize, refresh: bool) -> Result<Value, Error> {
        if query.trim().is_empty() || query.len() > 1200 || !(1..=100).contains(&limit) {
            return Err(Error::Invalid("Укажите query и limit от 1 до 100.".into()));
        }
        let mut url = url::Url::parse("https://dev.oe-it.ru/doku.php").unwrap();
        url.query_pairs_mut().append_pair("do", "search").append_pair("q", query);
        let page = self.read(url.as_str(), refresh)?;
        let mut result = super::parse::search(&url, query, limit, page["content"].as_str().unwrap_or(""))?;
        result["_cache"] = page["_cache"].clone();
        Ok(result)
    }

    pub fn search_url(&mut self, address: &str, limit: usize, refresh: bool) -> Result<Value, Error> {
        let url = urls::page_url(address)?;
        if url.host_str() != Some("dev.oe-it.ru") {
            return Err(Error::Invalid("Адрес поиска должен указывать на dev.oe-it.ru.".into()));
        }
        let query = url
            .query_pairs()
            .find(|(k, _)| k == "q")
            .map(|(_, v)| v.into_owned())
            .ok_or_else(|| Error::Invalid("В адресе нет запроса q.".into()))?;
        self.search(&query, limit, refresh)
    }
    pub fn hotfix_get(&mut self, id: u64) -> Result<Value, Error> {
        if id == 0 {
            return Err(Error::Invalid("ID должен быть положительным.".into()));
        }
        self.read(&format!("https://dev.oe-it.ru/разработка:scripts:hf.php?hfid={id}"), false)
    }
    pub fn hotfix_list(&mut self) -> Result<Value, Error> {
        self.read("https://dev.oe-it.ru/разработка:scripts:hf-list.php", false)
    }
    pub fn hotfix_options(&mut self) -> Result<Value, Error> {
        let mut page = self.read("https://dev.oe-it.ru/разработка:scripts:hf.php", false)?;
        page["options"] =
            serde_json::to_value(super::parse::hotfix_options(&page)?).map_err(|e| Error::Invalid(e.to_string()))?;
        Ok(page)
    }
    pub fn connections(&mut self) -> Result<Value, Error> {
        self.read("https://dev.oe-it.ru/клиенты:clients-connections.php", false)
    }
    pub fn query_options(&mut self) -> Result<Value, Error> {
        let mut page = self.read("https://dev.oe-it.ru/разработка:scripts:query.php", false)?;
        page["options"] =
            serde_json::to_value(super::parse::query_options(&page)?).map_err(|e| Error::Invalid(e.to_string()))?;
        Ok(page)
    }
    pub fn hotfix_plan(&mut self, input: Value) -> Result<Value, Error> {
        super::hotfix::hotfix_plan(input)
    }
    pub fn hotfix_create(&mut self, input: Value) -> Result<Value, Error> {
        self.invalidate();
        super::hotfix::hotfix_create(input)
    }
    pub fn hotfix_status(&mut self, input: Value) -> Result<Value, Error> {
        super::hotfix::hotfix_status(input)
    }
    pub fn query_start(&mut self, input: Value) -> Result<Value, Error> {
        self.invalidate();
        super::queries::query_start(input)
    }
    pub fn query_status(&mut self, input: Value) -> Result<Value, Error> {
        super::queries::query_status(input)
    }
    pub fn rdp_file(&mut self, address: &str) -> Result<Value, Error> {
        client::rdp_file(address)
    }
    pub fn query_result(&mut self, id: &str) -> Result<Value, Error> {
        self.read(urls::query_result(id, false)?.as_str(), false)
    }
    pub fn query_file(&mut self, id: &str) -> Result<Value, Error> {
        let status = self.query_result(id)?;
        if !status["status"].as_str().unwrap_or("").trim().starts_with("Завершено.") {
            return Err(Error::Invalid("Запрос ещё не завершён. Проверьте статус позднее.".into()));
        }
        let url = urls::query_result(id, true)?;
        let client = &mut self.client;
        let cached = self.cache.read(url.to_string(), Duration::from_secs(300), false, || client.read(url.as_str()));
        self.finish_read(cached)
    }
    pub fn query_text(&mut self, id: &str, offset: usize, limit: usize) -> Result<Value, Error> {
        if limit == 0 || limit > 500 || offset > 1000000 {
            return Err(Error::Invalid("Некорректная страница CSV.".into()));
        }
        let page = self.query_file(id)?;
        let mut result = super::format::csv_page(id, &page, offset, limit)?;
        result["_cache"] = page["_cache"].clone();
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openidea_plugin::{HttpResponse, mock::MockHost};
    fn host() -> (MockHost, std::rc::Rc<std::cell::Cell<usize>>) {
        let mock = MockHost::install().with_capabilities(&["secrets", "net:dev.oe-it.ru"]);
        mock.set_setting("oeUserLogin", r#""user""#);
        mock.set_secret("oe-user-password", "hidden");
        let count = std::rc::Rc::new(std::cell::Cell::new(0));
        let calls = count.clone();
        mock.on_fetch(move |request| {
            calls.set(calls.get() + 1);
            if request.url.contains("query.php") {
                assert!(!request.headers.iter().any(|(k, _)| k == "X-OpenIDEA-Form-Secrets"));
            }
            Ok(HttpResponse { status: 200, headers: vec![], body: b"<main>content</main>".to_vec() })
        });
        (mock, count)
    }
    #[test]
    fn caches_reads_reuses_login_and_refreshes_identity() {
        let (mock, count) = host();
        let mut s = Service::default();
        s.read("https://dev.oe-it.ru/a", false).unwrap();
        assert_eq!(count.get(), 3);
        assert_eq!(s.read("https://dev.oe-it.ru/a", false).unwrap()["_cache"]["hit"], true);
        assert_eq!(count.get(), 3);
        s.read("https://dev.oe-it.ru/b", false).unwrap();
        assert_eq!(count.get(), 4);
        s.read("https://dev.oe-it.ru/a", true).unwrap();
        assert_eq!(count.get(), 7);
        mock.set_setting("oeUserLogin", r#""other""#);
        s.read("https://dev.oe-it.ru/a", false).unwrap();
        assert_eq!(count.get(), 10);
        s.invalidate();
        s.read("https://dev.oe-it.ru/a", false).unwrap();
        assert_eq!(count.get(), 13);
    }
    #[test]
    fn live_results_bypass_cache_and_commands_invalidate() {
        let (_mock, count) = host();
        let mut s = Service::default();
        s.read("https://dev.oe-it.ru/разработка:scripts:query.php?oequery-ident=oequery_test", false).unwrap();
        s.read("https://dev.oe-it.ru/разработка:scripts:query.php?oequery-ident=oequery_test", false).unwrap();
        assert_eq!(count.get(), 4);
        s.read("https://dev.oe-it.ru/a", false).unwrap();
        assert!(s.query_start(serde_json::json!({})).is_err());
        s.read("https://dev.oe-it.ru/a", false).unwrap();
        assert_eq!(count.get(), 8);
    }
    #[test]
    fn canonical_query_keys_share_the_same_read() {
        let (_mock, count) = host();
        let mut s = Service::default();
        s.read("https://dev.oe-it.ru/doku.php?do=search&q=word", false).unwrap();
        assert_eq!(s.read("https://dev.oe-it.ru/doku.php?q=word&do=search", false).unwrap()["_cache"]["hit"], true);
        assert_eq!(count.get(), 3);
    }
    #[test]
    fn removing_credentials_never_returns_cached_protected_data() {
        let (mock, count) = host();
        let mut s = Service::default();
        s.read("https://dev.oe-it.ru/a", false).unwrap();
        openidea_plugin::host::secret_delete("oe-user-password").unwrap();
        assert!(s.read("https://dev.oe-it.ru/a", false).is_err());
        assert_eq!(count.get(), 3);
        mock.set_secret("oe-user-password", "new");
        s.read("https://dev.oe-it.ru/a", false).unwrap();
        assert_eq!(count.get(), 6);
    }
}
