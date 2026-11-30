pub mod git;
pub mod harness;
pub mod orchestration;
pub mod profile;
pub mod remote;
pub mod session;
pub mod ws;

pub use git::*;
pub use harness::*;
pub use orchestration::*;
pub use profile::*;
pub use remote::*;
pub use session::*;
pub use ws::*;

/// Default TCP port for `clanmand` HTTP/WS server.
pub const DEFAULT_DAEMON_PORT: u16 = 7420;

/// Default CLIProxyAPI local port.
pub const DEFAULT_CLIPROXY_PORT: u16 = 8317;

/// Dedicated tmux socket name so Clanman sessions stay isolated from personal tmux.
pub const TMUX_SOCKET_NAME: &str = "clanman";
