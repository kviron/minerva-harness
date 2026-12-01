use std::hash::{DefaultHasher, Hash, Hasher};

use openidea_plugin::views::{Body, Button, ListItem, View, ViewEvent, Viewport, Views};
use openidea_plugin::{ContentTab, Error, Event, Invocation, Project, host};

use super::CONFIG_PATH;
use crate::EastExpress;

const RUNNING_VIEW_ID: &str = "running-clients";

const VIEW_ID: &str = "environments";

pub(super) fn render_running(result: Result<Vec<super::Process>, Error>) -> View {
    let (body, status) = match result {
        Ok(items) if items.is_empty() => (Body::Message("Процессы Восточного экспресса не найдены.".into()), None),
        Ok(items) => {
            let count = items.len();
            let rows = items
                .into_iter()
                .map(|process| {
                    let window = match process.window {
                        Some(true) => "есть\u{a0}окно".into(),
                        Some(false) => "без\u{a0}окна".into(),
                        None => format!("сеанс\u{a0}{}", process.session),
                    };
                    ListItem::new(&process.pid.to_string(), &format!("{}.exe", process.name))
                        .detail(&format!("PID\u{a0}{} · {window}", process.pid))
                })
                .collect();
            (Body::List(rows), Some(format!("Процессов: {count}")))
        }
        Err(error) => (Body::Message(error.to_string()), None),
    };
    View { toolbar: vec![Button::new("refresh", "Обновить список").icon("refresh")], body, status }
}

impl Views for EastExpress {
    fn render(&mut self, view: &str, _: Option<Viewport>, ctx: &Invocation) -> Result<View, Error> {
        if view == RUNNING_VIEW_ID {
            return Ok(render_running(self.environments.list_processes(ctx)));
        }
        if view != VIEW_ID {
            return Err(Error::NotFound(view.into()));
        }
        let project = ctx.project().ok_or("Сначала откройте проект")?;
        let mut toolbar = vec![Button::new("refresh", "Перечитать").icon("refresh")];
        let body = match self.environments.load(&project) {
            Ok(Some(registry)) if registry.environments.is_empty() => Body::Message("Окружений пока нет".into()),
            Ok(Some(registry)) => Body::List(
                registry
                    .environments
                    .iter()
                    .map(|environment| ListItem::new(&environment.id, &environment.name).icon("database"))
                    .collect(),
            ),
            Ok(None) => {
                toolbar.insert(0, Button::new("init", "Инициализировать Восточный экспресс").icon("add"));
                Body::Message("В проекте ещё нет конфигурации Восточного экспресса".into())
            }
            Err(error) => Body::Message(error.to_string()),
        };
        Ok(View { toolbar, body, status: None })
    }

    fn handle(&mut self, view: &str, event: ViewEvent, ctx: &Invocation) -> Result<(), Error> {
        if view == RUNNING_VIEW_ID {
            if matches!(event, ViewEvent::Button(id) if id == "refresh") {
                host::refresh_view(view);
            }
            return Ok(());
        }
        if view != VIEW_ID {
            return Ok(());
        }
        let project = ctx.project().ok_or("Сначала откройте проект")?;
        if let ViewEvent::Button(button) = &event {
            match button.as_str() {
                "init" => self.environments.initialize(&project)?,
                "refresh" => {}
                _ => return Ok(()),
            }
            host::refresh_view(VIEW_ID);
            return Ok(());
        }
        match event {
            ViewEvent::Activate(id) => open_environment(&project, self.environments.find(&project, &id)?),
            _ => Ok(()),
        }
    }
}

fn open_environment(project: &Project, environment: super::Environment) -> Result<(), Error> {
    let mut tab_key = DefaultHasher::new();
    (project.root()?, &environment.id).hash(&mut tab_key);
    host::open_content_tab(&ContentTab {
        key: format!("environment:{:016x}", tab_key.finish()),
        title: environment.name.clone(),
        file_name: None,
        language: Some("markdown".into()),
        content: "# Настройки окружения\n".into(),
        read_only: true,
        actions: vec![],
    })
}

pub(crate) fn refresh_on_changes(events: &[Event], ctx: &Invocation) {
    let Some(root) = ctx.project().and_then(|project| project.root().ok()) else { return };
    let root = root.replace('\\', "/");
    let path = format!("{}/{CONFIG_PATH}", root.trim_end_matches('/'));
    let is_config = |candidate: &str| {
        let candidate = candidate.replace('\\', "/");
        candidate == CONFIG_PATH || candidate == path
    };
    if events.iter().any(|event| match event {
        Event::FileSaved(saved) => is_config(saved),
        Event::FilesChanged(batch) => {
            batch.created.iter().chain(&batch.modified).chain(&batch.removed).any(|p| is_config(p))
        }
        _ => false,
    }) {
        host::refresh_view(VIEW_ID);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openidea_plugin::{FilesChanged, mock::MockHost};

    #[test]
    fn reads_external_changes_for_the_invoking_project() {
        let mock = MockHost::install().with_capabilities(&["project.read", "project.write"]);
        let context = mock.invocation();
        let mut plugin = EastExpress::default();
        let missing = plugin.render(VIEW_ID, None, &context).unwrap();
        assert!(missing.toolbar.iter().any(|button| button.id == "init"));

        mock.add_file(
            CONFIG_PATH,
            "schema_version = 1\n[[environments]]\nid = 'oe'\nname = 'OE'\nworkspace_path = 'C:/OE'\n",
        );
        let change =
            |path: &str| Event::FilesChanged(FilesChanged { modified: vec![path.into()], ..Default::default() });
        refresh_on_changes(&[change("/other/.conf/east-express.toml")], &context);
        assert!(mock.refreshed_views().is_empty());
        refresh_on_changes(&[change("/project/.conf/east-express.toml")], &context);
        assert_eq!(mock.refreshed_views(), [VIEW_ID]);

        let loaded = plugin.render(VIEW_ID, None, &context).unwrap();
        let Body::List(items) = loaded.body else { panic!("expected a list of environments") };
        assert_eq!(items[0].label, "OE");
    }
}
