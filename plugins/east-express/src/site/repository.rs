//! Persistent plans and delivery receipts. This is authoritative state, never a TTL cache.
use openidea_plugin::{Error, host::storage};
use serde_json::Value;
use sha2::{Digest, Sha256};
fn bad(s: &str) -> Error {
    Error::Invalid(s.into())
}
pub(super) fn hash(v: &Value) -> String {
    format!("{:x}", Sha256::digest(v.to_string().as_bytes()))
}
pub(super) fn load(key: &str) -> Result<Value, Error> {
    let raw = storage::get(key)?.ok_or_else(|| bad("Операция или план не найдены."))?;
    serde_json::from_str(&raw).map_err(|_| bad("Повреждено хранилище операций."))
}
pub(super) fn save(key: &str, value: &Value) -> Result<(), Error> {
    storage::set(key, &value.to_string())
}
pub(super) fn find(key: &str) -> Result<Option<Value>, Error> {
    storage::get(key)?
        .map(|raw| serde_json::from_str(&raw).map_err(|_| bad("Повреждено хранилище операций.")))
        .transpose()
}
