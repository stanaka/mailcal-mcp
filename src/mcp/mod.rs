pub mod error;
// The registry test includes this module tree but exercises no IDs.
#[cfg_attr(test, allow(dead_code))]
pub mod ids;
pub mod registry;
