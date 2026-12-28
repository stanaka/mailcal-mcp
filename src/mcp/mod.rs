#[cfg_attr(test, allow(dead_code))]
pub mod contracts;
#[cfg_attr(test, allow(dead_code))]
pub mod cursor;
pub mod error;
// Individual contract tests include the entire module tree.
#[cfg_attr(test, allow(dead_code))]
pub mod ids;
#[cfg_attr(test, allow(dead_code))]
pub mod limits;
pub mod registry;
