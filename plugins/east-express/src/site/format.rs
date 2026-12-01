//! Output formatting; no network or domain decisions.
use openidea_plugin::Error;
use serde_json::Value;
pub(super) fn csv_page(id: &str, page: &Value, offset: usize, limit: usize) -> Result<Value, Error> {
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(b';')
        .from_reader(page["content"].as_str().unwrap_or("").trim_start_matches('\u{feff}').as_bytes());
    let columns =
        reader.headers().map_err(|e| Error::Invalid(e.to_string()))?.iter().map(str::to_owned).collect::<Vec<_>>();
    let rows = reader
        .records()
        .map(|r| r.map(|r| r.iter().map(str::to_owned).collect::<Vec<_>>()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| Error::Invalid(e.to_string()))?;
    let end = offset.saturating_add(limit).min(rows.len());
    let selected = rows.get(offset..end).unwrap_or(&[]);
    Ok(
        serde_json::json!({"id":id,"sourceUrl":page["url"],"columns":columns,"rows":selected,"totalRows":rows.len(),"offset":offset,"returnedRows":selected.len(),"nextOffset":if end<rows.len(){Some(end)}else{None},"truncated":end<rows.len()}),
    )
}

/// Attach freshness at the API boundary, keeping cache mechanics independent of JSON layout.
pub(super) fn cached(value: super::cache::Cached) -> Result<Value, Error> {
    let mut data = value.data;
    let object = data.as_object_mut().ok_or_else(|| Error::Invalid("Ожидается объект ответа сайта.".into()))?;
    object.insert("_cache".into(), serde_json::to_value(value.freshness).map_err(|e| Error::Invalid(e.to_string()))?);
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_csv_strings_and_multiline_cells() {
        let page = serde_json::json!({"url":"source","content":"Code;Text\r\n001;\"first\nsecond\"\r\n002;next\r\n"});
        let p = csv_page("oequery_test", &page, 0, 1).unwrap();
        assert_eq!(p["rows"][0][0], "001");
        assert_eq!(p["rows"][0][1], "first\nsecond");
        assert_eq!(p["nextOffset"], 1);
    }
}
