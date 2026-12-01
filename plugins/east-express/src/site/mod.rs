//! OE website integration. MCP is an adapter; use cases do not depend on it.
mod cache;
mod client;
mod format;
mod hotfix;
pub mod mcp;
mod model;
mod parse;
mod queries;
mod repository;
mod service;
mod sql;
mod urls;
use client::read;
pub use service::Service;
#[cfg(test)]
mod tests;
