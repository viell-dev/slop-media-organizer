//! What running a program needs of Linux.

use std::process::{Child, Command};

use rustix::process::{Pid, setpriority_process};

/// How far the program stands back for others.
const NICE: i32 = 10;

pub(super) fn prepare(_command: &mut Command, _has_limit: bool) {}

/// Have a program without a limit leave the processor to others. Only an administrator can have one
/// go before them.
pub(super) fn started(child: &Child, has_limit: bool) {
    if !has_limit {
        // It works as well without.
        let _ = setpriority_process(Some(Pid::from_child(child)), NICE);
    }
}
