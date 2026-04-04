#![feature(decl_macro)]
#![feature(thread_local)]

#[macro_use]
pub mod logging;
#[macro_use]
pub mod profiling;

#[cfg(feature = "overlay")]
pub mod overlay;

pub use debug_macros::{debug_condition, profile};
