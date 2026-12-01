//! Application entry point for environment configuration and process operations.
use super::{Environment, Process, Registry, config, model::ProcessTarget, processes, repository};
use openidea_plugin::{Error, Invocation, Project};
#[derive(Default)]
pub struct Service;
impl Service {
    pub fn load(&self, project: &Project) -> Result<Option<Registry>, Error> {
        repository::read(project)?.as_deref().map(config::parse).transpose()
    }
    pub fn initialize(&self, project: &Project) -> Result<(), Error> {
        repository::initialize(project, config::INITIAL_CONFIG)
    }
    pub fn find(&self, project: &Project, id: &str) -> Result<Environment, Error> {
        let registry = self.load(project)?.ok_or_else(|| Error::NotFound(config::CONFIG_PATH.into()))?;
        registry.environments.into_iter().find(|e| e.id == id).ok_or_else(|| Error::NotFound(id.into()))
    }
    pub fn list_processes(&self, ctx: &Invocation) -> Result<Vec<Process>, Error> {
        processes::inventory(ctx)
    }
    pub fn force_stop_process(&self, ctx: &Invocation, pid: u32, executable: &str) -> Result<(), Error> {
        processes::stop(ctx, ProcessTarget::new(pid, executable)?)
    }
}
