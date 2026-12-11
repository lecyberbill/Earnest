//! Resume compact retourne au coordinateur.

use serde::{Deserialize, Serialize};

use crate::error::BusError;
use crate::model::{SubagentRecord, SubagentStatus};

/// Compteurs agreges d'un run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CoordinatorSummary {
    /// Run parent.
    pub parent_run_id: String,
    /// Nombre total de sous-agents.
    pub total: usize,
    /// En attente.
    pub pending: usize,
    /// En cours.
    pub running: usize,
    /// En attente d'approbation.
    pub awaiting_approval: usize,
    /// Termines avec succes.
    pub completed: usize,
    /// En echec.
    pub failed: usize,
    /// Annules.
    pub cancelled: usize,
    /// Somme des tokens.
    pub total_tokens: u64,
    /// Somme des durees.
    pub total_duration_ms: u64,
    /// Nombre total de messages du run.
    pub messages: usize,
}

impl CoordinatorSummary {
    /// Construit le resume a partir des enregistrements d'un run.
    pub fn from_records(
        parent_run_id: &str,
        records: &[SubagentRecord],
        messages_count: usize,
    ) -> Self {
        let mut summary = Self {
            parent_run_id: parent_run_id.to_owned(),
            total: records.len(),
            messages: messages_count,
            ..Self::default()
        };
        let mut tokens = 0u64;
        let mut duration = 0u64;
        for rec in records {
            tokens = tokens.saturating_add(rec.tokens);
            duration = duration.saturating_add(rec.duration_ms);
            match rec.status {
                SubagentStatus::Pending => summary.pending += 1,
                SubagentStatus::Running => summary.running += 1,
                SubagentStatus::AwaitingApproval => summary.awaiting_approval += 1,
                SubagentStatus::Completed => summary.completed += 1,
                SubagentStatus::Failed => summary.failed += 1,
                SubagentStatus::Cancelled => summary.cancelled += 1,
            }
        }
        summary.total_tokens = tokens;
        summary.total_duration_ms = duration;
        summary
    }

    /// Serialise en JSON compact (sans espace).
    pub fn to_compact_json(&self) -> Result<String, BusError> {
        serde_json::to_string(self).map_err(BusError::from)
    }
}
