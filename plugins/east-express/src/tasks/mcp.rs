use openidea_plugin::{Error, Invocation};
use serde::Deserialize;

use crate::EastExpress;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListTasksArgs {
    #[serde(default)]
    refresh: bool,
}

pub(crate) fn list_tasks(plugin: &mut EastExpress, arguments: &str, ctx: &Invocation) -> Result<String, Error> {
    let args: ListTasksArgs = serde_json::from_str(arguments).map_err(|error| Error::Invalid(error.to_string()))?;
    serde_json::to_string(&plugin.tasks.list(ctx, args.refresh)?).map_err(|e| Error::Failed(e.to_string()))
}
