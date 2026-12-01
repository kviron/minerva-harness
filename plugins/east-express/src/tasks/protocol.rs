use super::model::TaskPage;
use openidea_plugin::{Error, HttpResponse};
use serde_json::Value;
pub(super) fn check_status(response: &HttpResponse) -> Result<(), Error> {
    match response.status {
        401 => return Err(Error::Invalid("Сервер отклонил токен (HTTP 401).".into())),
        403 => return Err(Error::Invalid("Сервер отказал в доступе (HTTP 403). Проверьте права токена.".into())),
        200..=299 => {}
        status => return Err(Error::Invalid(format!("MCP задач вернул HTTP {status}."))),
    }
    Ok(())
}

fn rpc_result(response: &HttpResponse, id: u32) -> Option<Value> {
    let text = response.text();
    let messages = std::iter::once(text.as_str()).chain(text.lines().filter_map(|line| line.strip_prefix("data:")));
    messages
        .filter_map(|message| serde_json::from_str::<Value>(message).ok())
        .find(|message| message["jsonrpc"] == "2.0" && message["id"] == id && message.get("error").is_none())?
        .get_mut("result")
        .map(Value::take)
}

pub(super) fn initialize_version(response: &HttpResponse) -> Result<String, Error> {
    check_status(response)?;
    if let Some(result) = rpc_result(response, 1)
        && let Some(version) = result["protocolVersion"].as_str()
        && result["serverInfo"]["name"].is_string()
        && result["capabilities"].is_object()
    {
        return Ok(version.into());
    }
    Err(Error::Invalid("Сервер не вернул успешный ответ инициализации MCP.".into()))
}

pub(super) fn task_page(response: &HttpResponse, limit: u32) -> Result<TaskPage, Error> {
    let result = rpc_result(response, 2).ok_or_else(invalid_tasks)?;
    if result["isError"] == true {
        return Err(invalid_tasks());
    }
    let page = match result.get("structuredContent") {
        Some(value) => value.clone(),
        None => {
            let content = result["content"].as_array().ok_or_else(invalid_tasks)?;
            let text = content
                .iter()
                .filter(|item| item["type"] == "text")
                .filter_map(|item| item["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n");
            serde_json::from_str(&text).map_err(|_| invalid_tasks())?
        }
    };
    TaskPage::from_remote(page, limit)
}
fn invalid_tasks() -> Error {
    Error::Invalid("MCP задач вернул ошибку или неполный список задач.".into())
}
