//! Durable delivery claims are written before POST; an unknown outcome is never replayed.
use super::model::{Operation, Payload};
use super::repository::{find, hash, load, save};
use openidea_plugin::Error;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;
const HF: &str = "https://dev.oe-it.ru/разработка:scripts:hf.php";
fn bad(s: &str) -> Error {
    Error::Invalid(s.into())
}
fn parse<T: serde::de::DeserializeOwned>(v: Value) -> Result<T, Error> {
    serde_json::from_value(v).map_err(|e| bad(&e.to_string()))
}
pub(super) fn hotfix_plan(input: Value) -> Result<Value, Error> {
    if input.to_string().len() > 1000000 {
        return Err(bad("План превышает 1 MiB."));
    }
    let p: Payload = parse(input)?;
    p.validate()?;
    let options = super::parse::hotfix_options(&super::read(HF)?)?;
    p.validate_options(&options)?;
    let o = serde_json::to_value(options).map_err(|e| bad(&e.to_string()))?;
    let id = Uuid::new_v4().to_string();
    let plan = json!({"planId":id,"payload":p,"optionsHash":hash(&o)});
    let digest = hash(&plan);
    let result = json!({"planId":id,"planHash":digest,"plan":plan});
    save(&format!("site/plan/{id}"), &result)?;
    Ok(result)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Create {
    operation_id: Uuid,
    plan_id: Uuid,
    expected_plan_hash: String,
    confirmed: bool,
}
pub(super) fn hotfix_create(input: Value) -> Result<Value, Error> {
    let request_hash = hash(&input);
    let q: Create = parse(input)?;
    if !q.confirmed {
        return Err(bad("Требуется confirmed=true."));
    }
    let key = format!("site/hotfix/{}", q.operation_id);
    if let Some(prior) = find(&key)? {
        if prior["hash"] != request_hash {
            return Err(bad("operationId уже использован для других параметров."));
        }
        return Ok(prior["receipt"].clone());
    }
    let plan_key = format!("site/plan/{}", q.plan_id);
    let mut plan = load(&plan_key)?;
    if plan["planHash"] != q.expected_plan_hash || hash(&plan["plan"]) != q.expected_plan_hash {
        return Err(bad("Хеш плана не совпадает."));
    }
    if plan.get("claimedBy").is_some() {
        return Err(bad("План уже отправлялся. Проверьте исходную операцию."));
    }
    let p: Payload = parse(plan["plan"]["payload"].clone())?;
    let options = super::parse::hotfix_options(&super::read(HF)?)?;
    let o = serde_json::to_value(options).map_err(|e| bad(&e.to_string()))?;
    if hash(&o) != plan["plan"]["optionsHash"].as_str().unwrap_or("") {
        return Err(bad("Форма OEDN изменилась. Подготовьте новый план."));
    }
    let mut receipt =
        json!({"operationId":q.operation_id,"planId":q.plan_id,"state":"unknown","verification":"unknown"});
    // Claim the plan first: interrupted persistence cannot allow it to be reused under a different operation ID.
    plan["claimedBy"] = json!(q.operation_id);
    save(&plan_key, &plan)?;
    save(&key, &json!({"hash":request_hash,"receipt":receipt}))?;
    let mut pairs = vec![
        ("hf-submit".to_owned(), "Предложить".to_owned()),
        ("hf_type".into(), p.kind),
        ("worknumber".into(), p.worknumber),
        ("scope".into(), p.scope.kind().into()),
        ("clients".into(), p.scope.clients()),
        ("branch".into(), p.branch),
        ("comment".into(), p.comment),
        ("pfspu_id".into(), p.pfspu_id.map(|n| n.to_string()).unwrap_or_default()),
    ];
    for r in p.releases {
        for (k, v) in [
            ("releases", "1".into()),
            ("wave_from", r.wave_from),
            ("revision", r.revision.map(|n| n.to_string()).unwrap_or_default()),
            ("body", r.body),
        ] {
            pairs.push((format!("{k}[{}]", r.release), v));
        }
    }
    let body = url::form_urlencoded::Serializer::new(String::new()).extend_pairs(pairs).finish();
    if let Ok(page) = super::client::request(HF, Some(body)) {
        let mut addresses = vec![page["url"].as_str().unwrap_or("").to_owned()];
        let doc = scraper::Html::parse_document(page["content"].as_str().unwrap_or(""));
        let redirect =
            regex::Regex::new(r#"^\s*(?:window\.)?location(?:\.href)?\s*=\s*['"]([^'"]+)['"];?\s*$"#).unwrap();
        for script in doc.select(&scraper::Selector::parse("script").unwrap()) {
            let text = script.text().collect::<String>();
            if let Some(found) = redirect.captures(&text) {
                addresses.push(found[1].to_owned());
            }
        }
        let base = url::Url::parse(HF).unwrap();
        let mut cards = std::collections::BTreeMap::new();
        for address in addresses {
            if let Ok(url) = base.join(&address)
                && url.origin() == base.origin()
                && url.path() == base.path()
                && super::urls::page_url(url.as_str()).is_ok()
                && let Some(id) = url
                    .query_pairs()
                    .find(|(k, _)| k == "hfid")
                    .and_then(|(_, v)| v.parse::<u64>().ok())
                    .filter(|n| *n > 0)
            {
                cards.insert(id, url.to_string());
            }
        }
        if cards.len() == 1 {
            let (id, url) = cards.first_key_value().unwrap();
            receipt["id"] = json!(id);
            receipt["url"] = json!(url);
            receipt["state"] = json!("submitted");
        }
    }
    save(&key, &json!({"hash":request_hash,"receipt":receipt}))?;
    Ok(receipt)
}
pub(super) fn hotfix_status(input: Value) -> Result<Value, Error> {
    let q: Operation = parse(input)?;
    let mut r = load(&format!("site/hotfix/{}", q.operation_id))?["receipt"].clone();
    if let Some(id) = r["id"].as_u64() {
        r["card"] = super::read(&format!("{HF}?hfid={id}"))?;
    }
    Ok(r)
}
