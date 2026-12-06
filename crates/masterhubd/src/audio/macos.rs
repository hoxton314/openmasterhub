//! macOS audio through CoreAudio: volume and mute of output and input devices. Per-app volume
//! needs a virtual audio driver, so there are no app streams and app targets fail.

use std::ffi::c_void;
use std::mem::size_of;
use std::ptr::NonNull;

use anyhow::{Result, bail};
use masterhub_core::config::{Mute, VolumeChange};
use objc2_core_audio::{
    AudioObjectGetPropertyData, AudioObjectGetPropertyDataSize, AudioObjectHasProperty, AudioObjectID,
    AudioObjectPropertyAddress, AudioObjectPropertyScope, AudioObjectPropertySelector, AudioObjectSetPropertyData,
    kAudioDevicePropertyMute, kAudioDevicePropertyStreams, kAudioDevicePropertyVolumeScalar,
    kAudioHardwarePropertyDefaultInputDevice, kAudioHardwarePropertyDefaultOutputDevice, kAudioHardwarePropertyDevices,
    kAudioObjectPropertyElementMain, kAudioObjectPropertyName, kAudioObjectPropertyScopeGlobal,
    kAudioObjectPropertyScopeInput, kAudioObjectPropertyScopeOutput, kAudioObjectSystemObject,
};
use objc2_core_foundation::{CFRetained, CFString};

use super::{Device, Stream, pick};

/// macOS has no per-app volume without a virtual audio driver, so there are no streams.
pub struct StreamHandle;

fn scope(input: bool) -> AudioObjectPropertyScope {
    if input { kAudioObjectPropertyScopeInput } else { kAudioObjectPropertyScopeOutput }
}

fn address(selector: AudioObjectPropertySelector, scope: AudioObjectPropertyScope, element: u32) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress { mSelector: selector, mScope: scope, mElement: element }
}

fn has(object: AudioObjectID, addr: AudioObjectPropertyAddress) -> bool {
    // SAFETY: the address is a valid local.
    unsafe { AudioObjectHasProperty(object, NonNull::from(&addr)) }
}

/// Read a fixed-size property.
fn get<T: Copy>(object: AudioObjectID, addr: AudioObjectPropertyAddress, mut value: T) -> Result<T> {
    let mut size = size_of::<T>() as u32;
    // SAFETY: `value` is valid for `size` bytes and CoreAudio writes at most that many.
    let status = unsafe {
        AudioObjectGetPropertyData(object, NonNull::from(&addr), 0, std::ptr::null(), NonNull::from(&mut size), NonNull::from(&mut value).cast())
    };
    if status != 0 {
        bail!("CoreAudio property {:#x}: error {status}", addr.mSelector);
    }
    Ok(value)
}

fn set<T: Copy>(object: AudioObjectID, addr: AudioObjectPropertyAddress, value: T) -> Result<()> {
    // SAFETY: `value` is valid for its size.
    let status = unsafe {
        AudioObjectSetPropertyData(object, NonNull::from(&addr), 0, std::ptr::null(), size_of::<T>() as u32, NonNull::from(&value).cast::<c_void>())
    };
    if status != 0 {
        bail!("CoreAudio property {:#x}: error {status}", addr.mSelector);
    }
    Ok(())
}

/// All audio devices.
fn all_devices() -> Result<Vec<AudioObjectID>> {
    let addr = address(kAudioHardwarePropertyDevices, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain);
    let system = kAudioObjectSystemObject as AudioObjectID;
    let mut size = 0u32;
    // SAFETY: valid address and out-pointer.
    let status = unsafe { AudioObjectGetPropertyDataSize(system, NonNull::from(&addr), 0, std::ptr::null(), NonNull::from(&mut size)) };
    if status != 0 {
        bail!("listing audio devices: error {status}");
    }
    let mut ids = vec![0 as AudioObjectID; size as usize / size_of::<AudioObjectID>()];
    let mut size = (ids.len() * size_of::<AudioObjectID>()) as u32;
    // SAFETY: `ids` holds `size` bytes.
    let status = unsafe {
        AudioObjectGetPropertyData(system, NonNull::from(&addr), 0, std::ptr::null(), NonNull::from(&mut size), NonNull::new(ids.as_mut_ptr()).expect("vec").cast())
    };
    if status != 0 {
        bail!("listing audio devices: error {status}");
    }
    ids.truncate(size as usize / size_of::<AudioObjectID>());
    Ok(ids)
}

/// Whether a device has streams in the direction (an output or an input device).
fn has_streams(id: AudioObjectID, input: bool) -> bool {
    let addr = address(kAudioDevicePropertyStreams, scope(input), kAudioObjectPropertyElementMain);
    let mut size = 0u32;
    // SAFETY: valid address and out-pointer.
    let status = unsafe { AudioObjectGetPropertyDataSize(id, NonNull::from(&addr), 0, std::ptr::null(), NonNull::from(&mut size)) };
    status == 0 && size > 0
}

fn name(id: AudioObjectID) -> String {
    let addr = address(kAudioObjectPropertyName, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain);
    match get::<*const CFString>(id, addr, std::ptr::null()) {
        // SAFETY: the property is a CFString the caller owns (a "copy" property).
        Ok(s) => NonNull::new(s.cast_mut()).map(|s| unsafe { CFRetained::from_raw(s) }.to_string()).unwrap_or_default(),
        Err(_) => String::new(),
    }
}

/// The device a target means: the default one, or the first whose name matches.
fn device(d: &Device) -> Result<AudioObjectID> {
    match &d.name {
        None => {
            let selector = if d.input { kAudioHardwarePropertyDefaultInputDevice } else { kAudioHardwarePropertyDefaultOutputDevice };
            let id = get(kAudioObjectSystemObject as AudioObjectID, address(selector, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain), 0)?;
            if id == 0 {
                bail!("no default {} device", if d.input { "input" } else { "output" });
            }
            Ok(id)
        }
        Some(pattern) => {
            let all: Vec<(AudioObjectID, String)> =
                all_devices()?.into_iter().filter(|&id| has_streams(id, d.input)).map(|id| (id, name(id))).collect();
            Ok(pick(&all, pattern, |(_, n)| [n.as_str(), ""])?.0)
        }
    }
}

/// The elements a control lives on: the main element, else the first two channels (many
/// devices only have per-channel volume).
fn elements(id: AudioObjectID, selector: AudioObjectPropertySelector, input: bool) -> Result<Vec<u32>> {
    if has(id, address(selector, scope(input), kAudioObjectPropertyElementMain)) {
        return Ok(vec![kAudioObjectPropertyElementMain]);
    }
    let channels: Vec<u32> = (1..=2).filter(|&c| has(id, address(selector, scope(input), c))).collect();
    if channels.is_empty() {
        bail!("{} has no {} control", name(id), if selector == kAudioDevicePropertyMute { "mute" } else { "volume" });
    }
    Ok(channels)
}

fn volume(id: AudioObjectID, input: bool) -> Result<f32> {
    let els = elements(id, kAudioDevicePropertyVolumeScalar, input)?;
    let mut sum = 0.0;
    for &e in &els {
        sum += get(id, address(kAudioDevicePropertyVolumeScalar, scope(input), e), 0f32)?;
    }
    Ok(sum / els.len() as f32)
}

fn muted(id: AudioObjectID, input: bool) -> Result<bool> {
    let e = elements(id, kAudioDevicePropertyMute, input)?[0];
    Ok(get(id, address(kAudioDevicePropertyMute, scope(input), e), 0u32)? != 0)
}

pub fn device_get(d: &Device) -> Result<(f32, bool)> {
    let id = device(d)?;
    // A device without a mute control is never muted.
    Ok((volume(id, d.input)?, muted(id, d.input).unwrap_or(false)))
}

pub fn device_set_volume(d: &Device, change: VolumeChange) -> Result<()> {
    let id = device(d)?;
    let level = change.apply(volume(id, d.input)?);
    for e in elements(id, kAudioDevicePropertyVolumeScalar, d.input)? {
        set(id, address(kAudioDevicePropertyVolumeScalar, scope(d.input), e), level)?;
    }
    Ok(())
}

pub fn device_set_mute(d: &Device, mute: Mute) -> Result<()> {
    let id = device(d)?;
    let on = match mute {
        Mute::Toggle => !muted(id, d.input)?,
        Mute::On => true,
        Mute::Off => false,
    };
    for e in elements(id, kAudioDevicePropertyMute, d.input)? {
        set(id, address(kAudioDevicePropertyMute, scope(d.input), e), u32::from(on))?;
    }
    Ok(())
}

/// Names of the output or input devices.
pub fn devices(input: bool) -> Result<Vec<String>> {
    Ok(all_devices()?.into_iter().filter(|&id| has_streams(id, input)).map(name).filter(|n| !n.is_empty()).collect())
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

/// Name and parent of a process (for `steam` audio groups, which have no effect on macOS).
pub fn process(pid: u32) -> Option<(String, Option<u32>)> {
    Some((crate::focus::program_name(pid)?, crate::focus::parent_pid(pid)))
}

#[cfg(test)]
mod tests {
    #[test]
    fn lists_outputs() {
        // CI runners may have no audio device, so only check that listing works.
        assert!(super::devices(false).is_ok());
    }
}

