package dev.clanman.android.data.repo

import android.os.Build
import dev.clanman.android.data.api.ApiException
import dev.clanman.android.data.api.ConnectApi
import dev.clanman.android.data.api.ConnectRoute
import dev.clanman.android.data.model.SyncAccount
import dev.clanman.android.data.model.SyncDevice
import dev.clanman.android.ui.components.relativeAgo
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Job
import kotlinx.coroutines.async
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.SerializationException
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import java.io.IOException
import java.net.UnknownHostException
import java.time.Instant
import java.util.concurrent.ConcurrentHashMap
import javax.net.ssl.SSLException

/** Progress of the device-code sign-in shown on the Clanman Connect card. */
sealed interface SignInState {
    data object Idle : SignInState
    data object Starting : SignInState
    data class Waiting(val userCode: String, val verificationUrl: String, val expiresAt: Instant?) : SignInState
    data class Failed(val message: String) : SignInState
}

/** No route answered for a Connect machine; [message] is meant for the user. */
class ConnectUnreachableException(message: String) : IOException(message)

/**
 * Clanman Connect: signs in to the user's self-hosted sync server, keeps the account's
 * machines (`/devices`) fresh and picks a working route to each one (direct first, relay last).
 */
class ConnectManager(
    private val store: SettingsStore,
    private val vault: TokenVault,
    private val scope: CoroutineScope,
    private val foreground: StateFlow<Boolean>,
    private val notify: (String) -> Unit,
) {
    private val _server = MutableStateFlow<String?>(null)
    /** Remembered server URL (normalized), kept after sign-out so it's prefilled next time. */
    val server: StateFlow<String?> = _server.asStateFlow()

    private val _account = MutableStateFlow<SyncAccount?>(null)
    val account: StateFlow<SyncAccount?> = _account.asStateFlow()

    private val _token = MutableStateFlow(vault.get(TOKEN_KEY))
    private val _signedIn = MutableStateFlow(!_token.value.isNullOrBlank())
    val signedIn: StateFlow<Boolean> = _signedIn.asStateFlow()

    private val _devices = MutableStateFlow<List<SyncDevice>>(emptyList())
    val devices: StateFlow<List<SyncDevice>> = _devices.asStateFlow()

    private val _routes = MutableStateFlow<Map<String, ConnectRoute>>(emptyMap())
    /** host_id → route in use, for machines probed so far. */
    val routes: StateFlow<Map<String, ConnectRoute>> = _routes.asStateFlow()

    private val _signIn = MutableStateFlow<SignInState>(SignInState.Idle)
    val signIn: StateFlow<SignInState> = _signIn.asStateFlow()

    private val _refreshing = MutableStateFlow(false)
    val refreshing: StateFlow<Boolean> = _refreshing.asStateFlow()

    private val _error = MutableStateFlow<String?>(null)
    /** Server-level problem from the last device refresh (unreachable, signed out remotely). */
    val error: StateFlow<String?> = _error.asStateFlow()

    private val _loaded = MutableStateFlow(false)
    val loaded: StateFlow<Boolean> = _loaded.asStateFlow()

    private var signInJob: Job? = null
    private var lastRefresh: Instant = Instant.EPOCH
    private val inFlight = ConcurrentHashMap<String, Deferred<Result<ConnectRoute>>>()

    init {
        scope.launch {
            _server.value = _server.value ?: store.connectServer.first()
            _account.value = _account.value ?: store.connectAccount.first()
            if (_devices.value.isEmpty() && _signedIn.value) _devices.value = store.connectDevices.first()
            _loaded.value = true
            if (_signedIn.value && foreground.value) refreshDevices()
        }
        scope.launch {
            while (true) {
                delay(REFRESH_MS)
                if (foreground.value && _signedIn.value) refreshDevices()
            }
        }
    }

    fun token(): String? = _token.value

    fun onForeground() {
        if (_signedIn.value && Instant.now().isAfter(lastRefresh.plusSeconds(30))) scope.launch { refreshDevices() }
    }

    // ------------------------------------------------------------ Sign-in

    fun startSignIn(rawUrl: String) {
        signInJob?.cancel()
        val url = ConnectApi.normalizeServer(rawUrl)
        if (url == null) {
            _signIn.value = SignInState.Failed("Enter your server's address, like https://clanman.example.com or http://192.168.1.10:7430.")
            return
        }
        _signIn.value = SignInState.Starting
        signInJob = scope.launch {
            try {
                runSignIn(url)
            } catch (e: SignInFailure) {
                _signIn.value = SignInState.Failed(e.message ?: "Sign-in failed")
            }
        }
    }

    fun cancelSignIn() {
        signInJob?.cancel()
        signInJob = null
        _signIn.value = SignInState.Idle
    }

    private suspend fun runSignIn(url: String) {
        val api = ConnectApi(url, null)
        val service = try {
            api.service()
        } catch (e: Exception) {
            throw SignInFailure(serverProblem(url, e))
        }
        when (service) {
            "clanman-sync" -> Unit
            "clanmand" -> throw SignInFailure(
                "That's a computer running clanmand, not your Clanman server. The server usually listens on port 7430.",
            )
            else -> throw SignInFailure("$url answered, but it isn't a Clanman server. Check the address.")
        }
        _server.value = url
        store.setConnectServer(url)

        val start = try {
            api.start(deviceName())
        } catch (e: Exception) {
            throw SignInFailure("Couldn't start sign-in: ${serverProblem(url, e)}")
        }
        val expires = ConnectApi.parseInstant(start.expiresAt)
        _signIn.value = SignInState.Waiting(start.userCode, rebase(start.verificationUrl, url), expires)

        while (true) {
            delay(POLL_MS)
            if (expires != null && Instant.now().isAfter(expires)) throw SignInFailure(EXPIRED)
            val resp = try {
                api.poll(start.deviceCode)
            } catch (e: ApiException) {
                if (e.code == 404) throw SignInFailure(EXPIRED)
                continue
            } catch (_: IOException) {
                continue // a blip while the user is in the browser; keep polling until it expires
            } catch (_: SerializationException) {
                continue
            }
            if (!resp.completed) continue
            val token = resp.accessToken ?: throw SignInFailure("The server approved the sign-in but sent no token. Try again.")
            vault.put(TOKEN_KEY, token)
            _token.value = token
            _signedIn.value = true
            _account.value = resp.account
            store.setConnectAccount(resp.account)
            _error.value = null
            _signIn.value = SignInState.Idle
            notify("Signed in to Clanman Connect" + (resp.account?.let { " as ${it.name.ifBlank { it.email }}" } ?: ""))
            refreshDevices()
            return
        }
    }

    /** Revokes the token on the server (best effort) and forgets the account locally. */
    fun signOut() {
        val url = _server.value
        val token = _token.value
        scope.launch {
            forget()
            if (url != null && token != null) withTimeoutOrNull(8_000) { runCatching { ConnectApi(url, token).logout() } }
        }
    }

    private suspend fun forget() {
        vault.put(TOKEN_KEY, null)
        _token.value = null
        _signedIn.value = false
        _account.value = null
        _devices.value = emptyList()
        _routes.value = emptyMap()
        _error.value = null
        store.setConnectAccount(null)
        store.setConnectDevices(emptyList())
        store.saveSyncState(SyncState(null, null, dirty = false, changedAt = 0L))
    }

    // ------------------------------------------------------------ Devices

    /** `GET /devices`; keeps the cached list when the server can't be reached. */
    suspend fun refreshDevices(): Result<List<SyncDevice>> {
        val url = _server.value
        val token = _token.value
        if (url == null || token.isNullOrBlank()) return Result.success(emptyList())
        _refreshing.value = true
        try {
            val result = runCatching { ConnectApi(url, token).devices() }
            result
                .onSuccess { list ->
                    lastRefresh = Instant.now()
                    if (!_signedIn.value) return Result.success(emptyList())
                    _devices.value = list
                    _error.value = null
                    _routes.update { routes -> routes.filterKeys { id -> list.any { it.hostId == id } } }
                    store.setConnectDevices(list)
                }
                .onFailure { e ->
                    if (e is ApiException && e.code == 401) {
                        forget()
                        _error.value = "Your Clanman server signed this phone out. Sign in again."
                        notify("Signed out of Clanman Connect: the server no longer accepts this phone's token.")
                    } else {
                        _error.value = serverProblem(url, e)
                    }
                }
            return result
        } finally {
            _refreshing.value = false
        }
    }

    fun device(hostId: String): SyncDevice? = _devices.value.firstOrNull { it.hostId == hostId }

    // ------------------------------------------------------------ Routes

    /** Base URL to use for [hostId] right now: the probed route, else the best guess (relay first). */
    fun baseUrlFor(hostId: String): String? {
        _routes.value[hostId]?.let { return it.baseUrl }
        val server = _server.value ?: return null
        val candidates = ConnectApi.candidates(device(hostId)?.endpoints.orEmpty(), server, hostId)
        return candidates.firstOrNull { ConnectApi.isRelay(it) } ?: candidates.firstOrNull() ?: "$server/relay/$hostId"
    }

    /**
     * Probes the machine's endpoints (loopback skipped) and remembers the first that answers.
     * Concurrent callers for the same machine share one probe.
     */
    suspend fun resolveRoute(hostId: String): Result<ConnectRoute> {
        val job = inFlight.computeIfAbsent(hostId) {
            scope.async(start = CoroutineStart.LAZY) {
                try {
                    doResolve(hostId)
                } finally {
                    inFlight.remove(hostId)
                }
            }
        }
        return job.await()
    }

    private suspend fun doResolve(hostId: String): Result<ConnectRoute> {
        val server = _server.value ?: return Result.failure(ConnectUnreachableException("Not signed in to Clanman Connect."))
        var device = device(hostId)
        var candidates = ConnectApi.candidates(device?.endpoints.orEmpty(), server, hostId)
        var route = ConnectApi.pickRoute(candidates)
        if (route == null) {
            // The list may be stale (the tunnel may have come up since): refresh, and re-probe if it changed.
            // Offline machines are retried on every poll, so don't hit /devices more than every 20 s.
            if (Instant.now().isAfter(lastRefresh.plusSeconds(20))) {
                refreshDevices().getOrNull()?.let { list -> device = list.firstOrNull { it.hostId == hostId } ?: device }
            }
            val fresh = ConnectApi.candidates(device?.endpoints.orEmpty(), server, hostId)
            if (fresh != candidates) {
                candidates = fresh
                route = ConnectApi.pickRoute(candidates)
            }
        }
        if (route != null) {
            _routes.update { it + (hostId to route) }
            return Result.success(route)
        }
        _routes.update { it - hostId }
        return Result.failure(ConnectUnreachableException(unreachableMessage(device)))
    }

    private fun unreachableMessage(d: SyncDevice?): String {
        if (d == null) return "This computer is no longer on your Clanman account."
        val hasRelay = d.endpoints.any(ConnectApi::isRelay)
        val online = ConnectApi.isOnline(d.lastSeen)
        val seen = relativeAgo(d.lastSeen).ifBlank { "a while ago" }
        val serverError = _error.value
        return when {
            !online -> "${d.hostname} is offline (last seen $seen). $NOT_CONNECTED"
            !hasRelay && serverError != null -> "Couldn't reach ${d.hostname} directly. $serverError"
            !hasRelay -> NOT_CONNECTED
            serverError != null -> "Couldn't reach ${d.hostname} directly, and $serverError"
            else -> "Couldn't reach ${d.hostname} directly or through your server's relay. Try again in a moment."
        }
    }

    // ------------------------------------------------------------ Helpers

    private class SignInFailure(message: String) : Exception(message)

    companion object {
        const val TOKEN_KEY = "clanman-connect"
        const val NOT_CONNECTED = "This computer isn't connected to your server; make sure clanmand is running and signed in."
        const val EXPIRED = "The sign-in code expired. Start again."
        private const val POLL_MS = 2_000L
        private const val REFRESH_MS = 60_000L

        fun deviceName(): String {
            val man = Build.MANUFACTURER.orEmpty().replaceFirstChar { it.titlecase() }
            val model = Build.MODEL.orEmpty()
            val name = if (model.startsWith(man, ignoreCase = true)) model else "$man $model"
            return "${name.trim().ifBlank { "Android phone" }} (Clanman for Android)"
        }

        /** Human-readable reason a sync-server call failed. */
        fun serverProblem(url: String, e: Throwable): String = when (e) {
            is ApiException -> when (e.code) {
                404 -> "$url answered, but it isn't a Clanman server. Check the address."
                else -> "your Clanman server answered with an error: ${e.message}"
            }
            is UnknownHostException -> "couldn't find $url. Check the address and your connection."
            is SSLException -> "couldn't make a secure connection to $url. If the server has no TLS certificate, use http://…:7430."
            is SerializationException, is IllegalArgumentException ->
                "$url answered, but it isn't a Clanman server. Check the address."
            else -> "your Clanman server at $url is unreachable (${e.message ?: "no response"})."
        }.replaceFirstChar { it.uppercase() }

        /**
         * Without `CLANMAN_SYNC_PUBLIC_URL` the server builds links from the Host header with
         * `http://`; behind a TLS proxy keep the scheme and port the user entered.
         */
        fun rebase(link: String, server: String): String {
            val v = link.toHttpUrlOrNull() ?: return link
            val s = server.toHttpUrlOrNull() ?: return link
            if (v.host != s.host) return link
            return v.newBuilder().scheme(s.scheme).port(s.port).build().toString()
        }
    }
}
