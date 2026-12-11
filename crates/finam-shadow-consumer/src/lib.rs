//! Independent reference-only consumer. No broker write credential or order
//! route. Source/release/deployment acceptance are separate from this library.
pub mod adapter;
pub mod config;
mod contract;
pub mod journal;
pub mod reader;
pub mod runtime;
pub mod standalone;
mod strict;
pub use finam_md_gateway::digest;

#[cfg(test)]
mod tests;
