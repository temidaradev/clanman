//! Wire format for the self-hosted relay tunnel between `clanmand` and
//! `clanman-sync` (see `crates/clanman-sync/src/relay.rs`).

use serde::{Deserialize, Serialize};

/// Frames on the relay ⇄ daemon tunnel (JSON text messages).
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum RelayFrame {
    /// relay → daemon: perform an HTTP request against the local API.
    Req {
        id: u64,
        method: String,
        path: String,
        query: Option<String>,
        headers: Vec<(String, String)>,
        body: String,
    },
    /// daemon → relay: the response to `Req`.
    Res {
        id: u64,
        status: u16,
        content_type: Option<String>,
        body: String,
    },
    /// relay → daemon: open a WebSocket to the local API on this stream id.
    WsOpen {
        id: u64,
        path: String,
        query: Option<String>,
    },
    /// Either direction: a WebSocket message on a stream (binary as base64).
    WsData {
        id: u64,
        data: String,
    },
    WsText {
        id: u64,
        text: String,
    },
    WsClose {
        id: u64,
    },
    Ping,
    Pong,
}
