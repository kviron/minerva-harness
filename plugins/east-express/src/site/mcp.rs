use crate::EastExpress;
use openidea_plugin::{Error, Invocation};
use serde::Deserialize;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Read {
    url: String,
    #[serde(default)]
    refresh: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Search {
    #[serde(default)]
    refresh: bool,
    query: Option<String>,
    url: Option<String>,
    #[serde(default = "limit")]
    limit: usize,
}
fn limit() -> usize {
    25
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Id {
    id: u64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ResultId {
    id: String,
}
fn parse<T: serde::de::DeserializeOwned>(args: &str) -> Result<T, Error> {
    serde_json::from_str(args).map_err(|e| Error::Invalid(e.to_string()))
}
fn empty(args: &str) -> Result<(), Error> {
    let value: serde_json::Value = parse(args)?;
    if value == serde_json::json!({}) {
        Ok(())
    } else {
        Err(Error::Invalid("Ожидается пустой объект.".into()))
    }
}
pub(crate) fn site_read(plugin: &mut EastExpress, args: &str, _: &Invocation) -> Result<String, Error> {
    let q: Read = parse(args)?;
    Ok(plugin.site.read(&q.url, q.refresh)?.to_string())
}
pub(crate) fn site_search(plugin: &mut EastExpress, args: &str, _: &Invocation) -> Result<String, Error> {
    let q: Search = parse(args)?;
    let result = if let Some(query) = q.query {
        plugin.site.search(&query, q.limit, q.refresh)
    } else {
        plugin.site.search_url(
            &q.url.ok_or_else(|| Error::Invalid("Укажите query или url.".into()))?,
            q.limit,
            q.refresh,
        )
    };
    Ok(result?.to_string())
}

pub(crate) fn site_hotfix_get(plugin: &mut EastExpress, args: &str, _: &Invocation) -> Result<String, Error> {
    let q: Id = parse(args)?;
    Ok(plugin.site.hotfix_get(q.id)?.to_string())
}

pub(crate) fn site_hotfix_list(plugin: &mut EastExpress, args: &str, _: &Invocation) -> Result<String, Error> {
    empty(args)?;
    Ok(plugin.site.hotfix_list()?.to_string())
}
pub(crate) fn site_hotfix_options(plugin: &mut EastExpress, args: &str, _: &Invocation) -> Result<String, Error> {
    empty(args)?;
    Ok(plugin.site.hotfix_options()?.to_string())
}
pub(crate) fn site_connections(plugin: &mut EastExpress, args: &str, _: &Invocation) -> Result<String, Error> {
    empty(args)?;
    Ok(plugin.site.connections()?.to_string())
}
pub(crate) fn site_query_options(plugin: &mut EastExpress, args: &str, _: &Invocation) -> Result<String, Error> {
    empty(args)?;
    Ok(plugin.site.query_options()?.to_string())
}
pub(crate) fn site_query_result(plugin: &mut EastExpress, args: &str, _: &Invocation) -> Result<String, Error> {
    let q: ResultId = parse(args)?;
    Ok(plugin.site.query_result(&q.id)?.to_string())
}
pub(crate) fn site_query_file(plugin: &mut EastExpress, args: &str, _: &Invocation) -> Result<String, Error> {
    let q: ResultId = parse(args)?;
    Ok(plugin.site.query_file(&q.id)?.to_string())
}

pub(crate) fn site_hotfix_plan(plugin: &mut EastExpress, args: &str, _: &Invocation) -> Result<String, Error> {
    Ok(plugin.site.hotfix_plan(parse(args)?)?.to_string())
}

pub(crate) fn site_hotfix_create(plugin: &mut EastExpress, args: &str, _: &Invocation) -> Result<String, Error> {
    Ok(plugin.site.hotfix_create(parse(args)?)?.to_string())
}

pub(crate) fn site_hotfix_status(plugin: &mut EastExpress, args: &str, _: &Invocation) -> Result<String, Error> {
    Ok(plugin.site.hotfix_status(parse(args)?)?.to_string())
}

pub(crate) fn site_query_start(plugin: &mut EastExpress, args: &str, _: &Invocation) -> Result<String, Error> {
    Ok(plugin.site.query_start(parse(args)?)?.to_string())
}

pub(crate) fn site_query_status(plugin: &mut EastExpress, args: &str, _: &Invocation) -> Result<String, Error> {
    Ok(plugin.site.query_status(parse(args)?)?.to_string())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TextArgs {
    id: String,
    #[serde(default)]
    offset: usize,
    #[serde(default = "rows_limit")]
    limit: usize,
}
fn rows_limit() -> usize {
    100
}
pub(crate) fn site_query_text(plugin: &mut EastExpress, args: &str, _: &Invocation) -> Result<String, Error> {
    let q: TextArgs = parse(args)?;
    Ok(plugin.site.query_text(&q.id, q.offset, q.limit)?.to_string())
}
pub(crate) fn site_rdp_file(plugin: &mut EastExpress, args: &str, _: &Invocation) -> Result<String, Error> {
    Ok(plugin.site.rdp_file(&parse::<Read>(args)?.url)?.to_string())
}
