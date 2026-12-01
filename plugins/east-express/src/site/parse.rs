//! Pure extraction of website HTML. No network, settings, storage or business decisions.
use openidea_plugin::Error;
use scraper::{Html, Selector};
use serde_json::{Value, json};
use url::Url;
fn invalid(message: &str) -> Error {
    Error::Invalid(message.into())
}
fn selector(value: &str) -> Selector {
    Selector::parse(value).unwrap()
}
pub(super) fn page(base: &Url, content_type: &str, content: String) -> Result<Value, Error> {
    let doc = Html::parse_document(&content);
    if doc.select(&selector("#dw__login")).next().is_some() {
        return Err(invalid("Вход не выполнен или нет доступа к странице."));
    }
    let text = doc
        .select(&selector(".page, main, article"))
        .next()
        .map(|e| e.text().collect::<Vec<_>>().join(" "))
        .unwrap_or_else(|| doc.root_element().text().collect::<Vec<_>>().join(" "));
    let fields: Vec<Value> = doc.select(&selector("input[name], textarea[name], select[name]")).map(|e| {
        let options: Vec<Value> = e.select(&selector("option")).map(|o| json!({"value":o.value().attr("value").unwrap_or(""),"label":o.text().collect::<String>(),"disabled":o.value().attr("disabled").is_some()})).collect();
        json!({"name":e.value().attr("name"),"value":e.value().attr("value").map(str::to_owned).unwrap_or_else(||e.text().collect()),"checked":e.value().attr("checked").is_some(),"options":options})
    }).collect();
    let links: Vec<Value> = doc
        .select(&selector("a[href]"))
        .filter_map(|e| {
            base.join(e.value().attr("href")?)
                .ok()
                .map(|u| json!({"title":e.text().collect::<String>(),"url":u.as_str()}))
        })
        .collect();
    let rows: Vec<Vec<String>> = doc
        .select(&selector("tr"))
        .map(|e| e.select(&selector("td, th")).map(|c| c.text().collect::<Vec<_>>().join(" ")).collect())
        .filter(|r: &Vec<String>| !r.is_empty())
        .collect();
    Ok(
        json!({"status":doc.select(&selector(".usermessage")).next().map(|e|e.text().collect::<Vec<_>>().join(" ")),"fields":fields,"links":links,"rows":rows,"url":base.as_str(),"contentType":content_type,"content":content,"text":text}),
    )
}

pub(super) fn search(base: &Url, query: &str, limit: usize, content: &str) -> Result<Value, Error> {
    let doc = Html::parse_document(content);
    if doc.select(&selector(".search_results, .search_quickhits, .nothing, .search-results-form")).next().is_none() {
        return Err(invalid("Формат страницы поиска OEDN изменился."));
    }
    let mut results = Vec::new();
    for block in doc.select(&selector("dl.search_results dt, ul.search_quickhits li")) {
        if let Some(link) = block.select(&selector("a.wikilink1, a.wikilink2")).next()
            && let Some(href) = link.value().attr("href")
            && let Ok(target) = base.join(href)
            && target.origin() == base.origin()
        {
            let mut snippet = String::new();
            let mut sibling = block.next_sibling();
            while let Some(node) = sibling {
                if let Some(element) = scraper::ElementRef::wrap(node) {
                    if element.value().name() == "dt" {
                        break;
                    }
                    if element.value().name() == "dd" {
                        snippet.push_str(&element.text().collect::<Vec<_>>().join(" "));
                        snippet.push(' ');
                    }
                }
                sibling = node.next_sibling();
            }
            results
                .push(json!({"title":link.text().collect::<String>(),"url":target.as_str(),"snippet":snippet.trim()}));
        }
    }
    let total = results.len();
    results.truncate(limit);
    Ok(json!({"query":query,"sourceUrl":base.as_str(),"results":results,"total":total,"truncated":total>limit}))
}

/// Decode server form names here; use cases receive typed options, never HTML controls.
pub(super) fn hotfix_options(page: &Value) -> Result<super::model::HotfixOptions, Error> {
    use super::model::{HotfixOptions, ReleaseOptions, WaveOption};
    let fields = page["fields"].as_array().ok_or_else(|| invalid("Форма ХФ недоступна."))?;
    let values = |name: &str| {
        fields
            .iter()
            .filter(|f| f["name"] == name)
            .filter_map(|f| f["value"].as_str().map(str::to_owned))
            .collect::<Vec<_>>()
    };
    let branches = fields
        .iter()
        .find(|f| f["name"] == "branch")
        .and_then(|f| f["options"].as_array())
        .ok_or_else(|| invalid("Форма ХФ изменилась."))?
        .iter()
        .filter(|v| v["disabled"] != true)
        .filter_map(|v| v["value"].as_str().map(str::to_owned))
        .collect::<Vec<_>>();
    let mut releases = Vec::new();
    for field in fields {
        if let Some(release) =
            field["name"].as_str().and_then(|n| n.strip_prefix("releases[")).and_then(|n| n.strip_suffix(']'))
        {
            let name = format!("wave_from[{release}]");
            let options = fields
                .iter()
                .find(|f| f["name"] == name)
                .and_then(|f| f["options"].as_array())
                .ok_or_else(|| invalid("Форма волн ХФ изменилась."))?;
            let mut waves = Vec::new();
            for option in options.iter().filter(|v| v["disabled"] != true) {
                let value = option["value"].as_str().ok_or_else(|| invalid("Волна без ID."))?.to_owned();
                let label = option["label"].as_str().unwrap_or("").to_owned();
                let revision_from = label
                    .split("rev:")
                    .nth(1)
                    .and_then(|s| s.chars().take_while(char::is_ascii_digit).collect::<String>().parse().ok());
                waves.push(WaveOption { value, label, revision_from });
            }
            if waves.is_empty() {
                return Err(invalid("Нет доступных волн ХФ."));
            }
            releases.push(ReleaseOptions { release: release.to_owned(), waves });
        }
    }
    let result = HotfixOptions { types: values("hf_type"), scopes: values("scope"), branches, releases };
    if result.types.is_empty() || result.scopes.is_empty() || result.branches.is_empty() || result.releases.is_empty() {
        return Err(invalid("Форма ХФ изменилась."));
    }
    Ok(result)
}

pub(super) fn query_options(page: &Value) -> Result<super::model::QueryOptions, Error> {
    let fields = page["fields"].as_array().ok_or_else(|| invalid("Форма запросов OEDN недоступна."))?;
    let scopes = fields
        .iter()
        .filter(|f| f["name"] == "scope")
        .filter_map(|f| f["value"].as_str().map(str::to_owned))
        .collect::<Vec<_>>();
    let releases = fields
        .iter()
        .filter_map(|f| {
            f["name"]
                .as_str()
                .and_then(|n| n.strip_prefix("releases["))
                .and_then(|n| n.strip_suffix(']'))
                .map(str::to_owned)
        })
        .collect::<Vec<_>>();
    if !scopes.iter().any(|s| s == "selected") || releases.is_empty() {
        return Err(invalid("Форма запросов OEDN изменилась."));
    }
    Ok(super::model::QueryOptions { scopes, releases })
}
