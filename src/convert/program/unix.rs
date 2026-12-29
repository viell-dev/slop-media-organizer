//! What running a program needs of Linux.

use std::process::{Child, Command};

use rustix::process::{Pid, setpriority_process};

/// How far the program stands back for others.
const NICE: i32 = 10;

pub(super) fn prepare(_command: &mut Command) {}

/// Have a program leave the processor to others that need it, such as the player.
pub(super) fn started(child: &Child) {
    // It works as well without.
    let _ = setpriority_process(Some(Pid::from_child(child)), NICE);
}
