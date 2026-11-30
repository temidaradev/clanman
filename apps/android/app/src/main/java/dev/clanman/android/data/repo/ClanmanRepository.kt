package dev.clanman.android.data.repo

import dev.clanman.android.data.api.ApiException
import dev.clanman.android.data.api.ClanmanApi
import dev.clanman.android.data.model.CreateSessionRequest
import dev.clanman.android.data.model.Host
import dev.clanman.android.data.model.ModelCatalog
import dev.clanman.android.data.model.RemoteHost
import dev.clanman.android.data.model.Session
import dev.clanman.android.data.model.UpdateSessionRequest
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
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
import kotlinx.coroutines.launch
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withTimeoutOrNull
import java.util.UUID

enum class HostReachability { Unknown, Online, Unauthorized, Offline }

data class HostStatus(val reachability: HostReachability, val message: String? = null)

/** A session that just started needing attention (drives the in-app snackbar). */
data class AttentionEvent(val hostId: String, val session: Session)

/**
 * App-wide state: known hosts, the selected host, its sessions (polled while the app is
 * in the foreground) and optimistic session updates.
 */
class ClanmanRepository(
    private val settingsStore: SettingsStore,
    private val vault: TokenVault,
) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

    val settings: StateFlow<AppSettings> =
        settingsStore.settings.stateIn(scope, SharingStarted.Eagerly, AppSettings())
    val hosts: StateFlow<List<Host>> = settingsStore.hosts.stateIn(scope, SharingStarted.Eagerly, emptyList())
    private val currentHostId: StateFlow<String?> =
        settingsStore.currentHostId.stateIn(scope, SharingStarted.Eagerly, null)

    val currentHost: StateFlow<Host?> = combine(hosts, currentHostId) { list, id ->
        list.firstOrNull { it.id == id } ?: list.firstOrNull()
    }.stateIn(scope, SharingStarted.Eagerly, null)

    /** False until DataStore has delivered the stored host list once. */
    private val _loaded = MutableStateFlow(false)
    val loaded: StateFlow<Boolean> = _loaded.asStateFlow()

    private val _hostStatus = MutableStateFlow<Map<String, HostStatus>>(emptyMap())
    val hostStatus: StateFlow<Map<String, HostStatus>> = _hostStatus.asStateFlow()

    private val _sessions = MutableStateFlow<List<Session>>(emptyList())
    val sessions: StateFlow<List<Session>> = _sessions.asStateFlow()

    private val _sessionsError = MutableStateFlow<String?>(null)
    val sessionsError: StateFlow<String?> = _sessionsError.asStateFlow()

    private val _refreshing = MutableStateFlow(false)
    val refreshing: StateFlow<Boolean> = _refreshing.asStateFlow()

    private val _attention = MutableSharedFlow<AttentionEvent>(extraBufferCapacity = 8)
    val attention: SharedFlow<AttentionEvent> = _attention.asSharedFlow()

    private val _messages = MutableSharedFlow<String>(extraBufferCapacity = 8)
    /** One-off messages (errors from optimistic updates etc.) for a snackbar. */
    val messages: SharedFlow<String> = _messages.asSharedFlow()

    private val _foreground = MutableStateFlow(false)
    /** Session currently open in detail; it doesn't trigger attention snackbars. */
    @Volatile var viewingSessionId: String? = null

    private val modelCache = mutableMapOf<String, ModelCatalog>()
    private var pollJob: Job? = null
    private var lastHostForSessions: String? = null

    init {
        scope.launch {
            settingsStore.hosts.first()
            _loaded.value = true
        }
        scope.launch {
            currentHost.collect { host ->
                if (host?.id != lastHostForSessions) {
                    lastHostForSessions = host?.id
                    _sessions.value = emptyList()
                    _sessionsError.value = null
                    if (host != null) refreshSessions()
                }
            }
        }
        startPolling()
    }

    // ------------------------------------------------------------ Hosts

    fun token(host: Host): String? = vault.get(host.id)

    fun apiFor(host: Host): ClanmanApi = ClanmanApi(host.baseUrl, token(host))

    /** API for the selected host, or null when none is configured. */
    fun api(): ClanmanApi? = currentHost.value?.let { runCatching { apiFor(it) }.getOrNull() }

    fun selectHost(id: String) {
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
        val list = hosts.value.toMutableList()
        val idx = list.indexOfFirst { it.id == id }
        if (idx >= 0) list[idx] = host else list += host
        settingsStore.saveHosts(list)
        settingsStore.setOnboarded(true)
        if (existingId == null || currentHost.value == null) settingsStore.setCurrentHost(id)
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
            settingsStore.saveHosts(hosts.value.filterNot { it.id == id })
            if (currentHostId.value == id) settingsStore.setCurrentHost(hosts.value.firstOrNull { it.id != id }?.id)
        }
    }

    /** Pings every host's `/health` + `/sessions` in parallel to colour the online dots. */
    fun checkHosts() {
        scope.launch {
            hosts.value.map { host ->
                async {
                    host.id to probe(host)
                }
            }.awaitAll().let { results -> _hostStatus.value = _hostStatus.value + results }
        }
    }

    private suspend fun probe(host: Host): HostStatus {
        val api = runCatching { apiFor(host) }.getOrElse { return HostStatus(HostReachability.Offline, it.message) }
        return withTimeoutOrNull(8_000) {
            runCatching {
                api.sessions()
                HostStatus(HostReachability.Online)
            }.getOrElse { e ->
                if (e is ApiException && e.code == 401) HostStatus(HostReachability.Unauthorized, e.message)
                else HostStatus(HostReachability.Offline, e.message)
            }
        } ?: HostStatus(HostReachability.Offline, "timed out")
    }

    /**
     * Best-effort discovery: `GET /remote/hosts` only answers callers holding the daemon's local
     * token, so this usually works only for a host added with its `auth.token`.
     */
    suspend fun discoverHosts(): Result<List<RemoteHost>> {
        val known = hosts.value.map { it.baseUrl }.toSet()
        val found = mutableListOf<RemoteHost>()
        var lastError: Throwable? = null
        for (host in hosts.value) {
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
        if (fg) refreshSessions()
    }

    private fun startPolling() {
        pollJob?.cancel()
        pollJob = scope.launch {
            while (true) {
                delay(settings.value.pollSeconds * 1000L)
                if (_foreground.value && currentHost.value != null) fetchSessions()
            }
        }
    }

    fun refreshSessions() {
        scope.launch {
            _refreshing.value = true
            fetchSessions()
            _refreshing.value = false
        }
    }

    private suspend fun fetchSessions() {
        val host = currentHost.value ?: return
        val api = runCatching { apiFor(host) }.getOrNull() ?: return
        runCatching { api.sessions() }
            .onSuccess { list ->
                if (currentHost.value?.id != host.id) return
                detectAttention(host.id, _sessions.value, list)
                _sessions.value = list
                _sessionsError.value = null
                _hostStatus.value = _hostStatus.value + (host.id to HostStatus(HostReachability.Online))
            }
            .onFailure { e ->
                if (currentHost.value?.id != host.id) return
                _sessionsError.value = e.message ?: "Couldn't reach ${host.name}"
                val reach = if (e is ApiException && e.code == 401) HostReachability.Unauthorized else HostReachability.Offline
                _hostStatus.value = _hostStatus.value + (host.id to HostStatus(reach, e.message))
            }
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

    fun session(id: String): Session? = _sessions.value.firstOrNull { it.id == id }

    /** Optimistic PATCH: applies locally, rolls back and reports on failure (e.g. 409 mid-turn). */
    fun updateSession(id: String, req: UpdateSessionRequest, failure: String = "Couldn't update session") {
        val api = api() ?: return
        val previous = _sessions.value
        _sessions.value = previous.map { if (it.id == id) it.applying(req) else it }
        scope.launch {
            runCatching { api.updateSession(id, req) }
                .onSuccess { updated -> _sessions.value = _sessions.value.map { if (it.id == id) updated else it } }
                .onFailure { e ->
                    _sessions.value = previous
                    val busy = e is ApiException && e.code == 409
                    _messages.tryEmit(if (busy) "The agent is mid-turn; try again once it finishes." else "$failure: ${e.message}")
                }
        }
    }

    fun approve(session: Session, yes: Boolean) {
        val api = api() ?: return
        scope.launch {
            runCatching { api.sendKeys(session.id, if (yes) "y" else "n", enter = true) }
                .onSuccess { delay(400); fetchSessions() }
                .onFailure { _messages.tryEmit("Couldn't send ${if (yes) "approval" else "denial"}: ${it.message}") }
        }
    }

    suspend fun createSession(req: CreateSessionRequest): Result<Session> {
        val api = api() ?: return Result.failure(IllegalStateException("No host selected"))
        return runCatching { api.createSession(req) }.onSuccess { fetchSessions() }
    }

    fun deleteSession(id: String) {
        val api = api() ?: return
        val previous = _sessions.value
        _sessions.value = previous.filterNot { it.id == id }
        scope.launch {
            runCatching { api.deleteSession(id) }.onFailure {
                _sessions.value = previous
                _messages.tryEmit("Couldn't end session: ${it.message}")
            }
        }
    }

    suspend fun models(force: Boolean = false): ModelCatalog? {
        val host = currentHost.value ?: return null
        if (!force) modelCache[host.id]?.let { return it }
        return runCatching { apiFor(host).models() }.getOrNull()?.also { modelCache[host.id] = it }
    }

    fun post(message: String) {
        _messages.tryEmit(message)
    }

    // ------------------------------------------------------------ Settings passthrough

    val store get() = settingsStore

    fun updateSettings(block: suspend SettingsStore.() -> Unit) {
        scope.launch { settingsStore.block() }
    }

    companion object {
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
