use std::num::NonZeroU32;

use openidea_plugin::{Error, Invocation};
use serde::Deserialize;

use crate::EastExpress;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StopProcessArgs {
    pid: NonZeroU32,
    executable: String,
}

pub(crate) fn list_processes(plugin: &mut EastExpress, arguments: &str, ctx: &Invocation) -> Result<String, Error> {
    let _: EmptyArgs = serde_json::from_str(arguments).map_err(|e| Error::Invalid(e.to_string()))?;
    serde_json::to_string(&plugin.environments.list_processes(ctx)?).map_err(|error| Error::Failed(error.to_string()))
}

pub(crate) fn force_stop_process(plugin: &mut EastExpress, arguments: &str, ctx: &Invocation) -> Result<String, Error> {
    let args: StopProcessArgs = serde_json::from_str(arguments).map_err(|error| Error::Invalid(error.to_string()))?;
    plugin.environments.force_stop_process(ctx, args.pid.get(), &args.executable)?;
    Ok(serde_json::json!({ "pid": args.pid.get(), "stopped": true }).to_string())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EmptyArgs {}
