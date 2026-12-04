//! Independent reference-only consumer. No broker write credential or order
//! route. Source/release/deployment acceptance are separate from this library.
pub mod adapter;
mod contract;
pub mod journal;
mod strict;
pub use finam_md_gateway::digest;

#[cfg(test)]
mod tests;
