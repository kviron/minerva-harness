//! TOML decoding and schema-version validation; no file IO.
use super::model::Registry;
use openidea_plugin::Error;
use serde::Deserialize;
pub const CONFIG_PATH: &str = ".conf/east-express.toml";
pub(super) const INITIAL_CONFIG: &str = "schema_version = 1\nenvironments = []\n";
#[derive(Deserialize)]
struct Config {
    schema_version: u32,
    #[serde(flatten)]
    registry: Registry,
}

pub(super) fn parse(raw: &str) -> Result<Registry, Error> {
    let config: Config = toml::from_str(raw).map_err(|e| Error::Invalid(format!("{CONFIG_PATH}: {e}")))?;
    if config.schema_version != 1 {
        return Err(Error::Invalid(format!("{CONFIG_PATH}: неподдерживаемая версия {}", config.schema_version)));
    }
    config.registry.validate()?;
    Ok(config.registry)
}
