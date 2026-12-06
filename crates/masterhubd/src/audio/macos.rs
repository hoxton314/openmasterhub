//! macOS audio: not implemented yet; every call fails and the widgets show no value.

use anyhow::{Result, bail};
use masterhub_core::config::{Mute, VolumeChange};

use super::{Device, Stream};

/// macOS has no per-app volume without a virtual audio driver, so there are no streams.
pub struct StreamHandle;

pub fn device_get(_d: &Device) -> Result<(f32, bool)> {
    bail!("audio is not implemented on macOS yet")
}

pub fn device_set_volume(_d: &Device, _change: VolumeChange) -> Result<()> {
    bail!("audio is not implemented on macOS yet")
}

pub fn device_set_mute(_d: &Device, _mute: Mute) -> Result<()> {
    bail!("audio is not implemented on macOS yet")
}

pub fn devices(_input: bool) -> Result<Vec<String>> {
    Ok(Vec::new())
}

pub fn streams() -> Result<Vec<Stream>> {
    bail!("per-app volume is not supported on macOS")
}

pub fn stream_set_volume(_s: &Stream, _level: f32) -> Result<()> {
    bail!("per-app volume is not supported on macOS")
}

pub fn stream_set_mute(_s: &Stream, _mute: bool) -> Result<()> {
    bail!("per-app volume is not supported on macOS")
}

pub fn process(_pid: u32) -> Option<(String, Option<u32>)> {
    None
}
