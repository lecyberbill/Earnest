//! Modeles de domaine : sous-agents, messages, etapes. Mapping explicite vers `earnest_db::Value`.

use std::collections::BTreeMap;

use earnest_db::Value;
use serde::{Deserialize, Serialize};

use crate::error::{corrupted, BusError};

/// Type de sous-agent (contrat d'execution associe).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubagentKind {
    /// Recherche lecture seule.
    Research,
    /// Audit de la base de connaissances.
    KbAuditor,
    /// Inspection des tests.
    TestInspector,
    /// Revote de diff.
    Reviewer,
    /// Execution mutative autorisee.
    Worker,
}

impl SubagentKind {
    /// Representation stable en snake_case.
    pub fn as_str(&self) -> &'static str {
        match self {
            SubagentKind::Research => "research",
            SubagentKind::KbAuditor => "kb_auditor",
            SubagentKind::TestInspector => "test_inspector",
            SubagentKind::Reviewer => "reviewer",
            SubagentKind::Worker => "worker",
        }
    }

    /// Parse une representation snake_case.
    pub fn parse(s: &str) -> Result<Self, BusError> {
        match s {
            "research" => Ok(SubagentKind::Research),
            "kb_auditor" => Ok(SubagentKind::KbAuditor),
            "test_inspector" => Ok(SubagentKind::TestInspector),
            "reviewer" => Ok(SubagentKind::Reviewer),
            "worker" => Ok(SubagentKind::Worker),
            other => Err(BusError::Invalid(format!("kind inconnu: {other}"))),
        }
    }

    /// Vrai pour tout sauf `Worker`.
    pub fn is_read_only(&self) -> bool {
        !matches!(self, SubagentKind::Worker)
    }
}

/// Statut d'un sous-agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubagentStatus {
    /// En attente de demarrage.
    Pending,
    /// En cours d'execution.
    Running,
    /// Bloque sur une approbation humaine.
    AwaitingApproval,
    /// Termine avec succes.
    Completed,
    /// Termine en echec.
    Failed,
    /// Annule.
    Cancelled,
}

impl SubagentStatus {
    /// Representation stable en snake_case.
    pub fn as_str(&self) -> &'static str {
        match self {
            SubagentStatus::Pending => "pending",
            SubagentStatus::Running => "running",
            SubagentStatus::AwaitingApproval => "awaiting_approval",
            SubagentStatus::Completed => "completed",
            SubagentStatus::Failed => "failed",
            SubagentStatus::Cancelled => "cancelled",
        }
    }

    /// Parse une representation snake_case.
    pub fn parse(s: &str) -> Result<Self, BusError> {
        match s {
            "pending" => Ok(SubagentStatus::Pending),
            "running" => Ok(SubagentStatus::Running),
            "awaiting_approval" => Ok(SubagentStatus::AwaitingApproval),
            "completed" => Ok(SubagentStatus::Completed),
            "failed" => Ok(SubagentStatus::Failed),
            "cancelled" => Ok(SubagentStatus::Cancelled),
            other => Err(BusError::Invalid(format!("statut inconnu: {other}"))),
        }
    }

    /// Vrai si le statut est definitif.
    pub fn is_terminal(self) -> bool {
        matches!(self, SubagentStatus::Completed | SubagentStatus::Failed | SubagentStatus::Cancelled)
    }
}

/// Statut d'une etape declaree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepStatus {
    /// Pas encore traitee.
    Pending,
    /// En cours.
    Running,
    /// Traitee.
    Done,
    /// En echec.
    Failed,
}

/// Etape structuree d'un sous-agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubagentStep {
    /// Position de l'etape.
    pub index: u64,
    /// Description de l'etape.
    pub text: String,
    /// Statut de l'etape.
    pub status: StepStatus,
}

fn req<'a>(map: &'a BTreeMap<String, Value>, key: &str) -> Result<&'a Value, BusError> {
    map.get(key).ok_or_else(|| corrupted(key))
}

fn req_str(map: &BTreeMap<String, Value>, key: &str) -> Result<String, BusError> {
    req(map, key)?
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| corrupted(key))
}

fn req_u64(map: &BTreeMap<String, Value>, key: &str) -> Result<u64, BusError> {
    match req(map, key)?.as_i64() {
        Some(n) if n >= 0 => Ok(n as u64),
        _ => Err(corrupted(key)),
    }
}

fn req_str_list(map: &BTreeMap<String, Value>, key: &str) -> Result<Vec<String>, BusError> {
    req(map, key)?
        .as_array()
        .ok_or_else(|| corrupted(key))?
        .iter()
        .map(|v| v.as_str().map(str::to_owned).ok_or_else(|| corrupted(key)))
        .collect()
}

/// Enregistrement persistant d'un sous-agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubagentRecord {
    /// Identifiant local (`sub-<n>`).
    pub id: String,
    /// Run parent.
    pub parent_run_id: String,
    /// Role demande au coordinateur.
    pub role: String,
    /// Type du sous-agent.
    pub kind: SubagentKind,
    /// Modele de LLM.
    pub model: String,
    /// Espace de travail alloue.
    pub workspace_path: String,
    /// Statut courant.
    pub status: SubagentStatus,
    /// Resume final.
    pub summary: String,
    /// Etapes declarees.
    pub steps: Vec<String>,
    /// Tokens consommes.
    pub tokens: u64,
    /// Duree en millisecondes.
    pub duration_ms: u64,
    /// Creation (ms epoch).
    pub created_at_ms: u64,
    /// Derniere mise a jour (ms epoch).
    pub updated_at_ms: u64,
}

impl SubagentRecord {
    /// Conversion vers `earnest_db::Value` (objet).
    pub fn to_fields(&self) -> Value {
        Value::Object(east_fields(self))
    }

    /// Reconstruction depuis un `Value` stocke ; refuse toute donnee incomplete.
    pub fn from_fields(value: &Value) -> Result<Self, BusError> {
        let map = value.as_object().ok_or_else(|| corrupted("record"))?;
        let id = req_str(map, "id")?;
        let parent_run_id = req_str(map, "parent_run_id")?;
        let role = req_str(map, "role")?;
        let kind = SubagentKind::parse(&req_str(map, "kind")?)?;
        let model = req_str(map, "model")?;
        let workspace_path = req_str(map, "workspace_path")?;
        let status = SubagentStatus::parse(&req_str(map, "status")?)?;
        let summary = req_str(map, "summary")?;
        let steps = req_str_list(map, "steps")?;
        let tokens = req_u64(map, "tokens")?;
        let duration_ms = req_u64(map, "duration_ms")?;
        let created_at_ms = req_u64(map, "created_at_ms")?;
        let updated_at_ms = req_u64(map, "updated_at_ms")?;
        Ok(SubagentRecord {
            id,
            parent_run_id,
            role,
            kind,
            model,
            workspace_path,
            status,
            summary,
            steps,
            tokens,
            duration_ms,
            created_at_ms,
            updated_at_ms,
        })
    }

    /// Projette `steps` (chaines) en etapes structurees, toutes `Done`.
    pub fn steps_as_records(&self) -> Vec<SubagentStep> {
        self.steps
            .iter()
            .enumerate()
            .map(|(i, text)| SubagentStep {
                index: i as u64,
                text: text.clone(),
                status: StepStatus::Done,
            })
            .collect()
    }
}

fn east_fields(rec: &SubagentRecord) -> BTreeMap<String, Value> {
    let mut map = BTreeMap::new();
    map.insert("id".to_owned(), Value::Str(rec.id.clone()));
    map.insert("parent_run_id".to_owned(), Value::Str(rec.parent_run_id.clone()));
    map.insert("role".to_owned(), Value::Str(rec.role.clone()));
    map.insert("kind".to_owned(), Value::Str(rec.kind.as_str().to_owned()));
    map.insert("model".to_owned(), Value::Str(rec.model.clone()));
    map.insert("workspace_path".to_owned(), Value::Str(rec.workspace_path.clone()));
    map.insert("status".to_owned(), Value::Str(rec.status.as_str().to_owned()));
    map.insert("summary".to_owned(), Value::Str(rec.summary.clone()));
    map.insert(
        "steps".to_owned(),
        Value::Array(rec.steps.iter().map(|s| Value::Str(s.clone())).collect()),
    );
    map.insert("tokens".to_owned(), Value::Int(rec.tokens as i64));
    map.insert("duration_ms".to_owned(), Value::Int(rec.duration_ms as i64));
    map.insert("created_at_ms".to_owned(), Value::Int(rec.created_at_ms as i64));
    map.insert("updated_at_ms".to_owned(), Value::Int(rec.updated_at_ms as i64));
    map
}

/// Message echange entre agents d'un meme run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentMessage {
    /// Identifiant local (`msg-<n>`).
    pub id: String,
    /// Run parent.
    pub parent_run_id: String,
    /// Expediteur.
    pub from_agent: String,
    /// Destinataire.
    pub to_agent: String,
    /// Type de message.
    pub kind: String,
    /// Contenu libre.
    pub content: String,
    /// Creation (ms epoch).
    pub created_at_ms: u64,
}

impl AgentMessage {
    /// Conversion vers `earnest_db::Value` (objet).
    pub fn to_fields(&self) -> Value {
        Value::Object(msg_fields(self))
    }

    /// Reconstruction depuis un `Value` stocke.
    pub fn from_fields(value: &Value) -> Result<Self, BusError> {
        let map = value.as_object().ok_or_else(|| corrupted("message"))?;
        let id = req_str(map, "id")?;
        let parent_run_id = req_str(map, "parent_run_id")?;
        let from_agent = req_str(map, "from_agent")?;
        let to_agent = req_str(map, "to_agent")?;
        let kind = req_str(map, "kind")?;
        let content = req_str(map, "content")?;
        let created_at_ms = req_u64(map, "created_at_ms")?;
        Ok(AgentMessage {
            id,
            parent_run_id,
            from_agent,
            to_agent,
            kind,
            content,
            created_at_ms,
        })
    }
}

fn msg_fields(msg: &AgentMessage) -> BTreeMap<String, Value> {
    let mut map = BTreeMap::new();
    map.insert("id".to_owned(), Value::Str(msg.id.clone()));
    map.insert("parent_run_id".to_owned(), Value::Str(msg.parent_run_id.clone()));
    map.insert("from_agent".to_owned(), Value::Str(msg.from_agent.clone()));
    map.insert("to_agent".to_owned(), Value::Str(msg.to_agent.clone()));
    map.insert("kind".to_owned(), Value::Str(msg.kind.clone()));
    map.insert("content".to_owned(), Value::Str(msg.content.clone()));
    map.insert("created_at_ms".to_owned(), Value::Int(msg.created_at_ms as i64));
    map
}
