//! Plays audio using [cpal](https://crates.io/crates/cpal).

mod error;

use cpal::traits::{DeviceTrait, HostTrait};
use cpal::{Device, StreamConfig};
pub(crate) use error::Error;

#[cfg(target_arch = "wasm32")]
mod wasm;
#[cfg(target_arch = "wasm32")]
pub(crate) use wasm::CpalBackend;

#[cfg(not(target_arch = "wasm32"))]
mod desktop;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use desktop::CpalBackend;

pub(crate) fn default_device_and_config() -> Result<(Device, StreamConfig), Error> {
    let host = cpal::default_host();
    let device = host.default_output_device().ok_or(Error::NoDefaultOutputDevice)?;
    let config = device.default_output_config().map_err(|_| Error::NoDefaultOutputDevice)?.into();
    Ok((device, config))
}
