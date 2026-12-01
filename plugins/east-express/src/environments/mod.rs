//! OE environments: public service and models; private storage, codecs and process backend.
mod config;
pub(crate) mod mcp;
mod model;
mod processes;
mod repository;
mod service;
mod view;
pub use config::CONFIG_PATH;
pub use model::{Contour, ContourRole, Database, Environment, Process, Registry, Release, SvnSource};
pub use service::Service;
pub(crate) use view::refresh_on_changes;
