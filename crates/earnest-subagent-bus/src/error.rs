//! Erreurs du bus : validation, stockage, corruption, verrouillage.

use std::fmt;

/// Erreur unifiee du bus de sous-agents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BusError {
    /// Entree refusee (validation).
    Invalid(String),
    /// Erreur de stockage sous-jacente (earnest-db).
    Storage(String),
    /// Document stocke corrompu ou incomplet.
    Corrupt(String),
    /// Base verrouillee par un autre processus.
    Locked(String),
}

impl fmt::Display for BusError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BusError::Invalid(msg) => write!(f, "entree invalide: {msg}"),
            BusError::Storage(msg) => write!(f, "stockage: {msg}"),
            BusError::Corrupt(msg) => write!(f, "donnee corrompue: {msg}"),
            BusError::Locked(msg) => write!(f, "base verrouillee: {msg}"),
        }
    }
}

impl std::error::Error for BusError {}

impl From<earnest_db::DbError> for BusError {
    fn from(err: earnest_db::DbError) -> Self {
        match err {
            earnest_db::DbError::Locked(msg) => BusError::Locked(msg),
            other => BusError::Storage(other.to_string()),
        }
    }
}

impl From<serde_json::Error> for BusError {
    fn from(err: serde_json::Error) -> Self {
        BusError::Storage(err.to_string())
    }
}

/// Erreur de corruption : champ obligatoire manquant ou de type inattendu.
pub(crate) fn corrupted(key: &str) -> BusError {
    BusError::Corrupt(format!("champ obligatoire manquant ou invalide: {key}"))
}
