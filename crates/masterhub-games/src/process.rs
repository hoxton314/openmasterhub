//! Starting other programs.

use std::process::Command;

/// A `Command` that opens no console window on Windows. Release builds are GUI programs without
/// a console of their own, so each console tool started without this flashes a new window.
pub fn command(program: &str) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}
