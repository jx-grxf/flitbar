//! Branch and changes of a repository, and how its project starts. Asks git, so never on the UI thread.

use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;

use flitbar_core::projects::{Project, run_command};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

pub fn look(path: &str) -> Project {
    // Settings of the repository must not start other programs, and git must not take its lock.
    let output = Command::new("git.exe")
        .args(["--no-optional-locks", "-c", "core.fsmonitor=false", "-c", "core.untrackedCache=false", "-C", path])
        .args(["status", "--porcelain=v2", "--branch", "--ignore-submodules"])
        .creation_flags(CREATE_NO_WINDOW.0)
        .output();
    let mut project = match output {
        Ok(output) if output.status.success() => Project::from_status(&String::from_utf8_lossy(&output.stdout)),
        _ => Project::default(),
    };
    let names: Vec<String> = std::fs::read_dir(path)
        .map(|entries| entries.flatten().map(|entry| entry.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    let package = std::fs::read_to_string(Path::new(path).join("package.json")).ok();
    project.run = run_command(&names, package.as_deref());
    project
}
