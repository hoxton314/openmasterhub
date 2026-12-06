//! macOS HID access: not implemented yet, so no modules are found.

use std::time::Duration;

use anyhow::{Result, bail};
use masterhub_proto::FeatureCommand;

use super::ModuleInfo;

/// List all MasterHUB modules.
pub fn enumerate() -> Vec<ModuleInfo> {
    log::warn!("HID access is not implemented on macOS yet");
    Vec::new()
}

pub struct HidDevice {
    pub info: ModuleInfo,
}

impl HidDevice {
    pub fn open(info: &ModuleInfo) -> Result<Self> {
        bail!("HID access is not implemented on macOS yet ({})", info.path)
    }

    pub fn write_output(&mut self, _report: &[u8]) -> Result<()> {
        bail!("not implemented on macOS")
    }

    pub fn get_feature(&self, _report_id: u8) -> Result<Vec<u8>> {
        bail!("not implemented on macOS")
    }

    pub fn command(&self, _cmd: &FeatureCommand) -> Result<Vec<u8>> {
        bail!("not implemented on macOS")
    }

    pub fn read_timeout(&mut self, _buf: &mut [u8], _timeout: Duration) -> Result<Option<usize>> {
        bail!("not implemented on macOS")
    }
}
