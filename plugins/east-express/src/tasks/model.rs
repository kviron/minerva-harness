//! Typed task summaries preserve provider-specific fields without weakening core IDs.
use openidea_plugin::Error;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::num::NonZeroU64;
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct TaskPage {
    pub count: usize,
    #[serde(default)]
    pub item: Vec<TaskSummary>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct TaskSummary {
    pub id: NonZeroU64,
    pub subject: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}
impl TaskPage {
    pub(super) fn from_remote(value: Value, limit: u32) -> Result<Self, Error> {
        let page: Self =
            serde_json::from_value(value).map_err(|_| Error::Invalid("Неверный формат списка задач.".into()))?;
        if page.count != page.item.len() || page.item.len() > limit as usize {
            return Err(Error::Invalid("MCP задач вернул неполный список задач.".into()));
        }
        Ok(page)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_extra_fields_and_rejects_invalid_core_fields() {
        let raw = serde_json::json!({"count":1,"item":[{"id":42,"subject":"Task","state":"open"}],"cursor":"next"});
        assert_eq!(serde_json::to_value(TaskPage::from_remote(raw.clone(), 20).unwrap()).unwrap(), raw);
        assert!(TaskPage::from_remote(serde_json::json!({"count":1,"item":[{"id":0,"subject":"Task"}]}), 20).is_err());
        assert!(TaskPage::from_remote(serde_json::json!({"count":2,"item":[]}), 20).is_err());
    }
}
