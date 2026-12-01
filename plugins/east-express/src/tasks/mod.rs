//! Production tasks: thin MCP adapter, application service, transport and a bounded read cache.
mod cache;
mod client;
mod config;
pub(crate) mod mcp;
mod model;
mod protocol;
mod service;
pub(crate) use service::Service;
