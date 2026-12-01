//! Application entry point for task reads and connection checks.
use super::{cache::Cache, client, config, model::TaskPage};
use openidea_plugin::{Error, Invocation};
#[derive(Default)]
pub(crate) struct Service {
    cache: Cache<TaskPage>,
}
impl Service {
    pub fn invalidate(&mut self) {
        self.cache = Cache::default();
    }
    pub fn check_connection(&mut self) -> Result<(), Error> {
        self.invalidate();
        client::check_connection()
    }
    pub fn list(&mut self, ctx: &Invocation, refresh: bool) -> Result<TaskPage, Error> {
        let root = ctx.project().ok_or("Откройте проект для чтения задач.")?.root()?;
        let endpoint = match config::endpoint() {
            Ok(value) => value,
            Err(error) => {
                self.invalidate();
                return Err(error);
            }
        };
        self.cache.load(&root, &endpoint, refresh, || client::list(&endpoint, 20))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openidea_plugin::{HttpResponse, mock::MockHost};
    #[test]
    fn caches_only_valid_reads_and_invalidates_on_check_or_missing_token() {
        let mock = MockHost::install().with_capabilities(&["project.read", "secrets", "net:tasks.example"]);
        mock.set_setting("tasksMcpEndpoint", r#""https://tasks.example/proxy/""#);
        mock.set_secret("tasks-mcp-token", "token");
        mock.on_fetch(|request|{let msg:serde_json::Value=serde_json::from_slice(request.body.as_ref().unwrap()).unwrap();let reply=match msg["method"].as_str().unwrap(){"initialize"=>serde_json::json!({"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-03-26","serverInfo":{"name":"tasks"},"capabilities":{}}}),"tools/call"=>serde_json::json!({"jsonrpc":"2.0","id":2,"result":{"structuredContent":{"count":1,"item":[{"id":42,"subject":"Task","extra":"kept"}]}}}),_=>serde_json::json!({})};Ok(HttpResponse{status:200,body:reply.to_string().into_bytes(),..Default::default()})});
        let ctx = mock.invocation();
        let mut service = Service::default();
        assert_eq!(service.list(&ctx, false).unwrap().count, 1);
        assert_eq!(mock.requests().len(), 3);
        assert_eq!(service.list(&ctx, false).unwrap().item[0].extra["extra"], "kept");
        assert_eq!(mock.requests().len(), 3);
        service.check_connection().unwrap();
        assert_eq!(mock.requests().len(), 4);
        service.list(&ctx, false).unwrap();
        assert_eq!(mock.requests().len(), 7);
        openidea_plugin::host::secret_delete("tasks-mcp-token").unwrap();
        assert!(service.list(&ctx, false).is_err());
        assert_eq!(mock.requests().len(), 7);
        mock.set_secret("tasks-mcp-token", "new");
        service.list(&ctx, false).unwrap();
        assert_eq!(mock.requests().len(), 10);
    }
}
