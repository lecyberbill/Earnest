//! Contrats d'execution : outils autorises par type de sous-agent.

use crate::model::SubagentKind;

/// Outils d'ecriture ou d'execution mutative, jamais accordes aux kinds lecture-seule.
pub const MUTATING_TOOLS: &[&str] = &[
    "browser_click",
    "browser_close",
    "browser_open",
    "browser_type",
    "create_artifact",
    "create_docx",
    "create_pdf",
    "create_pptx",
    "create_svg",
    "create_xlsx",
    "delete_file",
    "delegate_to_worker",
    "edit_file",
    "git_branch",
    "git_commit",
    "git_rollback",
    "kb_confirm",
    "kb_propose",
    "kb_record_outcome",
    "kb_report_incident",
    "mode1_delegate_approve",
    "move_file",
    "restore_snapshot",
    "send_email",
    "shadow_validate_and_merge",
    "spawn_subagent",
    "terminal_exec",
    "verify_tests",
    "write_code",
    "write_file",
];

const RESEARCH_TOOLS: &[&str] = &[
    "find_files",
    "grep_search",
    "list_dir",
    "list_files",
    "read_docx",
    "read_file",
    "read_image",
    "read_pdf",
    "read_symbol",
    "symbol_search",
    "web_fetch",
    "web_search",
    "workspace_map",
];

const KB_AUDITOR_TOOLS: &[&str] = &[
    "kb_get",
    "kb_list_products",
    "kb_search",
    "read_file",
    "recall_memory",
];

const TEST_INSPECTOR_TOOLS: &[&str] = &[
    "check_diagnostics",
    "check_js_syntax",
    "grep_search",
    "read_file",
    "symbol_search",
];

const REVIEWER_TOOLS: &[&str] = &[
    "git_diff",
    "git_status",
    "grep_search",
    "kb_get",
    "kb_search",
    "read_file",
    "read_symbol",
    "symbol_search",
];

const WORKER_TOOLS: &[&str] = &[
    "ask_user",
    "check_diagnostics",
    "create_artifact",
    "edit_file",
    "find_files",
    "git_diff",
    "git_status",
    "grep_search",
    "list_dir",
    "list_files",
    "move_file",
    "read_file",
    "read_symbol",
    "symbol_search",
    "terminal_exec",
    "update_plan",
    "verify_tests",
    "workspace_map",
    "write_code",
    "write_file",
];

/// Outils autorises pour un kind (liste triee, sans doublon).
pub fn allowed_tools_for(kind: SubagentKind) -> Vec<&'static str> {
    let raw: &[&'static str] = match kind {
        SubagentKind::Research => RESEARCH_TOOLS,
        SubagentKind::KbAuditor => KB_AUDITOR_TOOLS,
        SubagentKind::TestInspector => TEST_INSPECTOR_TOOLS,
        SubagentKind::Reviewer => REVIEWER_TOOLS,
        SubagentKind::Worker => WORKER_TOOLS,
    };
    let mut tools: Vec<&'static str> = raw.to_vec();
    tools.sort_unstable();
    tools.dedup();
    tools
}

/// Vrai si l'outil est autorise pour le kind.
pub fn is_tool_allowed(kind: SubagentKind, tool: &str) -> bool {
    allowed_tools_for(kind).contains(&tool)
}

/// Politique d'execution portee par un kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadOnlyPolicy {
    kind: SubagentKind,
}

impl ReadOnlyPolicy {
    /// Cree une politique pour le kind donne.
    pub fn new(kind: SubagentKind) -> Self {
        Self { kind }
    }

    /// Kind porteur.
    pub fn kind(&self) -> SubagentKind {
        self.kind
    }

    /// Vrai si le kind est lecture-seule.
    pub fn is_read_only(&self) -> bool {
        self.kind.is_read_only()
    }

    /// Vrai si l'outil est autorise.
    pub fn allows(&self, tool: &str) -> bool {
        is_tool_allowed(self.kind, tool)
    }
}
