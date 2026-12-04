use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ProviderBackend {
    /// Use the harness's own native subscription / login directly without proxying.
    Native,
    /// Route the harness through a local or remote CLIProxyAPI instance.
    CliProxy {
        base_url: String,
        api_key: String,
        /// Optional model alias exposed by CLIProxyAPI (e.g. "gpt-5-codex", "claude-sonnet-4-5").
        default_model: Option<String>,
        /// Target wire compatibility ("anthropic" | "openai" | "auto").
        protocol: ProxyProtocol,
    },
    /// Direct custom OpenAI/Anthropic-compatible endpoint + API key.
    CustomEndpoint {
        base_url: String,
        api_key: String,
        default_model: Option<String>,
        protocol: ProxyProtocol,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ProxyProtocol {
    #[default]
    Auto,
    Anthropic,
    OpenAi,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderProfile {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub backend: ProviderBackend,
    #[serde(default)]
    pub extra_env: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CliProxyStatus {
    pub installed: bool,
    pub binary_path: Option<String>,
    pub running: bool,
    pub managed_by_daemon: bool,
    pub base_url: String,
    pub available_models: Vec<String>,
    pub accounts: Vec<CliProxyAccount>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CliProxyAccount {
    pub provider: String,
    pub label: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CliProxyLoginRequest {
    /// Provider name supported by CLIProxyAPI (e.g., "claude", "codex", "gemini", "antigravity").
    pub provider: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CliProxyConnectRequest {
    pub base_url: String,
    pub api_key: Option<String>,
    pub management_key: Option<String>,
    #[serde(default)]
    pub start_if_stopped: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CliProxyAutoConfigResponse {
    pub status: CliProxyStatus,
    pub detected_config_path: Option<String>,
    pub updated_profile_id: String,
    pub message: String,
}

/// One live subscription quota window (e.g. 5-hour or weekly cap).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsageLimitWindow {
    /// Short label, e.g. "5-hour", "Weekly", "Gemini · 5h", "Gemini · Weekly".
    pub label: String,
    /// Percentage of the window consumed (0.0..=100.0).
    pub used_percent: f64,
    /// Bare countdown until reset ("4h 52m", "6d 9h"), when active.
    #[serde(default)]
    pub resets_in: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderUsage {
    pub provider: String,
    pub label: String,
    pub sessions_count: u64,
    pub turns_count: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cost_usd: f64,
    #[serde(default)]
    pub used_percent: Option<f64>,
    #[serde(default)]
    pub resets_in: Option<String>,
    /// Subscription plan / tier when known (e.g. "Plus", "Pro", "Max").
    #[serde(default)]
    pub plan: Option<String>,
    /// Live subscription quota windows (5-hour, weekly, model buckets, etc.).
    #[serde(default)]
    pub limits: Vec<UsageLimitWindow>,
    pub limit_note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsageOverview {
    pub providers: Vec<ProviderUsage>,
    pub total_input_tokens: u64,
    pub total_output_tokens: u64,
    pub total_cost_usd: f64,
    /// When the daemon computed this snapshot (it is cached server-side).
    #[serde(default)]
    pub generated_at: Option<chrono::DateTime<chrono::Utc>>,
}

/// One source of models in the picker: a harness's native models, or CLIProxyAPI.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelGroup {
    pub id: String,
    pub label: String,
    /// Harness that runs these models natively; `None` = usable from any harness
    /// (CLIProxyAPI routes every model through an OpenAI/Anthropic-compatible API).
    pub harness: Option<crate::HarnessKind>,
    /// Profile to select alongside a model from this group.
    pub profile_id: String,
    /// Installed + signed in (native) or proxy running (CLIProxyAPI).
    pub available: bool,
    #[serde(default)]
    pub note: Option<String>,
    pub models: Vec<String>,
}

/// `GET /api/v1/models`
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelCatalog {
    pub groups: Vec<ModelGroup>,
}
