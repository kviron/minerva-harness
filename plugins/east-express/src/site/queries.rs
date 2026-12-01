//! Durable delivery claims are written before POST; an unknown outcome is never replayed.
use super::model::{Query, Scope};
use super::repository::{find, hash, load, save};
use openidea_plugin::Error;

use serde_json::{Value, json};
const QUERY: &str = "https://dev.oe-it.ru/разработка:scripts:query.php";
fn bad(s: &str) -> Error {
    Error::Invalid(s.into())
}
fn parse<T: serde::de::DeserializeOwned>(v: Value) -> Result<T, Error> {
    serde_json::from_value(v).map_err(|e| bad(&e.to_string()))
}
use super::model::Operation;
pub(super) fn query_start(input: Value) -> Result<Value, Error> {
    let request_hash = hash(&input);
    let q: Query = parse(input)?;
    q.validate()?;
    let key = format!("site/query/{}", q.operation_id);
    if let Some(prior) = find(&key)? {
        if prior["hash"] != request_hash {
            return Err(bad("operationId уже использован для другого запроса."));
        }
        return Ok(prior["receipt"].clone());
    }
    let page = super::read(QUERY)?;
    q.validate_options(&super::parse::query_options(&page)?)?;
    let mut receipt = json!({"operationId":q.operation_id,"state":"unknown","message":"Исход отправки неизвестен. Не повторяйте с новым operationId."});
    save(&key, &json!({"hash":request_hash,"receipt":receipt}))?;
    let mut pairs = vec![
        ("scope".to_owned(), q.scope.kind().to_owned()),
        ("clients".into(), q.scope.clients()),
        ("clients_exclude".into(), q.excluded_clients.join(",")),
        ("revision_from".into(), q.revision_from.map(|n| n.to_string()).unwrap_or_default()),
        ("comment".into(), q.comment),
        ("query".into(), q.sql),
        ("oequery-submit".into(), "Выполнить запросы".into()),
    ];
    if let Scope::Release { releases } = q.scope {
        for r in releases {
            pairs.push((format!("releases[{r}]"), "on".into()));
        }
    }
    let body = url::form_urlencoded::Serializer::new(String::new()).extend_pairs(pairs).finish();
    if let Ok(page) = super::client::request(QUERY, Some(body)) {
        let text = page.to_string();
        let ids: std::collections::BTreeSet<_> = regex::Regex::new(r"oequery_[a-zA-Z0-9_-]+")
            .unwrap()
            .find_iter(&text)
            .map(|m| m.as_str().to_owned())
            .collect();
        if ids.len() == 1 {
            receipt = json!({"operationId":q.operation_id,"state":"submitted","id":ids.first().unwrap()});
        }
    }
    save(&key, &json!({"hash":request_hash,"receipt":receipt}))?;
    Ok(receipt)
}
pub(super) fn query_status(input: Value) -> Result<Value, Error> {
    let q: Operation = parse(input)?;
    let mut r = load(&format!("site/query/{}", q.operation_id))?["receipt"].clone();
    if let Some(id) = r["id"].as_str() {
        r["result"] = super::read(&format!("{QUERY}?oequery-ident={id}"))?;
        let status = r["result"]["status"].as_str().unwrap_or("");
        let state = if status.trim().starts_with("Завершено.") {
            "completed"
        } else if status.trim().starts_with("Завершено ") {
            "running"
        } else {
            "unknown"
        };
        r["state"] = json!(state);
    }
    Ok(r)
}
