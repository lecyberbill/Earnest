#![allow(clippy::collapsible_if, clippy::collapsible_match, clippy::type_complexity, clippy::unnecessary_map_or, clippy::manual_flatten, clippy::manual_clamp, clippy::explicit_counter_loop, clippy::manual_div_ceil, clippy::needless_return, clippy::question_mark, clippy::needless_borrow, clippy::unnecessary_lazy_evaluations, clippy::let_and_return, clippy::double_ended_iterator_last, clippy::useless_concat, clippy::too_many_arguments, clippy::to_string_in_format_args, clippy::field_reassign_with_default, clippy::derivable_impls, clippy::redundant_pattern_matching)]
pub mod db;
pub mod llm;
pub mod tools;
pub mod engine;
pub mod server;
pub mod lsp;
pub mod mcp;
pub mod governance;
pub mod pty;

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



