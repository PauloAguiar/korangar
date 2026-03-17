#![feature(decl_macro)]
#![feature(thread_local)]

#[macro_use]
pub mod logging;
#[cfg(feature = "overlay")]
pub mod overlay;
#[macro_use]
pub mod profiling;

pub use debug_macros::{debug_condition, profile};
