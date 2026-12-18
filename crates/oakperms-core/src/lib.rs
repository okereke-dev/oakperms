pub mod ipc;
pub mod model;
pub mod resolver;

pub use ipc::{IPC_VERSION, IpcEnvelope, IpcRequest, IpcResponse, UserSummary};
pub use model::{
    Group, GroupAssignment, GroupLayer, GroupsFile, PermContext, PermNode, PermsConfig, Track,
    TracksFile, UserRecord, UsersFile, parse_duration_secs,
};
pub use resolver::{
    AuditFinding, AuditReport, AuditSeverity, CheckDecision, GroupDiff, PermissionEngine,
    ResolutionOutcome, node_specificity,
};
