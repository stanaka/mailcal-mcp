pub mod error;
// The registry test includes this module tree but exercises no IDs or limits.
#[cfg_attr(test, allow(dead_code))]
pub mod ids;
#[cfg_attr(test, allow(dead_code))]
pub mod limits;
pub mod registry;
