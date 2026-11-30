use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HarnessKind {
    Agy,
    Claude,
    Codex,
    Autolith,
    OpenCode,
    Custom(String),
}

impl HarnessKind {
    pub fn as_str(&self) -> &str {
        match self {
            HarnessKind::Agy => "agy",
            HarnessKind::Claude => "claude",
            HarnessKind::Codex => "codex",
            HarnessKind::Autolith => "autolith",
            HarnessKind::OpenCode => "opencode",
            HarnessKind::Custom(name) => name.as_str(),
        }
    }

    pub fn display_name(&self) -> &str {
        match self {
            HarnessKind::Agy => "Antigravity (agy)",
            HarnessKind::Claude => "Claude Code",
            HarnessKind::Codex => "OpenAI Codex",
            HarnessKind::Autolith => "Autolith",
            HarnessKind::OpenCode => "OpenCode",
            HarnessKind::Custom(name) => name.as_str(),
        }
    }
}

impl fmt::Display for HarnessKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for HarnessKind {
    type Err = std::convert::Infallible;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(match s.trim().to_ascii_lowercase().as_str() {
            "agy" | "antigravity" => HarnessKind::Agy,
            "claude" | "claude-code" => HarnessKind::Claude,
            "codex" | "openai-codex" => HarnessKind::Codex,
            "autolith" | "autlith" => HarnessKind::Autolith,
            "opencode" => HarnessKind::OpenCode,
            other => HarnessKind::Custom(other.to_string()),
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HarnessInfo {
    pub kind: HarnessKind,
    pub display_name: String,
    pub binary: String,
    pub resolved_path: Option<String>,
    pub available: bool,
    #[serde(default)]
    pub logged_in: bool,
    #[serde(default)]
    pub auth_summary: Option<String>,
    pub default_args: Vec<String>,
    pub extra_env: BTreeMap<String, String>,
}
