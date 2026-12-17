//! akortd integration: clanmand supervises a local akortd (akort's orchestration daemon), keeps it
//! on the latest akort `main` commit, and bridges its missions/agents/transcripts to REST.
//!
//! Update policy: every new upstream commit is built in the background. akortd restarts onto the
//! new build only once no agent is running, waiting, queued or blocked on the owner, so an update
//! never kills live work. akortd runs in its own process group so restarting clanmand leaves it up.

use akort_client::{AkortStore, BackendMode, Collection, DeviceScope, InterestSpec, v1};
use anyhow::{Context, Result, anyhow, bail};
use chrono::{DateTime, Utc};
use clanman_protocol::{
    AkortAccount, AkortAccountStatusRequest, AkortAgent, AkortAgentCounts, AkortAnswerRequest,
    AkortCreateMissionRequest, AkortCreateProjectRequest, AkortFallbackEntry, AkortFallbackPolicy,
    AkortHarness, AkortMission, AkortMissionDetail, AkortModel, AkortOption, AkortOverview,
    AkortProject, AkortReceipt, AkortRequest, AkortRouteRequest, AkortSpawnRequest, AkortStatus,
    AkortTranscript, AkortTranscriptItem,
};
use clanman_protocol::{AkortRouteDefaults, ModelCatalog};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::process::Command;
use tokio::sync::Notify;
use tracing::{info, warn};

use crate::store::Store;

const AKORT_REPO: &str = "https://github.com/akort-org/akort";
const AKORT_BRANCH: &str = "main";
const OWNER: &str = "owner";
/// akortd trusts exactly one local owner device on its socket (see akort `DaemonConfig`).
const DEVICE_ID: &str = "desktop-local";
const WORKSPACES_KV: &str = "akort_workspaces";
/// [`AkortRouteDefaults`] JSON: coordinator + agent routes used when a request names none.
const DEFAULTS_KV: &str = "akort_route_defaults";
const RPC_TIMEOUT: Duration = Duration::from_secs(15);
/// akort adapter key → the CLI it runs. Installed ones are registered with akortd as harnesses.
const ADAPTERS: &[(&str, &str)] = &[
    ("claude", "claude"),
    ("codex", "codex"),
    ("opencode", "opencode"),
    ("antigravity", "agy"),
];

pub struct AkortManager {
    enabled: bool,
    auto_update: bool,
    update_every: Duration,
    /// `CLANMAN_AKORTD_BIN`: user-provided akortd; never rebuilt or swapped.
    external_bin: Option<PathBuf>,
    extra_args: Vec<String>,
    root: PathBuf,
    state_dir: PathBuf,
    status: Mutex<AkortStatus>,
    store: Mutex<Option<AkortStore>>,
    /// Missions whose agent tree is subscribed (so commands can resolve agent threads).
    tree_interests: Mutex<BTreeSet<String>>,
    /// akortd must restart (new workspace) once idle, even without a new build.
    restart_wanted: Mutex<bool>,
    /// Upstream commit whose build failed; not retried until akort moves on.
    failed_rev: Mutex<Option<String>>,
    /// Installed harness CLIs were registered on the current connection.
    harnesses_synced: Mutex<bool>,
    /// CLIProxyAPI `(base_url, api_key)`: akortd's Claude workers reach models through it.
    claude_proxy: Mutex<Option<(String, String)>>,
    /// Agents already nudged into their first turn (see `kick_stuck_agents`).
    kicked: Mutex<BTreeSet<String>>,
    stuck_since: Mutex<BTreeMap<String, std::time::Instant>>,
    /// Workspace ids akortd was started with; new ones only resolve after an idle restart.
    booted_workspaces: Mutex<BTreeSet<String>>,
    /// Last model catalog seen by the REST handlers (for reconnect/revive route resolution).
    catalog: Mutex<ModelCatalog>,
    /// Cached route defaults so background revival needs no DB handle.
    defaults: Mutex<AkortRouteDefaults>,
    lifecycle: tokio::sync::Mutex<()>,
    wake: Notify,
}

impl AkortManager {
    pub fn new(data_dir: &Path) -> Self {
        let enabled = !matches!(
            std::env::var("CLANMAN_AKORT").as_deref(),
            Ok("0" | "off" | "false" | "no")
        );
        let external_bin = std::env::var_os("CLANMAN_AKORTD_BIN").map(PathBuf::from);
        let auto_update = external_bin.is_none()
            && !matches!(
                std::env::var("CLANMAN_AKORT_AUTO_UPDATE").as_deref(),
                Ok("0" | "off" | "false" | "no")
            );
        let update_every = Duration::from_secs(
            std::env::var("CLANMAN_AKORT_UPDATE_SECS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(120)
                .max(30),
        );
        let extra_args = std::env::var("CLANMAN_AKORTD_ARGS")
            .map(|s| s.split_whitespace().map(str::to_owned).collect())
            .unwrap_or_default();
        let root = std::env::var_os("CLANMAN_AKORT_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| data_dir.join("akort"));
        let state_dir = root.join("state");
        let status = AkortStatus {
            enabled,
            auto_update,
            state_dir: state_dir.display().to_string(),
            socket_path: state_dir.join("akortd.sock").display().to_string(),
            log_path: root.join("akortd.log").display().to_string(),
            ..Default::default()
        };
        Self {
            enabled,
            auto_update,
            update_every,
            external_bin,
            extra_args,
            root,
            state_dir,
            status: Mutex::new(status),
            store: Mutex::new(None),
            tree_interests: Mutex::new(BTreeSet::new()),
            restart_wanted: Mutex::new(false),
            failed_rev: Mutex::new(None),
            harnesses_synced: Mutex::new(false),
            claude_proxy: Mutex::new(None),
            kicked: Mutex::new(BTreeSet::new()),
            stuck_since: Mutex::new(BTreeMap::new()),
            booted_workspaces: Mutex::new(BTreeSet::new()),
            catalog: Mutex::new(ModelCatalog { groups: Vec::new() }),
            defaults: Mutex::new(AkortRouteDefaults::default()),
            lifecycle: tokio::sync::Mutex::new(()),
            wake: Notify::new(),
        }
    }

    /// Route akortd's Claude workers through CLIProxyAPI (applied on akortd's next start).
    pub fn set_claude_proxy(&self, base_url: &str, api_key: &str) {
        let (base, key) = (base_url.trim().trim_end_matches('/'), api_key.trim());
        let next = (!base.is_empty() && !key.is_empty()).then(|| (base.to_owned(), key.to_owned()));
        let mut cur = self.claude_proxy.lock().unwrap();
        if *cur != next {
            *cur = next;
            *self.restart_wanted.lock().unwrap() = true;
        }
    }

    /// Remember the latest model catalog from `/api/v1/models` (used when reviving agents).
    pub fn set_catalog(&self, catalog: &ModelCatalog) {
        *self.catalog.lock().unwrap() = catalog.clone();
    }

    fn catalog(&self) -> ModelCatalog {
        self.catalog.lock().unwrap().clone()
    }

    pub fn route_defaults(&self, db: &Store) -> AkortRouteDefaults {
        let parsed: AkortRouteDefaults = db
            .get_kv(DEFAULTS_KV)
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        *self.defaults.lock().unwrap() = parsed.clone();
        parsed
    }

    fn cached_defaults(&self) -> AkortRouteDefaults {
        self.defaults.lock().unwrap().clone()
    }

    pub fn set_route_defaults(&self, db: &Store, d: &AkortRouteDefaults) -> Result<()> {
        let clean = AkortRouteDefaults {
            coordinator_harness: clean_opt(d.coordinator_harness.as_deref()),
            coordinator_model: clean_opt(d.coordinator_model.as_deref()),
            agent_harness: clean_opt(d.agent_harness.as_deref()),
            agent_model: clean_opt(d.agent_model.as_deref()),
        };
        db.set_kv(DEFAULTS_KV, &serde_json::to_string(&clean)?)?;
        *self.defaults.lock().unwrap() = clean;
        // The Claude wrapper bakes in the subagent model: rebuild it on the next idle restart.
        *self.restart_wanted.lock().unwrap() = true;
        Ok(())
    }

    pub fn status(&self) -> AkortStatus {
        let mut s = self.status.lock().unwrap().clone();
        s.connected = self.store.lock().unwrap().is_some();
        s
    }

    /// Wake the supervisor now (manual "check for update").
    pub fn kick(&self) {
        self.wake.notify_one();
    }

    /// Start (or adopt) akortd now, e.g. from the mobile "Start Akort" button.
    pub async fn start_now(&self, db: &Store) -> Result<AkortStatus> {
        if !self.enabled {
            bail!("akortd integration is disabled (CLANMAN_AKORT=off)");
        }
        self.route_defaults(db);
        self.ensure_running(db).await?;
        if !*self.harnesses_synced.lock().unwrap() {
            let _ = self.sync_harnesses().await;
        }
        self.kick();
        Ok(self.status())
    }

    fn set_error(&self, err: Option<String>) {
        self.status.lock().unwrap().last_error = err;
    }

    fn store(&self) -> Result<AkortStore> {
        self.store
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| anyhow!("akortd is not connected"))
    }

    // ---------------------------------------------------------------- supervisor

    /// Supervisor loop: keep akortd running, connected and on the newest akort commit.
    pub async fn run(self: Arc<Self>, store: Store) {
        if !self.enabled {
            info!("akortd integration disabled (CLANMAN_AKORT=off)");
            return;
        }
        let _ = std::fs::create_dir_all(&self.state_dir);
        let kicker = self.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(5)).await;
                if let Err(e) = kicker.kick_stuck_agents().await {
                    tracing::debug!("akort kicker: {e:#}");
                }
            }
        });
        loop {
            if let Err(e) = self.tick(&store).await {
                warn!("akortd supervisor: {e:#}");
                self.set_error(Some(format!("{e:#}")));
            }
            tokio::select! {
                _ = tokio::time::sleep(self.update_every) => {}
                _ = self.wake.notified() => {}
            }
        }
    }

    async fn tick(&self, store: &Store) -> Result<()> {
        // 1. Track upstream and build any new commit in the background of this loop.
        if self.auto_update {
            match upstream_rev().await {
                Ok(rev) => {
                    {
                        let mut s = self.status.lock().unwrap();
                        s.upstream_rev = Some(rev.clone());
                        s.last_checked_at = Some(Utc::now());
                    }
                    let have = self.current_rev();
                    let pending = self.status.lock().unwrap().pending_rev.clone();
                    let failed = self.failed_rev.lock().unwrap().clone();
                    if have.as_deref() != Some(rev.as_str())
                        && pending.as_deref() != Some(rev.as_str())
                        && failed.as_deref() != Some(rev.as_str())
                    {
                        if let Err(e) = self.build(&rev).await {
                            *self.failed_rev.lock().unwrap() = Some(rev.clone());
                            // Keep serving the current build; surface the failure.
                            warn!("{e:#}");
                            self.set_error(Some(format!("{e:#}")));
                            self.ensure_running(store).await?;
                            return Ok(());
                        }
                        if have.is_none() {
                            // First install: nothing to drain, activate right away.
                            self.write_current(&rev)?;
                        } else {
                            self.status.lock().unwrap().pending_rev = Some(rev);
                        }
                    }
                }
                Err(e) => warn!("akort upstream check failed: {e:#}"),
            }
        }

        // 2. Make sure akortd runs and we're connected.
        self.ensure_running(store).await?;
        if !*self.harnesses_synced.lock().unwrap() {
            self.sync_harnesses().await?;
        }

        // 3. Swap onto a pending build (or apply new workspaces) once every agent is idle.
        let pending = self.status.lock().unwrap().pending_rev.clone();
        let restart_wanted = *self.restart_wanted.lock().unwrap();
        if (pending.is_some() || restart_wanted) && self.is_managed() && self.is_idle().await {
            if let Some(rev) = &pending {
                info!("akortd idle; updating to akort {}", short(rev));
                self.write_current(rev)?;
            }
            self.restart(store).await?;
            self.status.lock().unwrap().pending_rev = None;
            *self.restart_wanted.lock().unwrap() = false;
            self.gc_builds();
        }
        self.set_error(None);
        Ok(())
    }

    fn is_managed(&self) -> bool {
        self.status.lock().unwrap().managed
    }

    async fn is_idle(&self) -> bool {
        let Ok(missions) = self.list_missions_raw().await else {
            return false;
        };
        missions.iter().all(|m| {
            m.counts
                .as_ref()
                .is_none_or(|c| c.running + c.waiting + c.needs_you + c.queued == 0)
        })
    }

    async fn ensure_running(&self, store: &Store) -> Result<()> {
        let _guard = self.lifecycle.lock().await;
        let live = self.store.lock().unwrap().clone();
        if let Some(store) = live
            && (!self.is_managed() || self.pid_alive().is_some())
            && rpc(store
                .client()
                .list_environments(v1::ListEnvironmentsRequest::default()))
            .await
            .is_ok()
        {
            return Ok(());
        }
        // An akortd may already be serving the socket (ours from before a clanmand restart, or
        // one the user runs). Adopt it.
        if self.connect().await.is_ok() {
            let pid = self.pid_alive();
            // The running akortd was started with the workspaces known at that time; treat
            // everything in the store as booted so an adopted daemon stays usable.
            *self.booted_workspaces.lock().unwrap() = self.workspaces(store).into_keys().collect();
            let mut s = self.status.lock().unwrap();
            s.managed = pid.is_some();
            s.pid = pid.as_ref().map(|(p, _)| *p);
            s.running_rev = pid.and_then(|(_, rev)| rev);
            return Ok(());
        }
        *self.store.lock().unwrap() = None;
        self.start(store).await?;
        self.wait_connect().await
    }

    /// Register every installed harness CLI (claude, codex, opencode, agy) with akortd and
    /// ask it to discover their models, so missions can route to them.
    async fn sync_harnesses(&self) -> Result<()> {
        let store = self.store()?;
        let existing = rpc(store.client().list_harnesses(v1::ListHarnessesRequest {
            window: self.window(self.env_target(&store)),
        }))
        .await?
        .rows;
        for (adapter, cli) in ADAPTERS {
            if crate::harness::resolve_binary(cli).is_none() {
                continue;
            }
            let key = existing
                .iter()
                .find(|h| h.adapter_key == *adapter)
                .map(|h| h.harness_key.clone());
            let key = match key {
                Some(k) => k,
                None => {
                    let request = v1::RegisterHarnessRequest {
                        meta: Some(self.meta(self.env_target(&store))),
                        config_ref: Some(v1::Ref {
                            kind: (*adapter).into(),
                            id: (*adapter).into(),
                            revision: 0,
                            environment_id: store.scope().environment_id.clone(),
                        }),
                    };
                    if let Err(e) =
                        receipt(store.submit(akort_client::Command::RegisterHarness(request))).await
                    {
                        warn!("registering {adapter} with akortd: {e:#}");
                        continue;
                    }
                    info!("registered {adapter} harness with akortd");
                    (*adapter).to_owned()
                }
            };
            if existing
                .iter()
                .find(|h| h.harness_key == key)
                .is_none_or(|h| h.account_count == 0)
            {
                let request = v1::ConnectAccountRequest {
                    meta: Some(self.meta(self.env_target(&store))),
                    host_profile_ref: Some(v1::Ref {
                        kind: key.clone(),
                        id: format!("{key}-local"),
                        revision: 0,
                        environment_id: store.scope().environment_id.clone(),
                    }),
                };
                if let Err(e) =
                    receipt(store.submit(akort_client::Command::ConnectAccount(request))).await
                {
                    warn!("connecting {key} account in akortd: {e:#}");
                }
            }
            let request = v1::DiscoverModelsRequest {
                meta: Some(self.meta(v1::Target {
                    entity_id: Some(key),
                    ..self.env_target(&store)
                })),
            };
            let _ = receipt(store.submit(akort_client::Command::DiscoverModels(request))).await;
        }
        *self.harnesses_synced.lock().unwrap() = true;
        Ok(())
    }

    fn meta(&self, target: v1::Target) -> v1::CommandMeta {
        v1::CommandMeta {
            client_request_id: String::new(),
            target: Some(target),
            expected_revision: 0,
            device_id: DEVICE_ID.into(),
        }
    }

    /// A `claude` that talks to CLIProxyAPI. Workers run in a sandbox with a scrubbed
    /// environment that only mounts `/nix/store` read-only, so the wrapper goes there when nix
    /// is available (else next to akortd's data, which works for uncontained workers).
    fn claude_wrapper(
        &self,
        real: &Path,
        base: &str,
        key: &str,
        subagent_model: Option<&str>,
    ) -> Result<PathBuf> {
        let subagent_model = subagent_model.map(str::trim).filter(|m| !m.is_empty());
        let socat = self.socat();
        let target = proxy_socket_addr(base);
        let path = base
            .split_once("://")
            .map_or(base, |(_, r)| r)
            .split_once('/')
            .map(|(_, p)| format!("/{p}"))
            .unwrap_or_default();
        let real_s = real.display().to_string();
        let socat_s = socat
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        if [
            base,
            key,
            &real_s,
            &socat_s,
            &path,
            subagent_model.unwrap_or(""),
        ]
        .iter()
        .any(|v| v.contains('\''))
        {
            bail!("unexpected quote in CLIProxyAPI settings");
        }
        // akortd's sandbox only tunnels HTTPS (`CONNECT`) through its egress proxy, so a plain
        // `http://` CLIProxyAPI is relayed: socat listens on the sandbox's loopback and tunnels
        // each connection to CLIProxyAPI with CONNECT through `$HTTPS_PROXY`.
        let relay = match (&socat, target) {
            (Some(_), Some(addr)) if base.starts_with("http://") => format!(
                "if [ -n \"$HTTPS_PROXY\" ]; then\n  p=${{HTTPS_PROXY#*://}}; p=${{p%%/*}}\n  '{socat_s}' TCP-LISTEN:18317,bind=127.0.0.1,reuseaddr,fork PROXY:${{p%:*}}:{ip}:{port},proxyport=${{p##*:}} >/dev/null 2>&1 &\n  sleep 0.3\n  export ANTHROPIC_BASE_URL='http://127.0.0.1:18317{path}'\n  export NO_PROXY=127.0.0.1,localhost no_proxy=127.0.0.1,localhost\nfi\n",
                ip = addr.ip(),
                port = addr.port(),
            ),
            _ => String::new(),
        };
        // Claude Code's own Agent-tool subagents follow the agent route's model too, and akortd
        // launches Claude headless without granting its own `akort.*` MCP tools, so a coordinator
        // couldn't delegate (`--allowedTools` is variadic, hence appended after akortd's args).
        let subagent = subagent_model
            .map(|m| format!("export CLAUDE_CODE_SUBAGENT_MODEL='{m}'\n"))
            .unwrap_or_default();
        let script = format!(
            "#!/bin/sh\nunset ANTHROPIC_API_KEY\nexport ANTHROPIC_BASE_URL='{base}'\nexport ANTHROPIC_AUTH_TOKEN='{key}'\n{subagent}{relay}exec '{real_s}' \"$@\" --allowedTools mcp__akort\n"
        );
        let dir = self.root.join("bin");
        std::fs::create_dir_all(&dir)?;
        let local = dir.join("claude");
        std::fs::write(&local, &script)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&local, std::fs::Permissions::from_mode(0o700))?;
        }
        if crate::harness::resolve_binary("nix-store").is_some() {
            let out = std::process::Command::new("nix-store")
                .arg("--add")
                .arg(&local)
                .output()?;
            if out.status.success() {
                let p = String::from_utf8_lossy(&out.stdout).trim().to_owned();
                if !p.is_empty() {
                    return Ok(PathBuf::from(p));
                }
            }
        }
        Ok(local)
    }

    /// A socat binary visible inside akortd's sandbox (`/nix/store`), for the CLIProxyAPI relay.
    fn socat(&self) -> Option<PathBuf> {
        let in_store = |p: PathBuf| {
            let p = std::fs::canonicalize(&p).unwrap_or(p);
            p.starts_with("/nix/store").then_some(p)
        };
        if let Some(p) = crate::harness::resolve_binary("socat").and_then(in_store) {
            return Some(p);
        }
        crate::harness::resolve_binary("nix")?;
        let out = std::process::Command::new("nix")
            .args([
                "--extra-experimental-features",
                "nix-command flakes",
                "build",
                "--no-link",
                "--print-out-paths",
                "nixpkgs#socat",
            ])
            .output()
            .ok()?;
        let dir = String::from_utf8_lossy(&out.stdout)
            .trim()
            .lines()
            .last()?
            .to_owned();
        in_store(PathBuf::from(dir).join("bin/socat"))
    }

    fn binary(&self) -> Option<(PathBuf, Option<String>)> {
        if let Some(bin) = &self.external_bin {
            return Some((bin.clone(), None));
        }
        let rev = self.current_rev()?;
        let bin = self
            .root
            .join("builds")
            .join(&rev)
            .join("bin")
            .join("akortd");
        bin.is_file().then_some((bin, Some(rev)))
    }

    async fn start(&self, store: &Store) -> Result<()> {
        let Some((bin, rev)) = self
            .binary()
            .or_else(|| crate::harness::resolve_binary("akortd").map(|b| (b, None)))
        else {
            bail!(
                "no akortd binary yet{}",
                if self.auto_update {
                    " (first build in progress or failed; see build.log)"
                } else {
                    "; set CLANMAN_AKORTD_BIN or enable auto-update"
                }
            );
        };
        std::fs::create_dir_all(&self.state_dir)?;
        let log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.root.join("akortd.log"))?;
        let mut cmd = std::process::Command::new(&bin);
        cmd.arg("--state-dir").arg(&self.state_dir);
        let workspaces = self.workspaces(store);
        for (id, dir) in &workspaces {
            cmd.arg("--workspace").arg(format!("{id}={dir}"));
        }
        let proxy = self.claude_proxy.lock().unwrap().clone();
        for (adapter, cli) in ADAPTERS {
            let Some(path) = crate::harness::resolve_binary(cli) else {
                continue;
            };
            let path = std::fs::canonicalize(&path).unwrap_or(path);
            let bin = match (&proxy, *adapter) {
                (Some((base, key)), "claude") => match self.claude_wrapper(
                    &path,
                    base,
                    key,
                    self.route_defaults(store).agent_model.as_deref(),
                ) {
                    Ok(w) => w,
                    Err(e) => {
                        warn!("claude CLIProxyAPI wrapper: {e:#}");
                        path
                    }
                },
                _ => path,
            };
            cmd.arg("--adapter-bin")
                .arg(format!("{adapter}={}", bin.display()));
        }
        if let Some((base, _)) = &proxy
            && let Some(addr) = proxy_socket_addr(base)
        {
            // Let sandboxed workers reach a CLIProxyAPI on a private/LAN address.
            cmd.arg("--egress-trusted").arg(addr.to_string());
        }
        if let Some(bridge) = bin.parent().map(|d| d.join("akort-mcp-bridge"))
            && bridge.is_file()
        {
            cmd.arg("--mcp-bridge").arg(bridge);
        }
        cmd.args(&self.extra_args)
            .stdin(Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log);
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            // Own session (and process group): a clanmand restart, Ctrl-C or terminal hangup
            // doesn't take akortd and its agents down.
            // SAFETY: setsid is async-signal-safe and touches no Rust state.
            unsafe {
                cmd.pre_exec(|| {
                    if libc::setsid() == -1 {
                        return Err(std::io::Error::last_os_error());
                    }
                    Ok(())
                });
            }
        }
        let mut child = cmd
            .spawn()
            .with_context(|| format!("spawning {}", bin.display()))?;
        let pid = child.id();
        // Reap it when it exits (no zombies); the pid file is how we find it again.
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        std::fs::write(
            self.root.join("akortd.pid"),
            format!("{pid} {}", rev.clone().unwrap_or_default()),
        )?;
        info!("started akortd pid {pid} ({})", bin.display());
        *self.booted_workspaces.lock().unwrap() = workspaces.into_keys().collect();
        let mut s = self.status.lock().unwrap();
        s.managed = true;
        s.pid = Some(pid);
        s.running_rev = rev;
        s.binary_path = Some(bin.display().to_string());
        Ok(())
    }

    async fn wait_connect(&self) -> Result<()> {
        let mut last = anyhow!("akortd did not come up");
        for _ in 0..60 {
            tokio::time::sleep(Duration::from_millis(500)).await;
            match self.connect().await {
                Ok(()) => return Ok(()),
                Err(e) => last = e,
            }
        }
        Err(last.context(format!(
            "akortd not reachable; see {}",
            self.root.join("akortd.log").display()
        )))
    }

    async fn connect(&self) -> Result<()> {
        let connected = BackendMode::local_unix(&self.state_dir)
            .connect_with_token_file(None, OWNER, DEVICE_ID)
            .await
            .map_err(|e| anyhow!("connect akortd: {e}"))?;
        let envs = tokio::time::timeout(
            RPC_TIMEOUT,
            connected
                .client
                .list_environments(v1::ListEnvironmentsRequest::default()),
        )
        .await
        .map_err(|_| anyhow!("akortd timed out"))?
        .map_err(|e| anyhow!("akortd: {e}"))?;
        let environment_id = envs
            .at
            .as_ref()
            .map(|c| c.environment_id.clone())
            .filter(|id| !id.is_empty())
            .or_else(|| {
                envs.rows
                    .iter()
                    .find(|e| e.stale_since.is_none())
                    .and_then(|e| e.r#ref.as_ref())
                    .map(|r| r.id.clone())
            })
            .ok_or_else(|| anyhow!("akortd reported no environment"))?;
        let store = AkortStore::new(
            connected.client.clone(),
            DeviceScope {
                environment_id: environment_id.clone(),
                principal_id: OWNER.into(),
                device_id: DEVICE_ID.into(),
            },
        );
        store.open_environment_interest();
        store.open_interest(InterestSpec {
            interest_id: "clanman-routing".into(),
            collection: Collection::Routing,
            target: v1::Target {
                environment_id: environment_id.clone(),
                ..Default::default()
            },
            filter: String::new(),
            page_size: 500,
        });
        store.start();
        if let Some(old) = self.store.lock().unwrap().replace(store) {
            old.close();
        }
        self.tree_interests.lock().unwrap().clear();
        *self.harnesses_synced.lock().unwrap() = false;
        self.kick();
        self.status.lock().unwrap().environment_id = Some(environment_id);
        Ok(())
    }

    async fn restart(&self, store: &Store) -> Result<()> {
        let _guard = self.lifecycle.lock().await;
        if let Some(old) = self.store.lock().unwrap().take() {
            old.close();
        }
        if let Some((pid, _)) = self.pid_alive() {
            info!("stopping akortd pid {pid}");
            signal(pid, "TERM").await;
            for _ in 0..40 {
                tokio::time::sleep(Duration::from_millis(500)).await;
                if !process_alive(pid) {
                    break;
                }
            }
            if process_alive(pid) {
                signal(pid, "KILL").await;
            }
        }
        self.start(store).await?;
        drop(_guard);
        self.wait_connect().await
    }

    /// `(pid, rev)` of the akortd clanmand started, if it's still alive.
    fn pid_alive(&self) -> Option<(u32, Option<String>)> {
        let raw = std::fs::read_to_string(self.root.join("akortd.pid")).ok()?;
        let mut parts = raw.split_whitespace();
        let pid: u32 = parts.next()?.parse().ok()?;
        let rev = parts.next().map(str::to_owned);
        process_alive(pid).then_some((pid, rev))
    }

    fn current_rev(&self) -> Option<String> {
        std::fs::read_to_string(self.root.join("current"))
            .ok()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
    }

    fn write_current(&self, rev: &str) -> Result<()> {
        std::fs::create_dir_all(&self.root)?;
        std::fs::write(self.root.join("current"), rev)?;
        Ok(())
    }

    /// Build akortd + akort-mcp-bridge at `rev` into `builds/<rev>` (nix if present, else cargo).
    async fn build(&self, rev: &str) -> Result<()> {
        let out = self.root.join("builds").join(rev);
        if out.join("bin").join("akortd").is_file() {
            return Ok(());
        }
        std::fs::create_dir_all(self.root.join("builds"))?;
        self.status.lock().unwrap().building_rev = Some(rev.to_owned());
        info!("building akortd at akort {}", short(rev));
        let log_path = self.root.join("build.log");
        let log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)?;
        let mut cmd = if crate::harness::resolve_binary("nix").is_some() {
            let mut c = Command::new("nix");
            c.args([
                "--extra-experimental-features",
                "nix-command flakes",
                "build",
                &format!("github:akort-org/akort/{rev}#akort"),
                "--no-write-lock-file",
                "--out-link",
            ])
            .arg(&out);
            c
        } else {
            let mut c = Command::new("cargo");
            c.args([
                "install", "--git", AKORT_REPO, "--rev", rev, "--locked", "--root",
            ])
            .arg(&out)
            .args(["akort-daemon", "akort-mcp-bridge"]);
            c
        };
        let status = cmd
            .stdin(Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log)
            .kill_on_drop(true)
            .status()
            .await;
        self.status.lock().unwrap().building_rev = None;
        match status {
            Ok(s) if s.success() && out.join("bin").join("akortd").is_file() => {
                info!("built akortd {}", short(rev));
                Ok(())
            }
            Ok(s) => Err(anyhow!(
                "building akort {} failed ({s}); see {}",
                short(rev),
                log_path.display()
            )),
            Err(e) => Err(anyhow!("building akort {}: {e}", short(rev))),
        }
    }

    /// Drop builds other than the current and pending ones.
    fn gc_builds(&self) {
        let keep: BTreeSet<String> = [
            self.current_rev(),
            self.status.lock().unwrap().pending_rev.clone(),
        ]
        .into_iter()
        .flatten()
        .collect();
        let Ok(entries) = std::fs::read_dir(self.root.join("builds")) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if keep.contains(&name) {
                continue;
            }
            let path = entry.path();
            let _ = if path.is_symlink() {
                std::fs::remove_file(&path)
            } else {
                std::fs::remove_dir_all(&path)
            };
        }
    }

    fn workspaces(&self, store: &Store) -> BTreeMap<String, String> {
        store
            .get_kv(WORKSPACES_KV)
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    /// Connect a fresh account into `<harness>-default`. akortd's per-account launch window
    /// (`aimd_window`) never grows back in production, so after a handful of launches (or a
    /// burst of failed retries) every pin/launch on the old account is refused (`GateBlocked`).
    async fn fresh_account(&self, store: &AkortStore, harness: &str) -> Result<String> {
        let key = format!(
            "{harness}-local-{}",
            &uuid::Uuid::new_v4().simple().to_string()[..8]
        );
        let request = v1::ConnectAccountRequest {
            meta: Some(self.meta(self.env_target(store))),
            host_profile_ref: Some(v1::Ref {
                kind: harness.to_owned(),
                id: key.clone(),
                revision: 0,
                environment_id: store.scope().environment_id.clone(),
            }),
        };
        receipt(store.submit(akort_client::Command::ConnectAccount(request))).await?;
        info!("connected fresh akort account {key}");
        Ok(key)
    }

    /// Queued items for one agent thread, oldest first.
    async fn queue_items(&self, store: &AkortStore, thread_id: &str) -> Result<Vec<v1::QueueItem>> {
        let rows = rpc(store.client().list_queue(v1::ListQueueRequest {
            window: self.window(v1::Target {
                thread_id: Some(thread_id.to_owned()),
                ..self.env_target(store)
            }),
        }))
        .await?
        .rows;
        let mut items: Vec<v1::QueueItem> = rows
            .into_iter()
            .filter(|q| q.thread_id == thread_id)
            .collect();
        items.sort_by(|a, b| a.order_key.cmp(&b.order_key));
        Ok(items)
    }

    async fn remove_queue_item(
        &self,
        store: &AkortStore,
        thread_id: &str,
        item: &v1::QueueItem,
    ) -> Result<()> {
        let item_id = rid(&item.r#ref);
        let request = v1::EditQueueRequest {
            meta: Some(v1::CommandMeta {
                client_request_id: uuid::Uuid::now_v7().to_string(),
                target: Some(v1::Target {
                    thread_id: Some(thread_id.to_owned()),
                    entity_id: Some(item_id.clone()),
                    ..self.env_target(store)
                }),
                expected_revision: item.r#ref.as_ref().map_or(0, |r| r.revision),
                device_id: DEVICE_ID.into(),
            }),
            item_id,
            edit: Some(v1::edit_queue_request::Edit::Remove(Default::default())),
            before_id: None,
        };
        receipt(store.client().edit_queue(request))
            .await
            .context("removing a queued akort message")?;
        Ok(())
    }

    /// The active (latest) turn of a thread, from its transcript.
    async fn current_turn_id(&self, store: &AkortStore, thread_id: &str) -> Result<Option<String>> {
        let target = v1::Target {
            thread_id: Some(thread_id.to_owned()),
            ..self.env_target(store)
        };
        let rows = rpc(store.client().list_transcript(v1::ListTranscriptRequest {
            window: self.window(target),
            bounds: None,
        }))
        .await?
        .rows;
        Ok(rows
            .into_iter()
            .filter(|t| !t.turn_id.is_empty())
            .max_by_key(|t| t.ordinal)
            .map(|t| t.turn_id))
    }

    /// Latest owner-authored text on a thread, used to replay a task after a restart.
    async fn last_owner_text(&self, store: &AkortStore, thread_id: &str) -> Result<Option<String>> {
        let target = v1::Target {
            thread_id: Some(thread_id.to_owned()),
            ..self.env_target(store)
        };
        let mut rows = rpc(store.client().list_transcript(v1::ListTranscriptRequest {
            window: self.window(target),
            bounds: None,
        }))
        .await?
        .rows;
        rows.sort_by_key(|t| t.ordinal);
        Ok(rows.into_iter().rev().find_map(|t| match t.body {
            Some(v1::transcript_item::Body::Text(seg))
                if seg.author_role
                    == Some(v1::TranscriptSpeakerRole::TranscriptSpeakerOwner as i32) =>
            {
                (!seg.text.trim().is_empty()).then_some(seg.text)
            }
            _ => None,
        }))
    }

    async fn find_agent(&self, agent_id: &str) -> Result<Option<AkortAgent>> {
        self.find_agent_where(|a| a.id == agent_id).await
    }

    async fn find_agent_by_thread(&self, thread_id: &str) -> Result<Option<AkortAgent>> {
        self.find_agent_where(|a| a.thread_id == thread_id).await
    }

    async fn find_agent_where<F>(&self, mut matches: F) -> Result<Option<AkortAgent>>
    where
        F: FnMut(&AkortAgent) -> bool,
    {
        for m in self.list_missions_raw().await? {
            let detail = self.mission(&rid(&m.r#ref)).await?;
            if let Some(a) = detail.agents.into_iter().find(|a| matches(a)) {
                return Ok(Some(a));
            }
        }
        Ok(None)
    }

    /// Make sure `agent_id` is pinned to `expected` (when given), creating a fresh account if
    /// akortd could not re-pin it (its per-account launch window never refills).
    async fn ensure_route(
        &self,
        store: &AkortStore,
        agent_id: &str,
        expected: Option<(String, String)>,
    ) -> Result<()> {
        let current = self.find_agent(agent_id).await?.and_then(|a| {
            a.harness
                .zip(a.model)
                .filter(|(h, m)| !h.is_empty() && !m.is_empty())
        });
        let desired = match expected {
            Some(route) => Some(route),
            None => current.clone().or_else(|| {
                let d = self.cached_defaults();
                let h = d.agent_harness.or(d.coordinator_harness)?;
                let m = d
                    .agent_model
                    .or(d.coordinator_model)
                    .or_else(|| catalog_models(&self.catalog(), &h).into_iter().next())?;
                Some((h, m))
            }),
        };
        let Some((harness, model)) = desired else {
            return Ok(());
        };
        if current.as_ref() == Some(&(harness.clone(), model.clone())) {
            return Ok(());
        }
        let route = make_route(store, &harness, &model);
        let pin = |route: v1::RouteTarget| {
            let store = store.clone();
            let agent_id = agent_id.to_owned();
            async move {
                receipt(store.set_agent_route(
                    &agent_id,
                    route,
                    v1::ContextPolicy::Keep,
                    v1::RouteApplyTiming::NextTurn,
                    None,
                ))
                .await
            }
        };
        if pin(route.clone()).await.is_err() {
            // The harness's accounts are out of launch capacity; add a fresh one to the pool.
            self.fresh_account(store, &harness).await?;
            pin(route).await?;
        }
        Ok(())
    }

    /// Start a clean turn with `text` on an agent akortd left queued or half-started.
    ///
    /// akortd refuses `Send` while an agent is marked running/queued, and queued items are not
    /// drained when a turn settles. Stop → drop the stale queue → Send → Resume is the supported
    /// path that carries a pending Send across the resume fence into a live turn.
    async fn start_agent_turn(
        &self,
        store: &AkortStore,
        agent: &AkortAgent,
        text: &str,
        expected_route: Option<(String, String)>,
        fresh_first: bool,
    ) -> Result<AkortReceipt> {
        if fresh_first && let Some((harness, _)) = &expected_route {
            self.fresh_account(store, harness).await?;
        }
        let _ = receipt(store.stop_agent(&agent.id, "")).await;
        for item in self.queue_items(store, &agent.thread_id).await? {
            if item.claim_id.is_none()
                && let Err(e) = self.remove_queue_item(store, &agent.thread_id, &item).await
            {
                warn!(
                    "akort agent {}: dropping stale queued message: {e:#}",
                    agent.id
                );
            }
        }
        // Install the pin while stopped, before the Send is minted: the Send's origin fence
        // carries the pin generation that Resume continues it onto.
        self.ensure_route(store, &agent.id, expected_route).await?;
        let sent = receipt(store.send_message(&agent.thread_id, text)).await?;
        receipt(store.resume_agent(&agent.id)).await?;
        Ok(sent)
    }

    /// Re-pin a stuck agent to a fresh account and deliver the task it never got to run.
    pub async fn revive(&self, agent_id: &str) -> Result<AkortReceipt> {
        let store = self.store()?;
        let agent = self
            .find_agent(agent_id)
            .await?
            .ok_or_else(|| anyhow!("unknown akort agent {agent_id}"))?;
        let expected = match (&agent.harness, &agent.model) {
            (Some(h), Some(m)) if !h.is_empty() && !m.is_empty() => Some((h.clone(), m.clone())),
            _ => None,
        };
        let harness = expected
            .as_ref()
            .map(|(h, _)| h.clone())
            .unwrap_or_else(|| {
                let d = self.cached_defaults();
                d.agent_harness
                    .or(d.coordinator_harness)
                    .unwrap_or_else(|| "claude".into())
            });
        self.fresh_account(&store, &harness).await?;
        let text = match self
            .queue_items(&store, &agent.thread_id)
            .await?
            .into_iter()
            .find(|q| q.claim_id.is_none() && !q.text_preview.trim().is_empty())
        {
            Some(item) => item.text_preview,
            None => self
                .last_owner_text(&store, &agent.thread_id)
                .await?
                .unwrap_or_default(),
        };
        if text.trim().is_empty() {
            let _ = receipt(store.stop_agent(agent_id, "")).await;
            return receipt(store.resume_agent(agent_id)).await;
        }
        self.start_agent_turn(&store, &agent, &text, expected, false)
            .await
    }

    /// Unstick agents akortd never starts: a spawned agent's task is queued and never sent,
    /// and an account's launch window fills up and never grows back.
    ///
    /// An agent marked running/queued that has produced nothing for 20s gets its queued task
    /// re-delivered on a fresh account (once per agent).
    async fn kick_stuck_agents(&self) -> Result<()> {
        let mut seen_now = BTreeSet::new();
        for m in self.list_missions_raw().await? {
            let busy = m.counts.as_ref().is_some_and(|c| c.running + c.queued > 0);
            if m.archived || !busy {
                continue;
            }
            let detail = self.mission(&rid(&m.r#ref)).await?;
            for a in detail.agents {
                if !matches!(a.state.as_str(), "running" | "queued")
                    || self.kicked.lock().unwrap().contains(&a.id)
                {
                    continue;
                }
                let tr = self.transcript(&a.thread_id).await?;
                let silent = tr.items.iter().all(|i| {
                    i.kind == "text" && matches!(i.author.as_deref(), Some("Owner" | "you"))
                });
                if !silent {
                    continue;
                }
                seen_now.insert(a.id.clone());
                let first = *self
                    .stuck_since
                    .lock()
                    .unwrap()
                    .entry(a.id.clone())
                    .or_insert_with(std::time::Instant::now);
                if first.elapsed() < Duration::from_secs(20) {
                    continue;
                }
                self.kicked.lock().unwrap().insert(a.id.clone());
                info!("akort agent {} never started; reviving it", a.id);
                if let Err(e) = self.revive(&a.id).await {
                    warn!("reviving akort agent {}: {e:#}", a.id);
                }
            }
        }
        self.stuck_since
            .lock()
            .unwrap()
            .retain(|id, _| seen_now.contains(id));
        Ok(())
    }

    // ---------------------------------------------------------------- reads

    fn env_target(&self, store: &AkortStore) -> v1::Target {
        v1::Target {
            environment_id: store.scope().environment_id.clone(),
            ..Default::default()
        }
    }

    fn window(&self, target: v1::Target) -> Option<v1::Window> {
        Some(v1::Window {
            target: Some(target),
            page: Some(v1::PageRequest {
                page_size: 500,
                page_token: String::new(),
            }),
            ..Default::default()
        })
    }

    async fn list_missions_raw(&self) -> Result<Vec<v1::Mission>> {
        let store = self.store()?;
        let req = v1::ListMissionsRequest {
            window: self.window(self.env_target(&store)),
        };
        Ok(rpc(store.client().list_missions(req)).await?.rows)
    }

    pub async fn overview(
        &self,
        store_db: &Store,
        catalog: &ModelCatalog,
    ) -> Result<AkortOverview> {
        let status = self.status();
        let defaults = self.route_defaults(store_db);
        if !status.connected {
            return Ok(AkortOverview {
                status,
                defaults,
                ..Default::default()
            });
        }
        let store = self.store()?;
        let client = store.client();
        let target = self.env_target(&store);
        let (projects, missions, harnesses, models, requests) = tokio::join!(
            rpc(client.list_projects(v1::ListProjectsRequest {
                window: self.window(target.clone()),
            })),
            rpc(client.list_missions(v1::ListMissionsRequest {
                window: self.window(target.clone()),
            })),
            rpc(client.list_harnesses(v1::ListHarnessesRequest {
                window: self.window(target.clone()),
            })),
            rpc(client.list_models(v1::ListModelsRequest {
                window: self.window(target.clone()),
                harness_key: None,
            })),
            rpc(client.list_requests(v1::ListRequestsRequest {
                window: self.window(target.clone()),
            })),
        );
        let workspaces = self.workspaces(store_db);
        let projects = projects?
            .rows
            .into_iter()
            .map(|p| {
                let workspace_id = p
                    .workspace_ref
                    .as_ref()
                    .map(|r| r.id.clone())
                    .unwrap_or_default();
                AkortProject {
                    id: rid(&p.r#ref),
                    name: p.name,
                    workspace_path: workspaces.get(&workspace_id).cloned(),
                    workspace_id,
                }
            })
            .collect();
        let missions = missions?.rows.into_iter().map(map_mission).collect();
        let models = models.map(|m| m.rows).unwrap_or_default();
        let harnesses = harnesses?
            .rows
            .into_iter()
            .map(|h| AkortHarness {
                models: {
                    let mut list: Vec<AkortModel> = models
                        .iter()
                        .filter(|m| m.harness_key == h.harness_key)
                        .map(|m| AkortModel {
                            key: m.model_key.clone(),
                            label: if m.label.is_empty() {
                                m.model_key.clone()
                            } else {
                                m.label.clone()
                            },
                        })
                        .collect();
                    // akortd doesn't discover models yet: offer clanman's catalog for the harness.
                    for m in catalog_models(catalog, &h.adapter_key) {
                        if !list.iter().any(|x| x.key == m) {
                            list.push(AkortModel {
                                label: m.clone(),
                                key: m,
                            });
                        }
                    }
                    list
                },
                connected: h.connection != Some(v1::HarnessConnection::Disabled as i32),
                key: h.harness_key,
                label: h.label,
                adapter: h.adapter_key,
            })
            .collect();
        let requests = requests
            .map(|r| r.rows)
            .unwrap_or_default()
            .into_iter()
            .filter(|r| r.resolution.is_none())
            .map(map_request)
            .collect();
        Ok(AkortOverview {
            status,
            projects,
            missions,
            harnesses,
            requests,
            defaults,
        })
    }

    fn ensure_tree_interest(&self, store: &AkortStore, mission_id: &str, root_id: &str) {
        if !self
            .tree_interests
            .lock()
            .unwrap()
            .insert(mission_id.to_owned())
        {
            return;
        }
        store.open_interest(InterestSpec {
            interest_id: format!("clanman-tree-{mission_id}"),
            collection: Collection::Agents,
            target: v1::Target {
                environment_id: store.scope().environment_id.clone(),
                mission_id: Some(mission_id.to_owned()),
                entity_id: Some(root_id.to_owned()),
                ..Default::default()
            },
            filter: String::new(),
            page_size: 500,
        });
    }

    pub async fn mission(&self, mission_id: &str) -> Result<AkortMissionDetail> {
        let store = self.store()?;
        let mission = self
            .list_missions_raw()
            .await?
            .into_iter()
            .find(|m| rid(&m.r#ref) == mission_id)
            .ok_or_else(|| anyhow!("unknown mission {mission_id}"))?;
        self.ensure_tree_interest(&store, mission_id, &mission.root_id);
        let target = v1::Target {
            mission_id: Some(mission_id.to_owned()),
            entity_id: Some(mission.root_id.clone()),
            ..self.env_target(&store)
        };
        let rows = rpc(store.client().list_subtree(v1::ListSubtreeRequest {
            window: self.window(target),
            root_id: mission.root_id.clone(),
            min_depth: 0,
            max_depth: 64,
        }))
        .await?
        .rows;
        let snapshot = store.snapshot();
        let agents = order_tree(&mission.root_id, rows)
            .into_iter()
            .map(|(depth, a)| {
                let id = rid(&a.r#ref);
                let route = snapshot.pins.get(&id).and_then(|p| p.route.clone());
                AkortAgent {
                    parent_id: a.parent_id.clone().filter(|p| !p.is_empty()),
                    thread_id: a.thread_id.clone(),
                    title: a.title.clone(),
                    role: a.role_key.clone(),
                    state: agent_state(a.state),
                    child_count: a.child_count,
                    depth,
                    harness: route
                        .as_ref()
                        .map(|r| r.harness_key.clone())
                        .filter(|s| !s.is_empty()),
                    model: route.map(|r| r.model_key).filter(|s| !s.is_empty()),
                    id,
                }
            })
            .collect();
        Ok(AkortMissionDetail {
            mission: map_mission(mission),
            agents,
        })
    }

    pub async fn transcript(&self, thread_id: &str) -> Result<AkortTranscript> {
        let store = self.store()?;
        let target = v1::Target {
            thread_id: Some(thread_id.to_owned()),
            ..self.env_target(&store)
        };
        let rows = rpc(store.client().list_transcript(v1::ListTranscriptRequest {
            window: self.window(target),
            // akortd doesn't serve bounded transcript reads yet; page the window instead.
            bounds: None,
        }))
        .await?
        .rows;
        let mut items: Vec<AkortTranscriptItem> = rows.into_iter().map(map_transcript).collect();
        items.sort_by_key(|i| i.ordinal);
        if items.len() > 300 {
            items.drain(..items.len() - 300);
        }
        Ok(AkortTranscript {
            thread_id: thread_id.to_owned(),
            items,
        })
    }

    pub async fn accounts(&self) -> Result<Vec<AkortAccount>> {
        let store = self.store()?;
        let snapshot = store.snapshot();
        let rows = rpc(store.client().list_accounts(v1::ListAccountsRequest {
            window: self.window(self.env_target(&store)),
            harness_key: None,
            pool_key: None,
        }))
        .await?
        .rows;
        Ok(rows
            .into_iter()
            .map(|a| {
                let id = rid(&a.r#ref);
                AkortAccount {
                    active_pins: snapshot.pins_on(&id) as u64,
                    status: match a
                        .status
                        .and_then(|s| v1::AccountLifecycleStatus::try_from(s).ok())
                    {
                        Some(v1::AccountLifecycleStatus::AccountStatusDraining) => "draining",
                        Some(v1::AccountLifecycleStatus::AccountStatusCooldown) => "cooldown",
                        Some(v1::AccountLifecycleStatus::AccountStatusDisabled) => "disabled",
                        Some(v1::AccountLifecycleStatus::AccountStatusDisconnected) => {
                            "disconnected"
                        }
                        _ => "active",
                    }
                    .into(),
                    health: a
                        .health
                        .and_then(|h| v1::AccountHealth::try_from(h).ok())
                        .map(|h| {
                            match h {
                                v1::AccountHealth::Healthy => "healthy",
                                v1::AccountHealth::Degraded => "degraded",
                                v1::AccountHealth::Unhealthy => "unhealthy",
                                v1::AccountHealth::Unknown => "unknown",
                            }
                            .to_owned()
                        }),
                    reset_at: a
                        .resets_at
                        .and_then(|t| DateTime::<Utc>::from_timestamp(t.seconds, 0)),
                    measured_at: a
                        .measured_at
                        .and_then(|t| DateTime::<Utc>::from_timestamp(t.seconds, 0)),
                    slots_used: a.slots_used,
                    slots_total: a.slots_total,
                    harness: a.harness_key,
                    label: a.label,
                    id,
                }
            })
            .collect())
    }

    pub async fn set_account_status(
        &self,
        account_id: &str,
        req: AkortAccountStatusRequest,
    ) -> Result<AkortReceipt> {
        let store = self.store()?;
        let account = self
            .accounts()
            .await?
            .into_iter()
            .find(|a| a.id == account_id)
            .ok_or_else(|| anyhow!("unknown akort account {account_id}"))?;
        let status = match req.status.as_str() {
            "active" => v1::AccountLifecycleStatus::AccountStatusActive,
            "draining" => v1::AccountLifecycleStatus::AccountStatusDraining,
            "cooldown" => v1::AccountLifecycleStatus::AccountStatusCooldown,
            "disabled" => v1::AccountLifecycleStatus::AccountStatusDisabled,
            "disconnected" => v1::AccountLifecycleStatus::AccountStatusDisconnected,
            other => bail!("unknown account status {other}"),
        };
        let drain = match req.drain_policy.as_deref() {
            Some("force_migrate_pins") | Some("force_migrate") => {
                v1::AccountDrainPolicy::AccountDrainForceMigratePins
            }
            _ => v1::AccountDrainPolicy::AccountDrainKeepPins,
        };
        receipt(store.set_account_status(&account.harness, account_id, status, drain)).await
    }

    /// Route defaults presented as the fallback chain for the mobile routing screen.
    pub fn fallback_policy(&self, db: &Store, catalog: &ModelCatalog) -> AkortFallbackPolicy {
        let defaults = self.route_defaults(db);
        let coord_h = defaults
            .coordinator_harness
            .or(defaults.agent_harness.clone())
            .unwrap_or_else(|| "claude".into());
        let coord_m = defaults
            .coordinator_model
            .or_else(|| catalog_models(catalog, &coord_h).into_iter().next());
        let agent_h = defaults.agent_harness.unwrap_or_else(|| coord_h.clone());
        let agent_m = defaults
            .agent_model
            .or_else(|| (agent_h == coord_h).then(|| coord_m.clone()).flatten())
            .or_else(|| catalog_models(catalog, &agent_h).into_iter().next());
        let label = |h: &str| {
            catalog
                .groups
                .iter()
                .find(|g| {
                    let g = match g.id.as_str() {
                        "agy" => "antigravity",
                        "open_code" => "opencode",
                        other => other,
                    };
                    g == h
                })
                .map(|g| g.label.clone())
                .filter(|l| !l.is_empty())
                .unwrap_or_else(|| h.to_owned())
        };
        let entry = |id: &str, pool: &str, h: &str, m: Option<String>| AkortFallbackEntry {
            id: id.into(),
            harness: h.into(),
            harness_display: label(h),
            model: m.unwrap_or_default(),
            effort: "default".into(),
            pool_label: pool.into(),
        };
        AkortFallbackPolicy {
            scope_label: "Route defaults".into(),
            revision: 1,
            entries: vec![
                entry("coordinator", "coordinator", &coord_h, coord_m),
                entry("agents", "agents", &agent_h, agent_m),
            ],
            on_macro_quota: true,
            on_provider_outage_after_secs: None,
            on_model_error: true,
            on_offline_use_local: false,
            failback_policy: "new_agents_immediately".into(),
        }
    }

    /// Save the mobile fallback chain back into the stored route defaults.
    pub fn set_fallback_policy(
        &self,
        db: &Store,
        policy: &AkortFallbackPolicy,
    ) -> Result<AkortFallbackPolicy> {
        let mut defaults = self.route_defaults(db);
        let entry_for = |pool: &str| {
            policy
                .entries
                .iter()
                .find(|e| e.pool_label == pool && !e.harness.trim().is_empty())
        };
        if let Some(e) = entry_for("coordinator") {
            defaults.coordinator_harness = Some(e.harness.clone());
            defaults.coordinator_model = clean_opt(Some(&e.model));
        }
        if let Some(e) = entry_for("agents") {
            defaults.agent_harness = Some(e.harness.clone());
            defaults.agent_model = clean_opt(Some(&e.model));
        }
        self.set_route_defaults(db, &defaults)?;
        Ok(policy.clone())
    }

    // ---------------------------------------------------------------- commands

    pub async fn create_project(
        &self,
        db: &Store,
        req: AkortCreateProjectRequest,
    ) -> Result<AkortReceipt> {
        let dir = std::fs::canonicalize(req.workspace_path.trim())
            .with_context(|| format!("workspace {}", req.workspace_path))?;
        if !dir.is_dir() {
            bail!("{} is not a directory", dir.display());
        }
        let dir_s = dir.display().to_string();
        let mut ws = self.workspaces(db);
        let id = match ws.iter().find(|(_, d)| **d == dir_s) {
            Some((id, _)) => id.clone(),
            None => {
                let id = workspace_id(&dir);
                ws.insert(id.clone(), dir_s);
                db.set_kv(WORKSPACES_KV, &serde_json::to_string(&ws)?)?;
                // akortd resolves workspaces from its command line: restart to pick it up.
                if self.is_managed() && self.is_idle().await {
                    self.restart(db).await?;
                } else {
                    *self.restart_wanted.lock().unwrap() = true;
                    self.kick();
                }
                id
            }
        };
        let store = self.store()?;
        let request = v1::CreateProjectRequest {
            meta: Some(v1::CommandMeta {
                client_request_id: String::new(),
                target: Some(self.env_target(&store)),
                expected_revision: 0,
                device_id: DEVICE_ID.into(),
            }),
            workspace_ref: Some(v1::Ref {
                kind: "workspace".into(),
                id,
                revision: 0,
                environment_id: store.scope().environment_id.clone(),
            }),
        };
        receipt(store.submit(akort_client::Command::CreateProject(request))).await
    }

    async fn project_workspace_id(
        &self,
        store: &AkortStore,
        project_id: &str,
    ) -> Result<Option<String>> {
        let rows = rpc(store.client().list_projects(v1::ListProjectsRequest {
            window: self.window(self.env_target(store)),
        }))
        .await?
        .rows;
        Ok(rows
            .into_iter()
            .find(|p| rid(&p.r#ref) == project_id)
            .and_then(|p| p.workspace_ref.map(|w| w.id))
            .filter(|id| !id.is_empty()))
    }

    pub async fn create_mission(
        &self,
        db: &Store,
        req: AkortCreateMissionRequest,
        catalog: &ModelCatalog,
    ) -> Result<AkortReceipt> {
        let mut store = self.store()?;
        let defaults = self.route_defaults(db);
        // A project added while akortd was busy is only in akortd's resolver after an idle restart.
        if let Some(workspace_id) = self.project_workspace_id(&store, &req.project_id).await?
            && !self
                .booted_workspaces
                .lock()
                .unwrap()
                .contains(&workspace_id)
        {
            if self.is_managed() && self.is_idle().await {
                self.restart(db).await?;
                store = self.store()?;
            } else {
                *self.restart_wanted.lock().unwrap() = true;
                self.kick();
                bail!(
                    "project {workspace_id} is waiting for akortd to restart once running agents go idle; try again then"
                );
            }
        }
        let (coord_h, coord_m) = pick(
            req.harness.as_deref(),
            req.model.as_deref(),
            defaults.coordinator_harness.as_deref(),
            defaults.coordinator_model.as_deref(),
        );
        let route = self
            .resolve_route(&store, catalog, coord_h, coord_m)
            .await?;
        let goal = req.goal.trim().to_owned();
        let title = req
            .title
            .clone()
            .filter(|t| !t.trim().is_empty())
            .or_else(|| (!goal.is_empty()).then(|| goal.chars().take(60).collect()))
            .or_else(|| Some("Mission".into()));
        // akortd records a create-time goal but never sends it to the coordinator, so create the
        // mission idle and deliver the goal as the coordinator's first turn.
        let out = receipt(store.create_mission(
            &req.project_id,
            "",
            title,
            if req.full_access {
                v1::RuntimeMode::FullAccess
            } else {
                v1::RuntimeMode::ApprovalRequired
            },
            v1::InteractionMode::Default,
            if req.isolated_worktrees {
                v1::WorktreePolicy::IsolatedPerLane
            } else {
                v1::WorktreePolicy::SharedCheckout
            },
            Some(route.clone()),
        ))
        .await?;
        let Some(mission_id) = out.result_id.clone() else {
            return Ok(out);
        };
        let (agent_h, agent_m) = pick(
            req.agent_harness.as_deref(),
            req.agent_model.as_deref(),
            defaults.agent_harness.as_deref(),
            defaults.agent_model.as_deref(),
        );
        let agent_route = if agent_h.is_some() || agent_m.is_some() {
            self.resolve_route(
                &store,
                catalog,
                agent_h.or(Some(route.harness_key.as_str())),
                agent_m,
            )
            .await?
        } else {
            route.clone()
        };
        self.set_mission_policy(&store, catalog, &mission_id, agent_route)
            .await?;
        if !goal.is_empty() {
            let detail = self.mission(&mission_id).await?;
            let coordinator = detail
                .agents
                .first()
                .cloned()
                .ok_or_else(|| anyhow!("mission has no coordinator"))?;
            // The tree interest must be live so the store can target the coordinator's thread.
            for _ in 0..30 {
                if store
                    .snapshot()
                    .agent_by_thread(&coordinator.thread_id)
                    .is_some()
                {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            let coord_route = (route.harness_key.clone(), route.model_key.clone());
            self.start_agent_turn(&store, &coordinator, &goal, Some(coord_route), false)
                .await?;
        }
        Ok(out)
    }

    /// Route every agent of `mission_id` that has no explicit route: `primary` first, then the
    /// other installed harnesses, so akort's cross-family gates (e.g. reviewers) find a route.
    async fn set_mission_policy(
        &self,
        store: &AkortStore,
        catalog: &ModelCatalog,
        mission_id: &str,
        primary: v1::RouteTarget,
    ) -> Result<()> {
        let mut entries = Vec::new();
        for (i, harness) in self
            .registered_harnesses(store)
            .await?
            .into_iter()
            .filter(|h| *h != primary.harness_key)
            .enumerate()
        {
            let Some(model) = catalog_models(catalog, &harness).into_iter().next() else {
                continue;
            };
            entries.push(v1::FallbackEntry {
                ordinal: i as u64 + 1,
                route: Some(make_route(store, &harness, &model)),
                trigger_override: Some(v1::FallbackTrigger {
                    on_macro_quota: true,
                    on_model_error: true,
                    ..Default::default()
                }),
                ..Default::default()
            });
        }
        let policy = v1::FallbackPolicy {
            scope: Some(v1::fallback_policy::Scope::MissionId(mission_id.to_owned())),
            primary: Some(primary),
            trigger: Some(v1::FallbackTrigger {
                on_macro_quota: true,
                on_model_error: true,
                ..Default::default()
            }),
            ..Default::default()
        };
        receipt(store.set_fallback_policy(policy, entries)).await?;
        Ok(())
    }

    /// Installed akort harness keys, most preferred first.
    async fn registered_harnesses(&self, store: &AkortStore) -> Result<Vec<String>> {
        let rows = rpc(store.client().list_harnesses(v1::ListHarnessesRequest {
            window: self.window(self.env_target(store)),
        }))
        .await?
        .rows;
        let mut keys: Vec<String> = ADAPTERS
            .iter()
            .filter_map(|(adapter, _)| {
                rows.iter()
                    .find(|h| h.adapter_key == *adapter)
                    .map(|h| h.harness_key.clone())
            })
            .collect();
        for h in rows {
            if !keys.contains(&h.harness_key) {
                keys.push(h.harness_key);
            }
        }
        Ok(keys)
    }

    /// A concrete route: akortd only runs agents pinned to harness + model + pool. Missing
    /// harness = first installed one (Claude first); missing model = clanman's catalog default.
    async fn resolve_route(
        &self,
        store: &AkortStore,
        catalog: &ModelCatalog,
        harness: Option<&str>,
        model: Option<&str>,
    ) -> Result<v1::RouteTarget> {
        let harness = match harness.map(str::trim).filter(|h| !h.is_empty()) {
            Some(h) => h.to_owned(),
            None => self
                .registered_harnesses(store)
                .await?
                .into_iter()
                .next()
                .ok_or_else(|| anyhow!("no harness is registered with akortd (install claude, codex, opencode or agy)"))?,
        };
        let model = match model.map(str::trim).filter(|m| !m.is_empty()) {
            Some(m) => m.to_owned(),
            None => catalog_models(catalog, &harness)
                .into_iter()
                .next()
                .ok_or_else(|| anyhow!("pick a model for {harness}"))?,
        };
        Ok(make_route(store, &harness, &model))
    }

    pub async fn spawn(
        &self,
        db: &Store,
        mut req: AkortSpawnRequest,
        catalog: &ModelCatalog,
    ) -> Result<AkortReceipt> {
        if req.harness.as_deref().is_none_or(|h| h.trim().is_empty()) {
            let d = self.route_defaults(db);
            req.harness = d.agent_harness;
            req.model = req.model.or(d.agent_model);
        }
        let store = self.store()?;
        let explicit = req.harness.as_deref().is_some_and(|h| !h.trim().is_empty());
        let route = if explicit {
            Some(
                self.resolve_route(
                    &store,
                    catalog,
                    req.harness.as_deref(),
                    req.model.as_deref(),
                )
                .await?,
            )
        } else {
            None
        };
        let task = req.task.clone().filter(|t| !t.trim().is_empty());
        let request = v1::SpawnRequest {
            meta: Some(v1::CommandMeta {
                client_request_id: String::new(),
                target: Some(self.agent_target(&store, &req.parent_id)),
                expected_revision: 0,
                device_id: DEVICE_ID.into(),
            }),
            parent_id: req.parent_id.clone(),
            role_key: req.role.clone(),
            task_text: task.clone(),
            ..Default::default()
        };
        let out = receipt(store.submit(akort_client::Command::Spawn(request))).await?;
        let Some(child_id) = out.result_id.clone() else {
            return Ok(out);
        };
        let expected_route = route
            .as_ref()
            .map(|r| (r.harness_key.clone(), r.model_key.clone()));
        // akortd queues the child's task and never sends it: start the child's first turn now.
        let mut child = self.find_agent(&child_id).await?;
        for _ in 0..20 {
            if child.is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
            child = self.find_agent(&child_id).await?;
        }
        if let (Some(child), Some(text)) = (child, task)
            && let Err(e) = self
                .start_agent_turn(&store, &child, &text, expected_route, false)
                .await
        {
            warn!("starting akort child {}: {e:#}", child.id);
        }
        Ok(out)
    }

    fn agent_target(&self, store: &AkortStore, agent_id: &str) -> v1::Target {
        let snap = store.snapshot();
        v1::Target {
            entity_id: Some(agent_id.to_owned()),
            thread_id: snap.agents.get(agent_id).map(|a| a.thread_id.clone()),
            mission_id: snap.agent_mission(agent_id),
            ..self.env_target(store)
        }
    }

    pub async fn set_route(
        &self,
        agent_id: &str,
        req: AkortRouteRequest,
        catalog: &ModelCatalog,
    ) -> Result<AkortReceipt> {
        let store = self.store()?;
        let route = self
            .resolve_route(&store, catalog, Some(&req.harness), Some(&req.model))
            .await?;
        receipt(store.set_agent_route(
            agent_id,
            route,
            v1::ContextPolicy::Keep,
            v1::RouteApplyTiming::Immediate,
            None,
        ))
        .await
    }

    /// Send `text` to an agent: `Send` when it is idle, a live `SendNow` steer when mid-turn,
    /// and a fresh turn (`start_agent_turn`) if akortd left it stuck; otherwise queue it.
    pub async fn message(&self, db: &Store, thread_id: &str, text: &str) -> Result<AkortReceipt> {
        let store = self.store()?;
        match receipt(store.send_message(thread_id, text)).await {
            Ok(r) => Ok(r),
            Err(send_err) => {
                if let Some(agent) = self.find_agent_by_thread(thread_id).await? {
                    if let Ok(Some(turn)) = self.current_turn_id(&store, thread_id).await
                        && let Ok(r) = receipt(store.steer_agent(
                            &agent.id,
                            &turn,
                            v1::SteerMethod::SendNow,
                            Some(text.to_owned()),
                            None,
                        ))
                        .await
                    {
                        return Ok(r);
                    }
                    let expected = agent
                        .harness
                        .clone()
                        .zip(agent.model.clone())
                        .filter(|(h, m)| !h.is_empty() && !m.is_empty())
                        .or_else(|| {
                            let d = self.route_defaults(db);
                            d.agent_harness
                                .or(d.coordinator_harness)
                                .zip(d.agent_model.or(d.coordinator_model))
                        });
                    if let Ok(r) = self
                        .start_agent_turn(&store, &agent, text, expected, false)
                        .await
                    {
                        return Ok(r);
                    }
                }
                receipt(store.queue_message(thread_id, text))
                    .await
                    .map_err(|q| anyhow!("send failed ({send_err:#}); queue failed ({q:#})"))
            }
        }
    }

    pub async fn stop_agent(&self, agent_id: &str) -> Result<AkortReceipt> {
        receipt(self.store()?.stop_agent(agent_id, "")).await
    }

    pub async fn resume_agent(&self, agent_id: &str) -> Result<AkortReceipt> {
        receipt(self.store()?.resume_agent(agent_id)).await
    }

    pub async fn mission_action(&self, mission_id: &str, action: &str) -> Result<AkortReceipt> {
        let store = self.store()?;
        match action {
            "stop" => receipt(store.stop_all(mission_id)).await,
            "pause" => receipt(store.pause_tree(mission_id)).await,
            "resume" => receipt(store.resume_tree(mission_id)).await,
            other => bail!("unknown mission action {other}"),
        }
    }

    pub async fn answer(&self, request_id: &str, req: AkortAnswerRequest) -> Result<AkortReceipt> {
        let store = self.store()?;
        let answer = match (req.option_key, req.approval.as_deref()) {
            (Some(key), _) => v1::request_answer::Answer::OptionKey(key),
            (None, Some("allow_once")) => {
                v1::request_answer::Answer::Approval(v1::ApprovalDecision::AllowOnce as i32)
            }
            (None, Some("allow_scope")) => {
                v1::request_answer::Answer::Approval(v1::ApprovalDecision::AllowScope as i32)
            }
            (None, Some("deny")) => {
                v1::request_answer::Answer::Approval(v1::ApprovalDecision::Deny as i32)
            }
            _ => bail!("answer needs option_key or approval"),
        };
        receipt(store.answer_request(
            request_id,
            v1::RequestAnswer {
                answer: Some(answer),
            },
        ))
        .await
    }
}

// -------------------------------------------------------------------- helpers

async fn rpc<T>(fut: akort_client::Rpc<T>) -> Result<T> {
    tokio::time::timeout(RPC_TIMEOUT, fut)
        .await
        .map_err(|_| anyhow!("akortd timed out"))?
        .map_err(|e| anyhow!("akortd: {e}"))
}

async fn receipt(fut: akort_client::Rpc<v1::Receipt>) -> Result<AkortReceipt> {
    let r = rpc(fut).await?;
    let phase = r
        .phase
        .and_then(|p| v1::ReceiptPhase::try_from(p).ok())
        .unwrap_or(v1::ReceiptPhase::Accepted);
    let accepted = matches!(
        phase,
        v1::ReceiptPhase::Accepted | v1::ReceiptPhase::Completed
    );
    let issue = r.issue.as_ref().and_then(|i| {
        i.code
            .and_then(|c| v1::IssueCode::try_from(c).ok())
            .map(|c| format!("{c:?}"))
            .or_else(|| i.provider.as_ref().map(|p| format!("{p:?}")))
    });
    let out = AkortReceipt {
        accepted,
        phase: format!("{phase:?}").to_lowercase(),
        result_id: r
            .result
            .as_ref()
            .map(|r| r.id.clone())
            .filter(|s| !s.is_empty()),
        issue,
    };
    if !accepted {
        bail!(
            "akortd rejected the command ({}{})",
            out.phase,
            out.issue
                .as_deref()
                .map(|i| format!(": {i}"))
                .unwrap_or_default()
        );
    }
    Ok(out)
}

fn clean_opt(v: Option<&str>) -> Option<String> {
    v.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// Explicit request values win; otherwise the stored defaults (as a pair).
fn pick<'a>(
    h: Option<&'a str>,
    m: Option<&'a str>,
    dh: Option<&'a str>,
    dm: Option<&'a str>,
) -> (Option<&'a str>, Option<&'a str>) {
    let h = h.map(str::trim).filter(|s| !s.is_empty());
    let m = m.map(str::trim).filter(|s| !s.is_empty());
    match (h, m) {
        (None, None) => (dh, dm),
        (h, m) => (h, m),
    }
}

/// `ip:port` of a CLIProxyAPI base URL, for akortd's egress allowlist.
fn proxy_socket_addr(base: &str) -> Option<std::net::SocketAddr> {
    use std::net::ToSocketAddrs;
    let rest = base.split_once("://").map_or(base, |(_, r)| r);
    let hostport = rest.split('/').next()?;
    let with_port = if hostport
        .rsplit_once(':')
        .is_some_and(|(_, p)| p.parse::<u16>().is_ok())
    {
        hostport.to_owned()
    } else if base.starts_with("https") {
        format!("{hostport}:443")
    } else {
        format!("{hostport}:80")
    };
    with_port.to_socket_addrs().ok()?.next()
}

fn make_route(store: &AkortStore, harness: &str, model: &str) -> v1::RouteTarget {
    v1::RouteTarget {
        environment_id: store.scope().environment_id.clone(),
        harness_key: harness.to_owned(),
        model_key: model.to_owned(),
        // `ConnectAccount` (see `sync_harnesses`) files each harness's account under this pool.
        pool_key: format!("{harness}-default"),
        execution_mode: Some(v1::RouteExecutionMode::LocalExecution as i32),
        ..Default::default()
    }
}

/// Models clanman knows for an akort harness/adapter key (its `/api/v1/models` catalog).
fn catalog_models(catalog: &ModelCatalog, akort_key: &str) -> Vec<String> {
    let group = match akort_key {
        "antigravity" => "agy",
        "opencode" => "open_code",
        other => other,
    };
    let mut models: Vec<String> = catalog
        .groups
        .iter()
        .filter(|g| g.id == group)
        .flat_map(|g| g.models.clone())
        .collect();
    if akort_key == "claude" {
        // akortd's Claude workers go through CLIProxyAPI when it's configured.
        for m in catalog
            .groups
            .iter()
            .filter(|g| g.id == "cliproxy")
            .flat_map(|g| g.models.iter())
        {
            if !models.contains(m) {
                models.push(m.clone());
            }
        }
    }
    if models.is_empty() && akort_key == "antigravity" {
        // agy's ACP server picks its own model; akortd still needs a non-empty key to pin.
        models.push("default".into());
    }
    models
}

fn rid(r: &Option<v1::Ref>) -> String {
    r.as_ref().map(|r| r.id.clone()).unwrap_or_default()
}

fn short(rev: &str) -> &str {
    &rev[..rev.len().min(10)]
}

fn agent_state(state: Option<i32>) -> String {
    match state.and_then(|s| v1::AgentState::try_from(s).ok()) {
        Some(v1::AgentState::Running) | None => "running",
        Some(v1::AgentState::Waiting) => "waiting",
        Some(v1::AgentState::NeedsYou) => "needs_you",
        Some(v1::AgentState::Queued) => "queued",
        Some(v1::AgentState::Done) => "done",
        Some(v1::AgentState::Failed) => "failed",
        Some(v1::AgentState::Stopped) => "stopped",
    }
    .into()
}

fn map_mission(m: v1::Mission) -> AkortMission {
    let c = m.counts.unwrap_or_default();
    AkortMission {
        id: rid(&m.r#ref),
        project_id: m.project_id,
        root_id: m.root_id,
        title: m.title,
        paused: matches!(
            m.pause_phase.and_then(|p| v1::PausePhase::try_from(p).ok()),
            Some(v1::PausePhase::Paused | v1::PausePhase::PausePending)
        ),
        archived: m.archived,
        counts: AkortAgentCounts {
            running: c.running,
            waiting: c.waiting,
            needs_you: c.needs_you,
            queued: c.queued,
            done: c.done,
            failed: c.failed,
            stopped: c.stopped,
        },
        request_count: m.request_count,
    }
}

fn map_request(r: v1::OwnerRequest) -> AkortRequest {
    use v1::owner_request::Body;
    let (kind, summary, options) = match &r.body {
        Some(Body::Decision(d)) => (
            "decision",
            d.question.clone(),
            d.options
                .iter()
                .map(|o| AkortOption {
                    key: o.option_key.clone(),
                    label: o.label.clone(),
                })
                .collect(),
        ),
        Some(Body::Escalation(e)) => ("escalation", e.question.clone(), Vec::new()),
        Some(Body::Grant(g)) => ("grant", g.reason.clone(), Vec::new()),
        Some(Body::Approval(a)) => (
            "approval",
            a.command_preview
                .clone()
                .map(|c| format!("{}\n{c}", a.summary))
                .unwrap_or_else(|| a.summary.clone()),
            Vec::new(),
        ),
        Some(Body::FailedCi(_)) => ("failed_ci", "CI failed".to_owned(), Vec::new()),
        Some(Body::ModelApproval(m)) => (
            "model_approval",
            format!("{} wants {}", m.role_key, m.primary_model),
            Vec::new(),
        ),
        Some(Body::BrowserOrigin(_)) => ("browser_origin", "Browser origin".to_owned(), Vec::new()),
        None => ("other", String::new(), Vec::new()),
    };
    AkortRequest {
        id: rid(&r.r#ref),
        mission_id: r.source_mission_id,
        mission_title: r.source_mission_title,
        agent_title: r.source_agent_title,
        kind: kind.into(),
        blocking: r.blocking,
        summary,
        options,
    }
}

fn map_transcript(t: v1::TranscriptItem) -> AkortTranscriptItem {
    use v1::transcript_item::Body;
    let (kind, author, text) = match t.body {
        Some(Body::Text(s)) => (
            "text",
            s.author_label.clone().or_else(|| {
                s.author_role
                    .and_then(|r| v1::TranscriptSpeakerRole::try_from(r).ok())
                    .map(|r| match r {
                        v1::TranscriptSpeakerRole::TranscriptSpeakerOwner => "you".into(),
                        v1::TranscriptSpeakerRole::TranscriptSpeakerCoordinator => {
                            "coordinator".into()
                        }
                        v1::TranscriptSpeakerRole::TranscriptSpeakerAgent => "agent".into(),
                        v1::TranscriptSpeakerRole::TranscriptSpeakerSystem => "system".into(),
                    })
            }),
            s.text,
        ),
        Some(Body::Tool(tool)) => ("tool", Some(tool.tool_key), tool.summary),
        Some(Body::Spawn(s)) => (
            "spawn",
            None,
            format!("spawned {} · {}", s.role_key, s.title),
        ),
        Some(Body::Approval(a)) => ("approval", None, a.summary),
        Some(Body::Marker(m)) => ("marker", None, format!("{m:?}")),
        Some(Body::Handoff(h)) => ("handoff", None, format!("{h:?}")),
        Some(Body::Evidence(_)) | None => ("other", None, String::new()),
    };
    AkortTranscriptItem {
        ordinal: t.ordinal,
        kind: kind.into(),
        author,
        text,
        at: t
            .occurred_at
            .and_then(|ts| DateTime::<Utc>::from_timestamp(ts.seconds, ts.nanos.max(0) as u32)),
    }
}

/// Depth-first order with depths, root first; orphans appended at depth 0.
fn order_tree(root_id: &str, rows: Vec<v1::Agent>) -> Vec<(u32, v1::Agent)> {
    let mut children: BTreeMap<String, Vec<v1::Agent>> = BTreeMap::new();
    let mut by_id: BTreeMap<String, v1::Agent> = BTreeMap::new();
    for a in rows {
        let id = rid(&a.r#ref);
        if id == root_id || a.parent_id.as_deref().unwrap_or("").is_empty() {
            by_id.insert(id, a);
        } else {
            children
                .entry(a.parent_id.clone().unwrap_or_default())
                .or_default()
                .push(a);
        }
    }
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    fn walk(
        a: v1::Agent,
        depth: u32,
        children: &mut BTreeMap<String, Vec<v1::Agent>>,
        out: &mut Vec<(u32, v1::Agent)>,
        seen: &mut BTreeSet<String>,
    ) {
        let id = rid(&a.r#ref);
        if !seen.insert(id.clone()) {
            return;
        }
        out.push((depth, a));
        for c in children.remove(&id).unwrap_or_default() {
            walk(c, depth + 1, children, out, seen);
        }
    }
    if let Some(root) = by_id.remove(root_id) {
        walk(root, 0, &mut children, &mut out, &mut seen);
    }
    for (_, a) in std::mem::take(&mut by_id) {
        walk(a, 0, &mut children, &mut out, &mut seen);
    }
    let rest: Vec<v1::Agent> = std::mem::take(&mut children)
        .into_values()
        .flatten()
        .collect();
    for a in rest {
        walk(a, 0, &mut children, &mut out, &mut seen);
    }
    out
}

fn workspace_id(dir: &Path) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    dir.hash(&mut h);
    let base: String = dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "workspace".into())
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    format!("{base}-{:06x}", h.finish() & 0xff_ffff)
}

async fn upstream_rev() -> Result<String> {
    let out = Command::new("git")
        .args([
            "ls-remote",
            AKORT_REPO,
            &format!("refs/heads/{AKORT_BRANCH}"),
        ])
        .stdin(Stdio::null())
        .output()
        .await
        .context("git ls-remote")?;
    if !out.status.success() {
        bail!(
            "git ls-remote: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .next()
        .filter(|r| r.len() == 40)
        .map(str::to_owned)
        .ok_or_else(|| anyhow!("no {AKORT_BRANCH} ref upstream"))
}

fn process_alive(pid: u32) -> bool {
    #[cfg(target_os = "linux")]
    {
        // A zombie still has /proc/<pid>; treat it as gone.
        match std::fs::read_to_string(format!("/proc/{pid}/stat")) {
            Ok(stat) => !stat
                .rsplit_once(')')
                .is_some_and(|(_, rest)| rest.trim_start().starts_with('Z')),
            Err(_) => false,
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }
}

async fn signal(pid: u32, sig: &str) {
    let _ = Command::new("kill")
        .args([&format!("-{sig}"), &pid.to_string()])
        .status()
        .await;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent(id: &str, parent: Option<&str>) -> v1::Agent {
        v1::Agent {
            r#ref: Some(v1::Ref {
                kind: "agents".into(),
                id: id.into(),
                ..Default::default()
            }),
            parent_id: parent.map(str::to_owned),
            ..Default::default()
        }
    }

    #[test]
    fn tree_is_depth_first_from_the_root() {
        let rows = vec![
            agent("impl-2", Some("lead")),
            agent("lead", Some("root")),
            agent("root", None),
            agent("impl-1", Some("lead")),
            agent("reviewer", Some("root")),
        ];
        let order: Vec<(u32, String)> = order_tree("root", rows)
            .into_iter()
            .map(|(d, a)| (d, rid(&a.r#ref)))
            .collect();
        assert_eq!(order[0], (0, "root".into()));
        assert_eq!(order[1], (1, "lead".into()));
        assert!(order[2..4].contains(&(2, "impl-1".into())));
        assert!(order[2..4].contains(&(2, "impl-2".into())));
        assert_eq!(order[4], (1, "reviewer".into()));
    }

    #[test]
    fn orphans_are_kept() {
        let rows = vec![agent("root", None), agent("lost", Some("gone"))];
        assert_eq!(order_tree("root", rows).len(), 2);
    }

    #[test]
    fn workspace_ids_are_stable_and_safe() {
        let a = workspace_id(Path::new("/home/me/my repo"));
        assert_eq!(a, workspace_id(Path::new("/home/me/my repo")));
        assert!(a.starts_with("my-repo-"));
        assert_ne!(a, workspace_id(Path::new("/other/my repo")));
    }
}
