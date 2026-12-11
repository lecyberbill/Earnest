//! Bus d'etat : persistance via `earnest-db`, tables `run_subagents` et `run_messages`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use earnest_db::{EarnestDb, RecordId};
use serde::{Deserialize, Serialize};

use crate::clock::{Clock, SystemClock};
use crate::error::BusError;
use crate::model::{AgentMessage, SubagentKind, SubagentRecord, SubagentStatus};
use crate::summary::CoordinatorSummary;

/// Table des sous-agents.
pub const TABLE_SUBAGENTS: &str = "run_subagents";
/// Table des messages.
pub const TABLE_MESSAGES: &str = "run_messages";
/// Duree d'un jour en millisecondes.
pub const DAY_MS: u64 = 86_400_000;

/// Rapport de purge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PruneReport {
    /// Sous-agents supprimés.
    pub subagents_removed: usize,
    /// Messages supprimés.
    pub messages_removed: usize,
    /// Frontiere temporelle appliquee (ms epoch).
    pub cutoff_ms: u64,
}

fn reject_blank(field: &str, value: &str) -> Result<(), BusError> {
    if value.trim().is_empty() {
        return Err(BusError::Invalid(format!("{field} obligatoire")));
    }
    Ok(())
}

/// Bus multi-agent : API whole `&self`, `Send + Sync`.
pub struct SubagentBus {
    db: EarnestDb,
    dir: PathBuf,
    clock: Arc<dyn Clock>,
}

impl SubagentBus {
    /// Ramene un chemin de fichier WAL a son repertoire mere.
    pub fn queue_dir_or_wal(path: &Path) -> PathBuf {
        if path.extension().and_then(|e| e.to_str()) == Some("wal") {
            path.parent().map(Path::to_path_buf).unwrap_or_else(|| path.to_path_buf())
        } else {
            path.to_path_buf()
        }
    }

    /// Ouvre la base avec l'horloge systeme.
    pub fn open(dir_or_wal: impl AsRef<Path>) -> Result<Self, BusError> {
        Self::open_with_clock(dir_or_wal, Arc::new(SystemClock::new()))
    }

    /// Ouvre la base avec une horloge injectee.
    pub fn open_with_clock(
        dir_or_wal: impl AsRef<Path>,
        clock: Arc<dyn Clock>,
    ) -> Result<Self, BusError> {
        let dir = Self::queue_dir_or_wal(dir_or_wal.as_ref());
        let db = EarnestDb::open(&dir).map_err(BusError::from)?;
        Ok(Self {
            db,
            dir,
            clock,
        })
    }

    /// Repertoire de la base.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Base sous-jacente (acces bas niveau).
    pub fn db(&self) -> &EarnestDb {
        &self.db
    }

    /// Horloge du bus.
    pub fn clock(&self) -> &Arc<dyn Clock> {
        &self.clock
    }

    /// Enregistre un nouveau sous-agent (statut `Pending`).
    pub fn register_subagent(
        &self,
        parent_run_id: &str,
        role: &str,
        kind: SubagentKind,
        model: &str,
        workspace_path: &str,
    ) -> Result<SubagentRecord, BusError> {
        reject_blank("parent_run_id", parent_run_id)?;
        reject_blank("role", role)?;
        reject_blank("model", model)?;
        let now = self.clock.now_ms();
        let n = self.db.next_id(TABLE_SUBAGENTS).map_err(BusError::from)?;
        let record = SubagentRecord {
            id: format!("sub-{n}"),
            parent_run_id: parent_run_id.to_owned(),
            role: role.to_owned(),
            kind,
            model: model.to_owned(),
            workspace_path: workspace_path.to_owned(),
            status: SubagentStatus::Pending,
            summary: String::new(),
            steps: Vec::new(),
            tokens: 0,
            duration_ms: 0,
            created_at_ms: now,
            updated_at_ms: now,
        };
        self.write_subagent(&record)?;
        Ok(record)
    }

    /// Ecrit un enregistrement de sous-agent.
    fn write_subagent(&self, record: &SubagentRecord) -> Result<(), BusError> {
        let rid = RecordId::new(TABLE_SUBAGENTS, &record.id)
            .map_err(|e| BusError::Invalid(e.to_string()))?;
        self.db.insert(rid, record.to_fields()).map_err(BusError::from)
    }

    /// Ecrit un message.
    fn write_message(&self, message: &AgentMessage) -> Result<(), BusError> {
        let rid = RecordId::new(TABLE_MESSAGES, &message.id)
            .map_err(|e| BusError::Invalid(e.to_string()))?;
        self.db.insert(rid, message.to_fields()).map_err(BusError::from)
    }

    fn subagent_record_id(&self, subagent_id: &str) -> Result<RecordId, BusError> {
        RecordId::new(TABLE_SUBAGENTS, subagent_id).map_err(|e| BusError::Invalid(e.to_string()))
    }

    /// Charge un sous-agent par identifiant local.
    pub fn get_subagent(&self, subagent_id: &str) -> Result<Option<SubagentRecord>, BusError> {
        let rid = self.subagent_record_id(subagent_id)?;
        match self.db.get(&rid).map_err(BusError::from)? {
            None => Ok(None),
            Some(doc) => Ok(Some(SubagentRecord::from_fields(&doc.to_value())?)),
        }
    }

    /// Change le statut (refuse l'issue d'un statut terminal).
    pub fn update_status(
        &self,
        subagent_id: &str,
        status: SubagentStatus,
    ) -> Result<SubagentRecord, BusError> {
        let mut current = self
            .get_subagent(subagent_id)?
            .ok_or_else(|| BusError::Invalid(format!("sous-agent inconnu: {subagent_id}")))?;
        if current.status.is_terminal() {
            return Err(BusError::Invalid(format!(
                "statut terminal definitif: {}",
                current.status.as_str()
            )));
        }
        current.status = status;
        current.updated_at_ms = self.clock.now_ms();
        self.write_subagent(&current)?;
        Ok(current)
    }

    /// Enregistre le resultat final sans changer le statut.
    pub fn record_outcome(
        &self,
        subagent_id: &str,
        summary: &str,
        steps: Vec<String>,
        tokens: u64,
        duration_ms: u64,
    ) -> Result<SubagentRecord, BusError> {
        let mut current = self
            .get_subagent(subagent_id)?
            .ok_or_else(|| BusError::Invalid(format!("sous-agent inconnu: {subagent_id}")))?;
        if current.status.is_terminal() {
            return Err(BusError::Invalid(format!(
                "statut terminal definitif: {}",
                current.status.as_str()
            )));
        }
        current.summary = summary.to_owned();
        current.steps = steps;
        current.tokens = tokens;
        current.duration_ms = duration_ms;
        current.updated_at_ms = self.clock.now_ms();
        self.write_subagent(&current)?;
        Ok(current)
    }

    /// Publie un message dans le bus d'un run.
    pub fn post_message(
        &self,
        parent_run_id: &str,
        from_agent: &str,
        to_agent: &str,
        kind: &str,
        content: &str,
    ) -> Result<AgentMessage, BusError> {
        reject_blank("parent_run_id", parent_run_id)?;
        reject_blank("from_agent", from_agent)?;
        reject_blank("to_agent", to_agent)?;
        reject_blank("kind", kind)?;
        let n = self.db.next_id(TABLE_MESSAGES).map_err(BusError::from)?;
        let message = AgentMessage {
            id: format!("msg-{n}"),
            parent_run_id: parent_run_id.to_owned(),
            from_agent: from_agent.to_owned(),
            to_agent: to_agent.to_owned(),
            kind: kind.to_owned(),
            content: content.to_owned(),
            created_at_ms: self.clock.now_ms(),
        };
        self.write_message(&message)?;
        Ok(message)
    }

    /// Liste les sous-agents d'un run, tries par (created_at_ms, id).
    pub fn list_subagents(&self, parent_run_id: &str) -> Result<Vec<SubagentRecord>, BusError> {
        let docs = self.db.scan_table(TABLE_SUBAGENTS).map_err(BusError::from)?;
        let mut out = Vec::new();
        for doc in docs {
            let record = SubagentRecord::from_fields(&doc.to_value())?;
            if record.parent_run_id == parent_run_id {
                out.push(record);
            }
        }
        out.sort_by(|a, b| {
            (a.created_at_ms, &a.id).cmp(&(b.created_at_ms, &b.id))
        });
        Ok(out)
    }

    /// Liste les messages d'un run, filtres par destinataire optionnel.
    pub fn list_messages(
        &self,
        parent_run_id: &str,
        to_agent: Option<&str>,
    ) -> Result<Vec<AgentMessage>, BusError> {
        let docs = self.db.scan_table(TABLE_MESSAGES).map_err(BusError::from)?;
        let mut out = Vec::new();
        for doc in docs {
            let message = AgentMessage::from_fields(&doc.to_value())?;
            if message.parent_run_id != parent_run_id {
                continue;
            }
            if to_agent.is_none_or(|t| message.to_agent == t) {
                out.push(message);
            }
        }
        out.sort_by(|a, b| {
            (a.created_at_ms, &a.id).cmp(&(b.created_at_ms, &b.id))
        });
        Ok(out)
    }

    /// Purge les enregistrements strictement plus anciens que `days` jours.
    pub fn prune_older_than_days(&self, days: u64) -> Result<PruneReport, BusError> {
        let now = self.clock.now_ms();
        let cutoff_ms = now.saturating_sub(days.saturating_mul(DAY_MS));
        let mut subagents_removed = 0usize;
        let mut messages_removed = 0usize;
        let subagents = self.db.scan_table(TABLE_SUBAGENTS).map_err(BusError::from)?;
        for doc in subagents {
            let record = SubagentRecord::from_fields(&doc.to_value())?;
            if record.updated_at_ms < cutoff_ms {
                let rid = self.subagent_record_id(&record.id)?;
                if self.db.delete(&rid).map_err(BusError::from)? {
                    subagents_removed += 1;
                }
            }
        }
        let messages = self.db.scan_table(TABLE_MESSAGES).map_err(BusError::from)?;
        for doc in messages {
            let message = AgentMessage::from_fields(&doc.to_value())?;
            if message.created_at_ms < cutoff_ms {
                let rid = RecordId::new(TABLE_MESSAGES, &message.id)
                    .map_err(|e| BusError::Invalid(e.to_string()))?;
                if self.db.delete(&rid).map_err(BusError::from)? {
                    messages_removed += 1;
                }
            }
        }
        Ok(PruneReport {
            subagents_removed,
            messages_removed,
            cutoff_ms,
        })
    }

    /// Resume compact d'un run.
    pub fn coordinator_summary(
        &self,
        parent_run_id: &str,
    ) -> Result<CoordinatorSummary, BusError> {
        let records = self.list_subagents(parent_run_id)?;
        let messages = self.list_messages(parent_run_id, None)?;
        Ok(CoordinatorSummary::from_records(
            parent_run_id,
            &records,
            messages.len(),
        ))
    }
}
