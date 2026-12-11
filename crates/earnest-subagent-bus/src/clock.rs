//! Horloge injectable : systeme ou figee pour les tests deterministes.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// Source de temps en millisecondes depuis l'epoch UNIX.
pub trait Clock: Send + Sync {
    /// Instant courant en millisecondes.
    fn now_ms(&self) -> u64;
}

/// Horloge reelle (systeme).
pub struct SystemClock;

impl SystemClock {
    /// Cree une horloge systeme.
    pub fn new() -> Self {
        Self
    }
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for SystemClock {
    fn now_ms(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or_default()
    }
}

/// Horloge deterministe partagee via `Arc` (tests).
pub struct FixedClock {
    now: AtomicU64,
}

impl FixedClock {
    /// Cree une horloge figee a `ms`.
    pub fn new(ms: u64) -> Self {
        Self { now: AtomicU64::new(ms) }
    }

    /// Avance l'horloge de `delta_ms` et retourne la nouvelle valeur.
    pub fn advance(&self, delta_ms: u64) -> u64 {
        self.now.fetch_add(delta_ms, Ordering::SeqCst) + delta_ms
    }

    /// Fixe l'heure courante.
    pub fn set(&self, ms: u64) {
        self.now.store(ms, Ordering::SeqCst);
    }
}

impl Clock for FixedClock {
    fn now_ms(&self) -> u64 {
        self.now.load(Ordering::SeqCst)
    }
}
