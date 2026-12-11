#![forbid(unsafe_code)]
//! earnest-subagent-bus : bus d'etat multi-agent + contrats d'execution lecture-seule.

pub mod model;
pub mod policy;
pub mod clock;
pub mod store;
pub mod summary;
pub mod error;

pub use model::{SubagentKind, SubagentStatus, SubagentRecord, AgentMessage, SubagentStep, StepStatus};
pub use policy::{allowed_tools_for, is_tool_allowed, ReadOnlyPolicy, MUTATING_TOOLS};
pub use clock::{Clock, SystemClock, FixedClock};
pub use store::{SubagentBus, PruneReport};
pub use summary::CoordinatorSummary;
pub use error::BusError;
