use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub const IPC_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IpcEnvelope<T> {
    pub version: u32,
    pub payload: T,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserSummary {
    pub player_uuid: String,
    pub primary_group: String,
    pub groups: Vec<String>,
    pub weight: i32,
    pub prefix: Option<String>,
    pub suffix: Option<String>,
    pub color: Option<String>,
    pub badge: Option<String>,
    pub badge_font: Option<String>,
    pub meta: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum IpcRequest {
    Ping,
    HasPermission {
        player_uuid: String,
        permission: String,
        world: Option<String>,
    },
    GetUserSummary {
        player_uuid: String,
        world: Option<String>,
    },
    GetMeta {
        player_uuid: String,
        key: String,
        world: Option<String>,
    },
    AddGroup {
        player_uuid: String,
        group: String,
        duration_secs: Option<u64>,
    },
    RemoveGroup {
        player_uuid: String,
        group: String,
    },
    Promote {
        player_uuid: String,
        track: String,
    },
    Demote {
        player_uuid: String,
        track: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum IpcResponse {
    Pong {
        plugin: String,
        plugin_version: String,
    },
    PermissionResult {
        player_uuid: String,
        permission: String,
        result: Option<bool>,
    },
    UserSummary(UserSummary),
    MetaValue {
        player_uuid: String,
        key: String,
        value: Option<String>,
    },
    Ok {
        message: String,
    },
    Error {
        message: String,
    },
}

pub fn decode_request(bytes: &[u8]) -> Result<IpcRequest, String> {
    let env: IpcEnvelope<IpcRequest> =
        serde_json::from_slice(bytes).map_err(|e| format!("invalid IPC JSON: {e}"))?;
    if env.version != IPC_VERSION {
        return Err(format!(
            "unsupported IPC version {}, expected {IPC_VERSION}",
            env.version
        ));
    }
    Ok(env.payload)
}

pub fn encode_response(payload: IpcResponse) -> Result<Vec<u8>, String> {
    serde_json::to_vec(&IpcEnvelope {
        version: IPC_VERSION,
        payload,
    })
    .map_err(|e| e.to_string())
}

pub fn encode_request(payload: IpcRequest) -> Result<Vec<u8>, String> {
    serde_json::to_vec(&IpcEnvelope {
        version: IPC_VERSION,
        payload,
    })
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_ipc_v1() {
        let raw = encode_request(IpcRequest::GetUserSummary {
            player_uuid: "u1".into(),
            world: None,
        })
        .unwrap();
        let req = decode_request(&raw).unwrap();
        assert_eq!(
            req,
            IpcRequest::GetUserSummary {
                player_uuid: "u1".into(),
                world: None
            }
        );
    }
}
