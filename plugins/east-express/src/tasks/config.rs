//! Read and validate connection settings without performing network operations.
use openidea_plugin::{Error, host};
pub(super) const ENDPOINT_SETTING: &str = "tasksMcpEndpoint";
pub(super) const TOKEN_SECRET: &str = "tasks-mcp-token";
pub(super) fn endpoint() -> Result<String, Error> {
    if !host::secret_is_set(TOKEN_SECRET) {
        return Err(Error::Invalid("Сначала сохраните токен MCP задач.".into()));
    }
    let setting = host::setting_string(ENDPOINT_SETTING).unwrap_or_default();
    let url =
        url::Url::parse(setting.trim()).map_err(|_| Error::Invalid("Укажите HTTPS-эндпоинт MCP задач.".into()))?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err(Error::Invalid("Укажите HTTPS-эндпоинт MCP задач без логина, пароля и якоря.".into()));
    }
    Ok(url.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use openidea_plugin::mock::MockHost;
    #[test]
    fn rejects_credentials_fragments_and_insecure_endpoint() {
        let mock = MockHost::install().with_capabilities(&["secrets"]);
        mock.set_secret(TOKEN_SECRET, "token");
        assert!(host::secret_is_set(TOKEN_SECRET));
        for value in [
            "http://tasks.example/",
            "https://user:password@tasks.example/",
            "https://tasks.example/#token",
            "https://",
        ] {
            mock.set_setting(ENDPOINT_SETTING, &serde_json::to_string(value).unwrap());
            assert!(endpoint().is_err());
        }
        assert!(mock.requests().is_empty());
    }
}
