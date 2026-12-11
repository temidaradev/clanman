package dev.clanman.android.data.repo

import dev.clanman.android.data.api.ApiException
import dev.clanman.android.data.api.ClanmanApi
import dev.clanman.android.data.api.ConnectRoute
import dev.clanman.android.data.model.CreateSessionRequest
import dev.clanman.android.data.model.HarnessInfo
import dev.clanman.android.data.model.Host
import dev.clanman.android.data.model.ProviderProfile
import dev.clanman.android.data.model.ImportSessionResponse
import dev.clanman.android.data.model.ModelCatalog
import dev.clanman.android.data.model.RemoteHost
import dev.clanman.android.data.model.Session
import dev.clanman.android.data.model.SessionTemplate
import dev.clanman.android.data.model.UpdateSessionRequest
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicLong

/** One machine's agents, profiles, models and recent workspace folders (New Session form). */
data class MachineSetup(
    val harnesses: List<HarnessInfo>,
    val profiles: List<ProviderProfile>,
    val models: ModelCatalog?,
    val workspaces: List<String>,
)

enum class HostReachability { Unknown, Online, Unauthorized, Offline }

data class HostStatus(val reachability: HostReachability, val message: String? = null)

/** A session that just started needing attention (drives the in-app snackbar). */
data class AttentionEvent(val hostId: String, val session: Session)

/**
 * App-wide state: known hosts (manual + Clanman Connect), the selected ("open") host, the
 * sessions of every host (the open one polled every few seconds, the others every 15 s while
 * the app is in the foreground) and optimistic session updates.
 */
class ClanmanRepository(
    private val settingsStore: SettingsStore,
    private val vault: TokenVault,
) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

    val settings: StateFlow<AppSettings> =
        settingsStore.settings.stateIn(scope, SharingStarted.Eagerly, AppSettings())

    /** Per-(hostId:sessionId) unsent chat drafts, persisted across app restarts. */
    val drafts: StateFlow<Map<String, String>> =
        settingsStore.drafts.stateIn(scope, SharingStarted.Eagerly, emptyMap())

    /** Local reusable session templates (never synced with secrets). */
    val templates: StateFlow<List<SessionTemplate>> =
        settingsStore.templates.stateIn(scope, SharingStarted.Eagerly, emptyList())

    private val _messages = MutableSharedFlow<String>(extraBufferCapacity = 8)
    /** One-off messages (errors from optimistic updates etc.) for a snackbar. */
    val messages: SharedFlow<String> = _messages.asSharedFlow()

    private val _foreground = MutableStateFlow(false)

    /** Clanman Connect account: sign-in, the account's machines and the route to each. */
    val connect = ConnectManager(settingsStore, vault, scope, _foreground) { _messages.tryEmit(it) }

    /** Settings shared across the account's devices (local-only while signed out). */
    val sync = SettingsSync(settingsStore, connect, scope, _foreground)

    /** Hosts the user added by hand (persisted). */
    private val manualHosts: StateFlow<List<Host>> =
        settingsStore.hosts.stateIn(scope, SharingStarted.Eagerly, emptyList())

    /** Manual hosts followed by the Connect account's machines (base URL = route in use). */
    val hosts: StateFlow<List<Host>> = combine(manualHosts, connect.devices, connect.routes) { manual, devices, _ ->
        manual + devices.map { d ->
            Host(
                id = CONNECT_PREFIX + d.hostId,
                name = d.hostname.ifBlank { d.hostId.take(8) },
                baseUrl = connect.baseUrlFor(d.hostId) ?: "",
                connectId = d.hostId,
            )
        }
    }.stateIn(scope, SharingStarted.Eagerly, emptyList())

    /** In memory first (so opening a session on another machine switches at once), persisted after. */
    private val currentHostId = MutableStateFlow<String?>(null)

    val currentHost: StateFlow<Host?> = combine(hosts, currentHostId) { list, id ->
        list.firstOrNull { it.id == id } ?: list.firstOrNull()
    }.stateIn(scope, SharingStarted.Eagerly, null)

    /** True when the session list should show every machine, grouped (several hosts or Connect). */
    val multiHost: StateFlow<Boolean> = combine(hosts, connect.signedIn) { list, signedIn ->
        list.size > 1 || (signedIn && list.isNotEmpty())
    }.stateIn(scope, SharingStarted.Eagerly, false)

    /** False until DataStore has delivered the stored host list once. */
    private val _loaded = MutableStateFlow(false)
    val loaded: StateFlow<Boolean> = _loaded.asStateFlow()

    private val _hostStatus = MutableStateFlow<Map<String, HostStatus>>(emptyMap())
    val hostStatus: StateFlow<Map<String, HostStatus>> = _hostStatus.asStateFlow()

    private val _lastRefreshByHost = MutableStateFlow<Map<String, Long>>(emptyMap())
    /** Epoch millis of the last successful session fetch per host. */
    val lastRefreshByHost: StateFlow<Map<String, Long>> = _lastRefreshByHost.asStateFlow()

    private val mutationSeq = ConcurrentHashMap<Pair<String, String>, Long>()
    private val nextMutationId = AtomicLong(0L)

    private val _sessionsByHost = MutableStateFlow<Map<String, List<Session>>>(emptyMap())
    /** host id → its sessions (last successful fetch). */
    val sessionsByHost: StateFlow<Map<String, List<Session>>> = _sessionsByHost.asStateFlow()

    private val _errorsByHost = MutableStateFlow<Map<String, String>>(emptyMap())
    /** host id → why the last fetch failed (absent when it worked). */
    val errorsByHost: StateFlow<Map<String, String>> = _errorsByHost.asStateFlow()

    /** Sessions of the open host (detail, new session). */
    val sessions: StateFlow<List<Session>> = combine(_sessionsByHost, currentHost) { map, host ->
        host?.let { map[it.id] }.orEmpty()
    }.stateIn(scope, SharingStarted.Eagerly, emptyList())

    val sessionsError: StateFlow<String?> = combine(_errorsByHost, currentHost) { map, host ->
        host?.let { map[it.id] }
    }.stateIn(scope, SharingStarted.Eagerly, null)

    private val _refreshing = MutableStateFlow(false)
    val refreshing: StateFlow<Boolean> = _refreshing.asStateFlow()

    private val _attention = MutableSharedFlow<AttentionEvent>(extraBufferCapacity = 8)
    val attention: SharedFlow<AttentionEvent> = _attention.asSharedFlow()

    /** Files shared into the app (Share → Clanman), attached in the next chat that's opened. */
    val shareInbox = MutableStateFlow<List<android.net.Uri>>(emptyList())

    /** Session currently open in detail; it doesn't trigger attention snackbars. */
    @Volatile var viewingSessionId: String? = null

    private val modelCache = mutableMapOf<String, ModelCatalog>()
    private var pollJob: Job? = null
    private var lastHostForSessions: String? = null
    private val lastFetch = mutableMapOf<String, Long>()

    init {
        scope.launch {
            val stored = settingsStore.currentHostId.first()
            if (currentHostId.value == null) currentHostId.value = stored
            val manual = settingsStore.hosts.first()
            connect.loaded.first { it }
            // Wait for the merged list too, so a Connect-only setup doesn't flash onboarding.
            hosts.first { it.size >= manual.size + connect.devices.value.size }
            _loaded.value = true
        }
        scope.launch {
            currentHost.collect { host ->
                if (host?.id != lastHostForSessions) {
                    lastHostForSessions = host?.id
                    // Switching to a Connect machine re-picks its route (direct at home, relay elsewhere).
                    if (host != null) refreshSessions(reprobe = true)
                }
            }
        }
        startPolling()
    }

    // ------------------------------------------------------------ Hosts

    fun token(host: Host): String? = if (host.connectId != null) connect.token() else vault.get(host.id)

    fun apiFor(host: Host): ClanmanApi {
        val cid = host.connectId ?: return ClanmanApi(host.baseUrl, token(host))
        return ClanmanApi(connect.baseUrlFor(cid) ?: host.baseUrl, connect.token(), exact = true)
    }

    fun host(id: String): Host? = hosts.value.firstOrNull { it.id == id }

    /** Route in use for a Connect machine ("Direct (Tailscale)", "LAN", "Relay"), once probed. */
    fun route(host: Host?): ConnectRoute? = host?.connectId?.let { connect.routes.value[it] }

    /**
     * PTY WebSocket URL for [sessionId] on [host]. For a Connect machine a reconnect re-probes
     * its endpoints first, so the terminal moves between direct and relay routes as needed.
     */
    suspend fun ptyUrl(host: Host, sessionId: String, reprobe: Boolean): String {
        val cid = host.connectId
        if (cid != null && (reprobe || connect.routes.value[cid] == null)) connect.resolveRoute(cid).getOrThrow()
        return apiFor(host).ptyUrl(sessionId)
    }

    /** WebSocket URL of [sessionId]'s integrated shell on [host] (re-probes like [ptyUrl]). */
    suspend fun shellUrl(host: Host, sessionId: String, reprobe: Boolean): String {
        val cid = host.connectId
        if (cid != null && (reprobe || connect.routes.value[cid] == null)) connect.resolveRoute(cid).getOrThrow()
        return apiFor(host).shellUrl(sessionId)
    }

    /** Kills [sessionId]'s integrated shell on [hostId]. */
    fun closeShell(hostId: String, sessionId: String, then: () -> Unit = {}) {
        val host = host(hostId) ?: return
        scope.launch {
            runCatching { apiFor(host).closeShell(sessionId) }
                .onSuccess { then() }
                .onFailure { _messages.tryEmit("Couldn't close the shell: ${it.message}") }
        }
    }

    /** How the phone reaches [host] right now, for the terminal's status chip. */
    fun routeLabel(host: Host): String {
        route(host)?.let { return it.kind.label }
        if (host.connectId != null) return "Relay"
        return dev.clanman.android.data.api.ConnectApi.classify(host.baseUrl).label
    }

    /** The open host right now (reads the in-memory selection, so it's current right after [selectHost]). */
    fun openHost(): Host? = hosts.value.let { list -> list.firstOrNull { it.id == currentHostId.value } ?: list.firstOrNull() }

    /** API for the selected host, or null when none is configured. */
    fun api(): ClanmanApi? = openHost()?.let { runCatching { apiFor(it) }.getOrNull() }

    private fun apiOrCurrent(hostId: String?): Pair<Host, ClanmanApi>? {
        val host = if (hostId != null) {
            host(hostId) ?: run {
                _messages.tryEmit("That computer is no longer available.")
                return null
            }
        } else {
            openHost() ?: return null
        }
        return runCatching { host to apiFor(host) }.getOrNull()
    }

    fun selectHost(id: String) {
        currentHostId.value = id
        scope.launch { settingsStore.setCurrentHost(id) }
    }

    /**
     * Validates an endpoint (`GET /health`, then an authenticated `GET /sessions`) and saves
     * it. Returns an error message, or null on success.
     */
    suspend fun saveHost(existingId: String?, name: String, url: String, token: String?): String? {
        val normalized = runCatching { ClanmanApi.normalize(url) }.getOrElse { return "Invalid endpoint" }
        val api = runCatching { ClanmanApi(normalized, token?.trim()?.ifBlank { null }) }
            .getOrElse { return it.message ?: "Invalid endpoint" }
        val healthy = runCatching { api.health() }
        if (healthy.isFailure) {
            return "Couldn't reach $normalized: ${healthy.exceptionOrNull()?.message ?: "no response"}. " +
                "Is Tailscale connected on this phone and clanmand running?"
        }
        if (healthy.getOrNull() != true) return "That endpoint answered, but it isn't clanmand."
        runCatching { api.sessions() }.onFailure { e ->
            return if (e is ApiException && e.code == 401) {
                "Reached the daemon but it refused access (401). Use Tailscale signed in to the same account, " +
                    "or paste the computer's auth.token."
            } else {
                "Listing sessions failed: ${e.message}"
            }
        }
        val id = existingId ?: UUID.randomUUID().toString()
        val displayName = name.trim().ifBlank { hostLabel(normalized) }
        val host = Host(id, displayName, normalized)
        vault.put(id, token?.trim())
        val list = manualHosts.value.toMutableList()
        val idx = list.indexOfFirst { it.id == id }
        if (idx >= 0) list[idx] = host else list += host
        settingsStore.saveHosts(list)
        settingsStore.setOnboarded(true)
        if (existingId == null || currentHost.value == null) selectHost(id)
        _hostStatus.value = _hostStatus.value + (id to HostStatus(HostReachability.Online))
        if (existingId != null && existingId == currentHost.value?.id) {
            modelCache.remove(id)
            refreshSessions()
        }
        return null
    }

    fun removeHost(id: String) {
        scope.launch {
            vault.put(id, null)
            settingsStore.saveHosts(manualHosts.value.filterNot { it.id == id })
            _sessionsByHost.update { it - id }
            _errorsByHost.update { it - id }
            if (currentHostId.value == id) hosts.value.firstOrNull { it.id != id }?.id?.let(::selectHost)
        }
    }

    /** Fetches every host's sessions in parallel (also colours the online dots). */
    fun checkHosts() {
        scope.launch { fetchAll(hosts.value) }
    }

    /** Pull-to-refresh / Refresh on the Connect card: reload the account's machines, then re-check every host. */
    fun refreshConnect() {
        scope.launch {
            connect.refreshDevices()
            fetchAll(hosts.value)
        }
    }

    private suspend fun fetchAll(list: List<Host>) {
        val now = System.currentTimeMillis()
        list.forEach { lastFetch[it.id] = now }
        list.map { host -> scope.async { fetchHost(host) } }.awaitAll()
    }

    /**
     * Best-effort discovery: `GET /remote/hosts` only answers callers holding the daemon's local
     * token, so this usually works only for a host added with its `auth.token`.
     */
    suspend fun discoverHosts(): Result<List<RemoteHost>> {
        val known = hosts.value.map { it.baseUrl }.toSet()
        val found = mutableListOf<RemoteHost>()
        var lastError: Throwable? = null
        for (host in manualHosts.value) {
            runCatching { apiFor(host).remoteHosts() }
                .onSuccess { resp ->
                    resp.hosts.filter { !it.isSelf && it.endpoints.none { e -> ClanmanApi.normalize(e) in known } }
                        .forEach { r -> if (found.none { it.hostId == r.hostId }) found += r }
                }
                .onFailure { lastError = it }
        }
        return if (found.isEmpty() && lastError != null) Result.failure(lastError) else Result.success(found)
    }

    /** Adds a discovered host using its first answering endpoint (Tailscale ones need no token). */
    suspend fun addDiscovered(remote: RemoteHost): String? {
        var lastError: String? = null
        for (endpoint in remote.endpoints) {
            val err = saveHost(null, remote.hostname, endpoint, null)
            if (err == null) return null
            lastError = err
        }
        return lastError ?: "No endpoints"
    }

    // ------------------------------------------------------------ Sessions

    fun setForeground(fg: Boolean) {
        _foreground.value = fg
        if (fg) {
            connect.onForeground()
            sync.onForeground()
            refreshSessions(reprobe = true)
        }
    }

    /** The phone switched networks: re-pick the route to the open Connect machine. */
    fun onNetworkChanged() {
        if (_foreground.value && currentHost.value?.connectId != null) refreshSessions(reprobe = true)
    }

    private fun startPolling() {
        pollJob?.cancel()
        pollJob = scope.launch {
            while (true) {
                delay(1_000)
                if (!_foreground.value) continue
                val now = System.currentTimeMillis()
                val current = currentHost.value
                val all = multiHost.value
                hosts.value.forEach { h ->
                    val open = h.id == current?.id
                    if (!open && !all) return@forEach
                    val interval = if (open) settings.value.pollSeconds * 1000L else OTHER_POLL_MS
                    if (now - (lastFetch[h.id] ?: 0L) >= interval) {
                        lastFetch[h.id] = now
                        launch { fetchHost(h) }
                    }
                }
            }
        }
    }

    /** Pull-to-refresh on Sessions: reload the Connect machine list first, then every session list. */
    fun refreshAll() {
        scope.launch {
            _refreshing.value = true
            if (connect.signedIn.value) connect.refreshDevices()
            _refreshing.value = false
            refreshSessions()
        }
    }

    /** Refresh the open host (and, in the all-machines list, every other host too). */
    fun refreshSessions(reprobe: Boolean = false) {
        scope.launch {
            _refreshing.value = true
            val current = currentHost.value
            val targets = if (multiHost.value) hosts.value else listOfNotNull(current)
            val now = System.currentTimeMillis()
            targets.forEach { lastFetch[it.id] = now }
            // Only the open machine is re-probed eagerly; the others re-probe when their route fails.
            targets.map { h -> async { fetchHost(h, reprobe && h.id == current?.id) } }.awaitAll()
            _refreshing.value = false
        }
    }

    /** Fetches one host's sessions and records the result; returns its status. */
    private suspend fun fetchHost(host: Host, reprobe: Boolean = false): HostStatus {
        val cid = host.connectId
        if (cid != null && (reprobe || connect.routes.value[cid] == null)) {
            val route = connect.resolveRoute(cid)
            if (route.isFailure) return recordFailure(host, route.exceptionOrNull())
        }
        var result = fetchList(host)
        if (cid != null && !reprobe && isRouteFailure(result.exceptionOrNull())) {
            // The route in use stopped answering (left home Wi-Fi, tunnel dropped): pick again.
            val before = connect.routes.value[cid]
            val again = connect.resolveRoute(cid)
            result = when {
                again.isFailure -> Result.failure(again.exceptionOrNull() ?: IllegalStateException("no route"))
                again.getOrNull() != before -> fetchList(host)
                else -> result
            }
        }
        val list = result.getOrElse { return recordFailure(host, it) }
        val known = _sessionsByHost.value[host.id]
        if (known != null) detectAttention(host.id, known, list)
        mutationSeq.keys.removeIf { it.first == host.id }
        _sessionsByHost.update { it + (host.id to list) }
        _errorsByHost.update { it - host.id }
        _lastRefreshByHost.update { it + (host.id to System.currentTimeMillis()) }
        val status = HostStatus(HostReachability.Online)
        _hostStatus.update { it + (host.id to status) }
        return status
    }

    private suspend fun fetchList(host: Host): Result<List<Session>> =
        withTimeoutOrNull(FETCH_TIMEOUT_MS) { runCatching { apiFor(host).sessions() } }
            ?: Result.failure(java.io.IOException("timed out"))

    private fun recordFailure(host: Host, e: Throwable?): HostStatus {
        val msg = e?.let { failureMessage(host, it) } ?: "Couldn't reach ${host.name}"
        val reach = if (e is ApiException && e.code == 401) HostReachability.Unauthorized else HostReachability.Offline
        val status = HostStatus(reach, msg)
        if (hosts.value.any { it.id == host.id }) {
            _errorsByHost.update { it + (host.id to msg) }
            _hostStatus.update { it + (host.id to status) }
        }
        return status
    }

    private fun isRouteFailure(e: Throwable?): Boolean = when (e) {
        null -> false
        is ApiException -> e.code == 502 || e.code == 503 || e.code == 504
        else -> e is java.io.IOException
    }

    private fun failureMessage(host: Host, e: Throwable): String {
        if (host.connectId != null) {
            if (e is ApiException && e.code == 401) {
                return "${host.name} refused your Clanman Connect sign-in. Sign out and sign in again."
            }
            if (e is ApiException && e.code == 502) return ConnectManager.NOT_CONNECTED
        }
        return e.message ?: "Couldn't reach ${host.name}"
    }

    private fun detectAttention(hostId: String, old: List<Session>, new: List<Session>) {
        if (old.isEmpty()) return
        val before = old.associateBy { it.id }
        new.forEach { s ->
            val was = before[s.id]
            if (s.needsAttention != null && was != null && was.needsAttention == null && s.id != viewingSessionId) {
                _attention.tryEmit(AttentionEvent(hostId, s))
            }
        }
    }

    /** A session of the open host. */
    fun session(id: String): Session? = openHost()?.let { h -> _sessionsByHost.value[h.id] }?.firstOrNull { it.id == id }

    /** A session of a specific machine. */
    fun session(hostId: String, id: String): Session? = _sessionsByHost.value[hostId]?.firstOrNull { it.id == id }

    private fun replaceSessions(hostId: String, transform: (List<Session>) -> List<Session>) {
        _sessionsByHost.update { map -> map + (hostId to transform(map[hostId].orEmpty())) }
    }

    /**
     * Optimistic PATCH on [hostId] (default: the open host): applies locally, rolls back only
     * the affected session on failure if no newer mutation or refresh superseded it.
     */
    fun updateSession(
        id: String,
        req: UpdateSessionRequest,
        failure: String = "Couldn't update session",
        hostId: String? = null,
    ) {
        val (host, api) = apiOrCurrent(hostId) ?: return
        val key = host.id to id
        val token = nextMutationId.incrementAndGet()
        mutationSeq[key] = token
        val previous = _sessionsByHost.value[host.id]?.firstOrNull { it.id == id }
        replaceSessions(host.id) { list -> list.map { if (it.id == id) it.applying(req) else it } }
        scope.launch {
            runCatching { api.updateSession(id, req) }
                .onSuccess { updated ->
                    if (mutationSeq[key] == token) {
                        replaceSessions(host.id) { list -> list.map { if (it.id == id) updated else it } }
                    }
                }
                .onFailure { e ->
                    val isLatest = mutationSeq[key] == token
                    replaceSessions(host.id) { list ->
                        SessionListReconciler.rollbackUpdate(list, id, previous, isLatest)
                    }
                    val busy = e is ApiException && e.code == 409
                    _messages.tryEmit(if (busy) "The agent is mid-turn; try again once it finishes." else "$failure: ${e.message}")
                }
        }
    }

    fun approve(session: Session, yes: Boolean, hostId: String? = null) {
        val (host, api) = apiOrCurrent(hostId) ?: return
        scope.launch {
            runCatching {
                val answer = if (yes) "y" else "n"
                val input = session.needsAttention?.input
                if (input != null) api.respondToInput(session.id, input.id, answer)
                else api.sendKeys(session.id, answer, enter = true)
            }
                .onSuccess { delay(400); fetchHost(host) }
                .onFailure { _messages.tryEmit("Couldn't send ${if (yes) "approval" else "denial"}: ${it.message}") }
        }
    }

    /** Starts a session on [hostId] (default: the open host). */
    suspend fun createSession(req: CreateSessionRequest, hostId: String? = null): Result<Session> {
        val (host, api) = apiOrCurrent(hostId) ?: return Result.failure(IllegalStateException("No host selected"))
        return runCatching { api.createSession(req) }.onSuccess { fetchHost(host) }
    }

    /**
     * Everything the New Session form needs from one machine's own client: agents (+ login
     * state), profiles, models and its sessions (for folder suggestions). Only `/harnesses`
     * must succeed; the rest degrade to empty.
     */
    suspend fun machineSetup(hostId: String): Result<MachineSetup> = runCatching {
        val host = host(hostId) ?: error("That computer is no longer available.")
        host.connectId?.let { cid -> if (connect.routes.value[cid] == null) connect.resolveRoute(cid).getOrThrow() }
        val api = apiFor(host)
        coroutineScope {
            val harnesses = async { api.harnesses() }
            val profiles = async { runCatching { api.profiles() }.getOrDefault(emptyList()) }
            val models = async { modelCache[host.id] ?: runCatching { api.models() }.getOrNull()?.also { modelCache[host.id] = it } }
            val sessions = async { runCatching { api.sessions() }.getOrNull() ?: _sessionsByHost.value[host.id].orEmpty() }
            val list = sessions.await()
            MachineSetup(
                harnesses = harnesses.await(),
                profiles = profiles.await(),
                models = models.await(),
                workspaces = list.sortedByDescending { it.lastActivityAt }.map { it.workspacePath }
                    .filter { it.isNotBlank() }.distinct(),
            )
        }
    }

    fun deleteSession(id: String, hostId: String? = null) {
        val (host, api) = apiOrCurrent(hostId) ?: return
        val key = host.id to id
        val token = nextMutationId.incrementAndGet()
        mutationSeq[key] = token
        val deleted = _sessionsByHost.value[host.id]?.firstOrNull { it.id == id }
        replaceSessions(host.id) { list -> list.filterNot { it.id == id } }
        scope.launch {
            runCatching { api.deleteSession(id) }.onFailure {
                val isLatest = mutationSeq[key] == token
                replaceSessions(host.id) { list ->
                    SessionListReconciler.rollbackDelete(list, deleted, isLatest)
                }
                _messages.tryEmit("Couldn't end session: ${it.message}")
            }
        }
    }

    /** Restarts an exited or crashed session in place via `POST /api/v1/sessions/{id}/restart`. */
    fun restartSession(id: String, hostId: String? = null, onRestarted: () -> Unit = {}) {
        val (host, api) = apiOrCurrent(hostId) ?: return
        scope.launch {
            runCatching { api.restartSession(id) }
                .onSuccess { updated ->
                    replaceSessions(host.id) { list -> list.map { if (it.id == id) updated else it } }
                    _messages.tryEmit("Restarted ${updated.name}")
                    onRestarted()
                }
                .onFailure { error ->
                    val detail = if (error is ApiException && error.code == 404 && error.message == "Not found") {
                        "Restart is unavailable on ${host.name}. Check that its Clanman daemon is up to date."
                    } else {
                        "Couldn't restart session: ${error.message}"
                    }
                    _messages.tryEmit(detail)
                }
        }
    }

    /**
     * "Continue on…": exports [sessionId] from its machine, imports it on [targetHostId] and,
     * if asked, ends it on the source once the import succeeded.
     */
    suspend fun continueOn(
        sourceHostId: String,
        sessionId: String,
        targetHostId: String,
        endOnSource: Boolean,
    ): Result<ImportSessionResponse> = runCatching {
        val source = host(sourceHostId) ?: error("The source computer is no longer available.")
        val target = host(targetHostId) ?: error("That computer is no longer available.")
        for (h in listOf(source, target)) {
            h.connectId?.let { cid -> if (connect.routes.value[cid] == null) connect.resolveRoute(cid).getOrThrow() }
        }
        val export = runCatching { apiFor(source).exportSession(sessionId) }
            .getOrElse { throw java.io.IOException("Couldn't export from ${source.name}: ${it.message}") }
        val result = runCatching { apiFor(target).importSession(export) }
            .getOrElse { throw java.io.IOException("${target.name} couldn't import it: ${it.message}") }
        fetchHost(target)
        if (endOnSource) {
            runCatching { apiFor(source).deleteSession(sessionId) }
                .onFailure { _messages.tryEmit("Continued on ${target.name}, but couldn't end it on ${source.name}: ${it.message}") }
            fetchHost(source)
        }
        result
    }

    suspend fun models(force: Boolean = false, hostId: String? = null): ModelCatalog? {
        val host = if (hostId != null) host(hostId) ?: return null else openHost() ?: return null
        if (!force) modelCache[host.id]?.let { return it }
        return runCatching { apiFor(host).models() }.getOrNull()?.also { modelCache[host.id] = it }
    }

    fun post(message: String) {
        _messages.tryEmit(message)
    }

    fun draftKey(hostId: String?, sessionId: String): String = "${hostId ?: "local"}:$sessionId"

    fun draftFor(hostId: String?, sessionId: String): String =
        drafts.value[draftKey(hostId, sessionId)].orEmpty()

    fun saveDraft(hostId: String?, sessionId: String, text: String) {
        val key = draftKey(hostId, sessionId)
        val current = drafts.value
        val next = if (text.isBlank()) current - key else current + (key to text)
        if (next != current) {
            scope.launch { settingsStore.saveDrafts(next) }
        }
    }

    fun saveTemplate(tpl: SessionTemplate) {
        val next = (listOf(tpl) + templates.value.filterNot { it.name == tpl.name }).take(12)
        scope.launch { settingsStore.saveTemplates(next) }
        _messages.tryEmit("Saved template \"${tpl.name}\"")
    }

    fun deleteTemplate(id: String) {
        val next = templates.value.filterNot { it.id == id }
        scope.launch { settingsStore.saveTemplates(next) }
    }

    // ------------------------------------------------------------ Settings passthrough

    val store get() = settingsStore

    fun updateSettings(block: suspend SettingsStore.() -> Unit) {
        scope.launch { settingsStore.block() }
    }

    companion object {
        const val CONNECT_PREFIX = "connect:"
        /** Machines other than the open one are polled this often in the all-machines list. */
        private const val OTHER_POLL_MS = 15_000L
        private const val FETCH_TIMEOUT_MS = 20_000L

        /** `my-mac.tailnet.ts.net` → `my-mac`; IP addresses are kept whole. */
        fun hostLabel(url: String): String {
            val host = url.removePrefix("http://").removePrefix("https://").substringBefore('/').substringBefore(':')
            val isIp = host.all { it.isDigit() || it == '.' }
            return (if (isIp) host else host.substringBefore('.')).ifBlank { url }
        }
    }
}

private fun Session.applying(r: UpdateSessionRequest) = copy(
    modelOverride = if (r.modelOverride != null) r.modelOverride.trim().ifEmpty { null } else modelOverride,
    profileId = r.profileId ?: profileId,
    harness = r.harness ?: harness,
    name = r.name?.trim()?.ifEmpty { null } ?: name,
    pinned = r.pinned ?: pinned,
    archived = r.archived ?: archived,
)

/**
 * Per-session rollback helper so a failed optimistic mutation never overwrites concurrent
 * successful edits to other sessions or a newer server refresh.
 */
internal object SessionListReconciler {
    fun rollbackUpdate(
        current: List<Session>,
        sessionId: String,
        previous: Session?,
        isLatestMutation: Boolean,
    ): List<Session> {
        if (!isLatestMutation || previous == null) return current
        return current.map { if (it.id == sessionId) previous else it }
    }

    fun rollbackDelete(
        current: List<Session>,
        deleted: Session?,
        isLatestMutation: Boolean,
    ): List<Session> {
        if (!isLatestMutation || deleted == null) return current
        if (current.any { it.id == deleted.id }) return current
        return listOf(deleted) + current
    }
}
