use openidea_plugin::{Error, Invocation, McpProvider};

use crate::EastExpress;

type Handler = fn(&mut EastExpress, &str, &Invocation) -> Result<String, Error>;

include!(concat!(env!("OUT_DIR"), "/mcp_routes.rs"));

impl McpProvider for EastExpress {
    fn call(&mut self, tool: &str, arguments: &str, ctx: &Invocation) -> Result<String, Error> {
        let index = ROUTES.binary_search_by_key(&tool, |(name, _)| *name).map_err(|_| Error::NotFound(tool.into()))?;
        ROUTES[index].1(self, arguments, ctx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openidea_plugin::{ProcessOutput, mock::MockHost};

    #[test]
    fn exposes_inventory_and_dispatches_an_exact_stop_target() {
        let mock = MockHost::install().with_capabilities(&["project.read", "process:powershell"]);
        mock.on_process("powershell", |args, _| {
            let script = args.last().unwrap();
            let stdout = if script.contains("Stop-Process") {
                assert!(script.contains("Get-Process -Id 42"));
                assert!(script.contains("ProcessName -ne 'FME'"));
                ""
            } else {
                assert!(script.contains("Get-Process -Name FME,OEService,OEExecTask"));
                r#"[{"name":"FME","pid":42,"session":1,"window":false}]"#
            };
            Ok(ProcessOutput { status: Some(0), stdout: stdout.into(), stderr: String::new() })
        });
        let context = mock.invocation();
        let mut plugin = EastExpress::default();
        let inventory = plugin.call("list_processes", "{}", &context).unwrap();
        assert_eq!(serde_json::from_str::<serde_json::Value>(&inventory).unwrap()[0]["pid"], 42);
        assert!(matches!(
            plugin.call("force_stop_process", r#"{"pid":0,"executable":"FME"}"#, &context),
            Err(Error::Invalid(_))
        ));
        let result = plugin.call("force_stop_process", r#"{"pid":42,"executable":"FME"}"#, &context).unwrap();
        assert_eq!(serde_json::from_str::<serde_json::Value>(&result).unwrap()["stopped"], true);
    }
}
