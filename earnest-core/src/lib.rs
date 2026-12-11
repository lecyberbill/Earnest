#![allow(clippy::collapsible_if, clippy::collapsible_match, clippy::type_complexity, clippy::needless_return, clippy::let_and_return, clippy::unnecessary_lazy_evaluations)]
pub mod db;
pub mod llm;
pub mod tools;
pub mod engine;
pub mod server;
pub mod scheduler;
pub mod mcp;

/// Crée un `std::process::Command` silencieux (sans fenêtre console sous Windows).
pub fn hidden_command(program: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    #[allow(unused_mut)]
    let mut cmd = std::process::Command::new(program);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}