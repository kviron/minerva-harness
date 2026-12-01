use openidea_plugin::{Error, HttpRequest, HttpResponse, host};
use serde_json::{Value, json};

const PROTOCOL_VERSION: &str = "2025-03-26";
#[cfg(test)]
use super::config::ENDPOINT_SETTING;
use super::config::{TOKEN_SECRET, endpoint};
use super::model::TaskPage;
use super::protocol::{check_status, initialize_version};

pub(crate) fn check_connection() -> Result<(), Error> {
    let endpoint = endpoint()?;
    let session = Session::open(&endpoint)?;
    session.close();
    Ok(())
}

pub(super) fn list(endpoint: &str, limit: u32) -> Result<TaskPage, Error> {
    let session = Session::open(endpoint)?;
    let result = session.list(limit);
    session.close();
    result
}

struct Session<'a> {
    endpoint: &'a str,
    version: String,
    id: Option<String>,
}

impl<'a> Session<'a> {
    fn open(endpoint: &'a str) -> Result<Self, Error> {
        let body = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": {},
                "clientInfo": { "name": "minerva-east-express", "version": env!("CARGO_PKG_VERSION") }
            }
        });
        let mut request = HttpRequest::post(endpoint, body.to_string().into_bytes())
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream");
        request.timeout_ms = Some(3500);
        let response = fetch(request)?;
        let version = initialize_version(&response)?;
        let id = response
            .headers
            .into_iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("mcp-session-id"))
            .map(|(_, value)| value);
        Ok(Self { endpoint, version, id })
    }

    fn request(&self, body: Value) -> Result<HttpResponse, Error> {
        let mut request = HttpRequest::post(self.endpoint, body.to_string().into_bytes())
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream")
            .header("MCP-Protocol-Version", &self.version);
        if let Some(id) = &self.id {
            request = request.header("MCP-Session-Id", id);
        }
        request.timeout_ms = Some(10_000);
        let response = fetch(request)?;
        check_status(&response)?;
        Ok(response)
    }

    fn list(&self, limit: u32) -> Result<TaskPage, Error> {
        self.request(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
        let response = self.request(json!({
            "jsonrpc":"2.0", "id":2, "method":"tools/call",
            "params":{"name":"oe_ur_list","arguments":{"limit":limit}}
        }))?;
        super::protocol::task_page(&response, limit)
    }

    fn close(self) {
        if let Some(session) = &self.id {
            let close = HttpRequest {
                method: "DELETE".into(),
                url: self.endpoint.into(),
                timeout_ms: Some(750),
                ..HttpRequest::default()
            }
            .header("MCP-Session-Id", session)
            .header("MCP-Protocol-Version", &self.version);
            let _ = fetch(close);
        }
    }
}

fn fetch(mut request: HttpRequest) -> Result<HttpResponse, Error> {
    request.headers.push(("Authorization".into(), format!("Bearer {{{{secret:{TOKEN_SECRET}}}}}")));
    host::fetch(&request).map_err(|error| match error {
        Error::Denied(_) => Error::Failed("Разрешите доступ к хосту эндпоинта в настройках плагина.".into()),
        Error::Cancelled => Error::Cancelled,
        Error::Failed(detail) => Error::Failed(network_failure(&detail).into()),
        _ => Error::Failed("Не удалось выполнить HTTPS-запрос к MCP задач. Проверьте адрес и токен.".into()),
    })
}

fn network_failure(detail: &str) -> &'static str {
    let detail = detail.to_ascii_lowercase();
    if detail.contains("dns") || detail.contains("failed to lookup address") {
        "Не удалось разрешить имя MCP-сервера. Проверьте DNS и настройки VPN."
    } else if detail.contains("timed out") || detail.contains("timeout") {
        "MCP-сервер не ответил вовремя. Проверьте доступность адреса через VPN или прокси."
    } else if detail.contains("certificate") || detail.contains("tls") {
        "Не удалось установить защищённое соединение с MCP-сервером. Проверьте настройки прокси и сертификаты."
    } else {
        "Не удалось подключиться к MCP задач. Проверьте адрес, маршрут VPN и прокси Minerva."
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openidea_plugin::mock::MockHost;

    #[test]
    fn only_sends_the_saved_token_to_the_configured_endpoint() {
        let mock = MockHost::install().with_capabilities(&["secrets", "net:tasks.example"]);
        mock.set_setting(ENDPOINT_SETTING, r#""https://tasks.example/proxy/""#);
        assert!(check_connection().is_err());
        assert!(mock.requests().is_empty());

        mock.declare_secret(TOKEN_SECRET);
        mock.set_secret(TOKEN_SECRET, "test-token");
        mock.on_fetch(|request| {
            assert_eq!(request.url, "https://tasks.example/proxy/");
            assert!(request.headers.iter().any(|(key, value)| key == "Authorization" && value == "Bearer test-token"));
            Ok(HttpResponse { status: 401, ..Default::default() })
        });
        assert!(check_connection().unwrap_err().to_string().contains("HTTP 401"));
        assert_eq!(mock.requests().len(), 1);
    }

    #[test]
    fn recognizes_mcp_initialization_and_rejects_auth_errors_or_non_mcp_responses() {
        let reply = json!({
            "jsonrpc": "2.0", "id": 1,
            "result": { "protocolVersion": PROTOCOL_VERSION, "serverInfo": { "name": "tasks" }, "capabilities": {} }
        });
        for body in [reply.to_string(), format!("event: message\ndata: {reply}\n\n")] {
            let response = HttpResponse { status: 200, body: body.into_bytes(), ..Default::default() };
            assert_eq!(initialize_version(&response).unwrap(), PROTOCOL_VERSION);
        }
        for (status, body) in [(401, reply.to_string()), (403, reply.to_string()), (200, "<html>OK</html>".into())] {
            assert!(
                initialize_version(&HttpResponse { status, body: body.into_bytes(), ..Default::default() }).is_err()
            );
        }
    }
}
