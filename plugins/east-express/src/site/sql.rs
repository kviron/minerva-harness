//! Conservative lexical SELECT policy. Does not prove database functions are side-effect free.
use openidea_plugin::Error;
use regex::Regex;
use std::sync::LazyLock;
fn bad(s: &str) -> Error {
    Error::Invalid(s.into())
}
pub(super) fn validate_select(sql: &str) -> Result<(), Error> {
    if sql.contains(['$', '\\']) {
        return Err(bad("Dollar quotes и backslash SQL escapes не поддерживаются."));
    }
    static STRINGS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"(?s)'(?:''|[^'])*'|"(?:""|[^"])*"|--[^\r\n]*|/\*.*?\*/"#).unwrap());
    let stripped = STRINGS.replace_all(sql, " ");
    let trimmed = stripped.trim();
    let shape = trimmed.strip_suffix(';').unwrap_or(trimmed).trim();
    static SELECT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^select\b").unwrap());
    static FORBIDDEN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i);|\b(insert|update|delete|merge|into|copy|create|alter|drop|truncate|call|do|grant|revoke|lock|set|reset|vacuum|analyze)\b").unwrap()
    });
    if !SELECT.is_match(shape) || FORBIDDEN.is_match(shape) {
        return Err(bad("Разрешён один SELECT без изменения данных."));
    }
    Ok(())
}
