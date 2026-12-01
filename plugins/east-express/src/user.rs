//! Global OE client identity managed by the plugin's Settings page.

use openidea_plugin::host;

pub const PASSWORD_SECRET: &str = "oe-user-password";

pub fn login() -> Option<String> {
    read_login("oeUserLogin")
}

pub fn oedn_login() -> Option<String> {
    read_login("oednLogin").or_else(login)
}

fn read_login(key: &str) -> Option<String> {
    host::setting_string(key).map(|value| value.trim().to_owned()).filter(|value| !value.is_empty())
}

pub fn password_is_set() -> bool {
    host::secret_is_set(PASSWORD_SECRET)
}

#[cfg(test)]
mod tests {
    use super::*;
    use openidea_plugin::mock::MockHost;

    #[test]
    fn uses_the_oe_login_until_an_oedn_login_is_set() {
        let mock = MockHost::install();
        assert_eq!(oedn_login(), None);
        mock.set_setting("oeUserLogin", r#""oe-user""#);
        mock.set_setting("oednLogin", r#""  ""#);
        assert_eq!(oedn_login().as_deref(), Some("oe-user"));
        mock.set_setting("oednLogin", r#""  oedn-user  ""#);
        assert_eq!(oedn_login().as_deref(), Some("oedn-user"));
        assert_eq!(login().as_deref(), Some("oe-user"));
    }
}
