//! Project-file persistence. Existing configuration is never replaced by initialization.
use super::config::CONFIG_PATH;
use openidea_plugin::{Error, Project};
pub(super) fn initialize(project: &Project, initial: &str) -> Result<(), Error> {
    if !project.exists(CONFIG_PATH)? {
        project.write_file(CONFIG_PATH, initial)?;
    }
    Ok(())
}
pub(super) fn read(project: &Project) -> Result<Option<String>, Error> {
    let path = CONFIG_PATH;
    match project.read_bytes(path) {
        Ok(bytes) => String::from_utf8(bytes).map(Some).map_err(|error| Error::Invalid(format!("{path}: {error}"))),
        Err(Error::NotFound(_)) => Ok(None),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Service, config::INITIAL_CONFIG};
    use super::*;
    fn load(project: &Project) -> Result<Option<super::super::Registry>, Error> {
        Service.load(project)
    }
    fn init(project: &Project) -> Result<(), Error> {
        initialize(project, INITIAL_CONFIG)
    }
    use openidea_plugin::mock::MockHost;

    #[test]
    fn initializes_once_and_preserves_even_a_malformed_existing_config() {
        let mock = MockHost::install().with_capabilities(&["project.read", "project.write"]);
        let project = mock.invocation().project().unwrap();
        assert!(load(&project).unwrap().is_none());
        init(&project).unwrap();
        assert!(load(&project).unwrap().unwrap().environments.is_empty());
        assert!(!project.exists(".conf/.gitignore").unwrap());

        project.write_file(CONFIG_PATH, "schema_version = 2\nenvironments = []\n").unwrap();
        init(&project).unwrap();
        assert!(matches!(load(&project), Err(Error::Invalid(_))));
        assert!(project.read_file(CONFIG_PATH).unwrap().contains("schema_version = 2"));
    }
}
