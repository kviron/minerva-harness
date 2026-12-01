use openidea_plugin::Error;
use url::Url;
fn invalid(message: &str) -> Error {
    Error::Invalid(message.into())
}
/// Restrict reads to website pages and known read-only script parameters.
pub(super) fn page_url(address: &str) -> Result<Url, Error> {
    let mut url = Url::parse(address).map_err(|_| invalid("Некорректный адрес страницы."))?;
    if url.scheme() != "https"
        || !matches!(url.host_str(), Some("oe-it.ru" | "dev.oe-it.ru"))
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return Err(invalid("Разрешены только HTTPS-страницы oe-it.ru и dev.oe-it.ru."));
    }
    let pairs: Vec<_> = url.query_pairs().collect();
    let path = percent_path(&url);
    let search = pairs.iter().any(|(k, v)| k == "do" && v == "search")
        && pairs.iter().all(|(k, _)| matches!(k.as_ref(), "do" | "q" | "sf"))
        && pairs.iter().any(|(k, v)| k == "q" && !v.trim().is_empty());
    let hotfix = path == "/разработка:scripts:hf.php"
        && pairs.len() == 1
        && pairs[0].0 == "hfid"
        && pairs[0].1.parse::<u64>().is_ok_and(|id| id > 0);
    let result = matches!(path.as_str(), "/разработка:scripts:query.php" | "/clients-query-result.php")
        && pairs.iter().all(|(k, v)| (k == "oequery-ident" && valid_result(v)) || (k == "file" && v == "res"))
        && pairs.iter().any(|(k, v)| k == "oequery-ident" && valid_result(v))
        && pairs.len() <= 2;
    let unique =
        pairs.iter().map(|(key, _)| key.as_ref()).collect::<std::collections::BTreeSet<_>>().len() == pairs.len();
    if !unique || (!pairs.is_empty() && !search && !hotfix && !result) {
        return Err(invalid("Параметры действия не разрешены для чтения страницы."));
    }
    if path.contains("/lib/exe/") {
        return Err(invalid("Служебные обработчики сайта недоступны."));
    }
    url.set_fragment(None);
    Ok(url)
}
pub(super) fn percent_path(url: &Url) -> String {
    // URL form decoding also handles UTF-8 paths, without treating literal '+' as a space.
    url::form_urlencoded::parse(format!("p={}", url.path().replace('+', "%2B").replace('&', "%26")).as_bytes())
        .next()
        .unwrap()
        .1
        .into_owned()
}
fn valid_result(id: &str) -> bool {
    id.starts_with("oequery_")
        && id.len() <= 168
        && id.len() > 8
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

pub(super) fn query_result(id: &str, file: bool) -> Result<Url, Error> {
    if !valid_result(id) {
        return Err(invalid("Некорректный ID результата OEDN."));
    }
    let mut url = Url::parse(if file {
        "https://dev.oe-it.ru/clients-query-result.php"
    } else {
        "https://dev.oe-it.ru/разработка:scripts:query.php"
    })
    .unwrap();
    url.query_pairs_mut().append_pair("oequery-ident", id);
    if file {
        url.query_pairs_mut().append_pair("file", "res");
    }
    Ok(url)
}
