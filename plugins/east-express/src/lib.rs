use openidea_plugin::{Error, Invocation, NotificationLevel, Plugin, host, register_plugin};

#[derive(Default)]
pub struct EastExpress;

impl Plugin for EastExpress {
    fn run_command(&mut self, id: &str, _: &Invocation, _: Option<&str>) -> Result<Option<String>, Error> {
        match id {
            "about" => {
                host::notify(
                    NotificationLevel::Info,
                    "Восточный экспресс",
                    concat!("Версия ", env!("CARGO_PKG_VERSION")),
                );
                Ok(None)
            }
            _ => Err(format!("Неизвестная команда: {id}").into()),
        }
    }
}

register_plugin!(EastExpress);

#[cfg(test)]
mod tests {
    use super::*;
    use openidea_plugin::mock::MockHost;

    #[test]
    fn about_shows_version_without_an_open_editor() {
        let host = MockHost::install();
        EastExpress.run_command("about", &host.invocation(), None).unwrap();
        let notifications = host.notifications();
        assert_eq!(notifications.len(), 1);
        assert_eq!(notifications[0].title, "Восточный экспресс");
        assert_eq!(notifications[0].body, concat!("Версия ", env!("CARGO_PKG_VERSION")));
    }
}
