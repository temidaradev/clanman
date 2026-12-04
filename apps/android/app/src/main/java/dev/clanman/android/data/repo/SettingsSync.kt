package dev.clanman.android.data.repo

import dev.clanman.android.data.api.ApiException
import dev.clanman.android.data.api.ConnectApi
import dev.clanman.android.data.model.ClanJson
import dev.clanman.android.data.model.SettingsCodec
import dev.clanman.android.data.model.SyncedSettings
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.serialization.json.JsonObject
import java.time.Instant
import java.time.temporal.ChronoUnit

sealed interface SyncStatus {
    /** Not signed in to Clanman Connect: settings stay on this device. */
    data object LocalOnly : SyncStatus
    data object Syncing : SyncStatus
    data class Synced(val at: Instant) : SyncStatus
    data class Failed(val message: String) : SyncStatus
}

/**
 * Settings sync with the Clanman Connect server (`docs/settings-sync.md`):
 *
 * - pulls on launch, on returning to the foreground and every ~60 s, and applies the
 *   server's copy when its `updated_at` is newer than what was last applied;
 * - a local change is pushed ~1 s later (debounced) as the full object (the last received
 *   `data` with the known keys merged in, so unknown keys survive) with `updated_at = now`,
 *   and the response is adopted;
 * - signed out or offline, changes are remembered (dirty) and pushed on the next sync.
 *
 * Conflicts are last-write-wins by time: a pending local edit loses to a server copy written
 * after it.
 */
class SettingsSync(
    private val store: SettingsStore,
    private val connect: ConnectManager,
    private val scope: CoroutineScope,
    private val foreground: StateFlow<Boolean>,
) {
    private val _status = MutableStateFlow<SyncStatus>(SyncStatus.LocalOnly)
    val status: StateFlow<SyncStatus> = _status.asStateFlow()

    private val mutex = Mutex()
    private var state: SyncState? = null
    private var current: AppSettings? = null
    /** The synced part of the settings as last seen, to tell real edits from bookkeeping writes. */
    private var lastSeen: AppSettings? = null
    private var pushJob: Job? = null
    private var lastPull = 0L

    init {
        scope.launch {
            store.settingsWithSync.collect { (s, st) -> onStored(s, st) }
        }
        scope.launch {
            connect.signedIn.collect { signedIn ->
                if (signedIn) pull(force = true) else _status.value = SyncStatus.LocalOnly
            }
        }
        scope.launch {
            while (true) {
                delay(PULL_INTERVAL_MS)
                if (foreground.value && connect.signedIn.value) pull(force = true)
            }
        }
    }

    fun onForeground() {
        if (connect.signedIn.value) scope.launch { pull(force = false) }
    }

    /** Pull now (Settings → "Sync now"). */
    fun syncNow() {
        scope.launch { pull(force = true) }
    }

    private suspend fun onStored(s: AppSettings, st: SyncState) {
        current = s
        if (st.data == null) {
            // First run: today's settings are the baseline; nothing to push until something changes.
            val init = SyncState(SettingsCodec.encode(s).toString(), null, dirty = false, changedAt = 0L)
            state = init
            lastSeen = s.synced()
            store.saveSyncState(init)
            scope.launch { pull(force = true) }
            return
        }
        state = st
        val synced = s.synced()
        val previous = lastSeen
        lastSeen = synced
        if (previous == null) {
            // Launch: pull (which also pushes edits left over from last time, made offline or signed out).
            scope.launch { pull(force = true) }
            return
        }
        if (previous == synced) return // a bookkeeping write, not an edit
        val next = st.copy(dirty = true, changedAt = System.currentTimeMillis())
        state = next
        store.saveSyncState(next)
        schedulePush()
    }

    private fun schedulePush() {
        pushJob?.cancel()
        pushJob = scope.launch {
            delay(DEBOUNCE_MS)
            mutex.withLock { pushLocked() }
        }
    }

    private suspend fun pull(force: Boolean) {
        val now = System.currentTimeMillis()
        if (!force && now - lastPull < MIN_FOREGROUND_PULL_MS) return
        lastPull = now
        mutex.withLock {
            val api = api() ?: run {
                _status.value = SyncStatus.LocalOnly
                return
            }
            val st = state ?: return
            if (_status.value !is SyncStatus.Synced) _status.value = SyncStatus.Syncing
            val remote = try {
                api.settings()
            } catch (e: Exception) {
                fail(e)
                return
            }
            val known = SyncedSettings.parseTime(st.updatedAt) ?: Instant.EPOCH
            val remoteAt = remote.instant
            when {
                // First sync on a brand-new device: adopt the account's existing settings
                // instead of overwriting them with pre-sign-in local changes/defaults.
                st.updatedAt == null && remote.data.isNotEmpty() -> apply(remote)
                st.dirty && remoteAt.toEpochMilli() > st.changedAt -> apply(remote)
                st.dirty -> {
                    pushLocked(remoteBase = remote.data)
                    return
                }
                remoteAt.isAfter(known) -> apply(remote)
                remoteAt == Instant.EPOCH && remote.data.isEmpty() -> {
                    // Nothing on the account yet: seed it with this device's settings.
                    state = st.copy(dirty = true, changedAt = System.currentTimeMillis())
                    pushLocked(remoteBase = remote.data)
                    return
                }
            }
            _status.value = SyncStatus.Synced(Instant.now())
        }
    }

    /** PUTs the full object; must hold [mutex]. */
    private suspend fun pushLocked(remoteBase: JsonObject? = null) {
        val st = state ?: return
        val s = current ?: return
        if (!st.dirty) return
        val api = api() ?: run {
            _status.value = SyncStatus.LocalOnly
            return
        }
        _status.value = SyncStatus.Syncing
        val base = remoteBase ?: parseData(st.data)
        val payload = SyncedSettings(
            Instant.now().truncatedTo(ChronoUnit.MILLIS).toString(),
            SettingsCodec.encode(s, base),
        )
        val resp = try {
            api.putSettings(payload)
        } catch (e: Exception) {
            fail(e)
            return
        }
        val latest = current ?: s
        if (latest.synced() != s.synced()) {
            // Edited again while the request was in flight: keep the edit with a fresh timestamp so
            // a subsequent pull never overwrites it before the debounced push fires.
            val freshChangedAt = maxOf(state?.changedAt ?: 0L, System.currentTimeMillis())
            state = SyncState(resp.data.toString(), resp.updatedAt, dirty = true, changedAt = freshChangedAt)
            store.saveSyncState(state!!)
            schedulePush()
            return
        }
        apply(resp)
        _status.value = SyncStatus.Synced(Instant.now())
    }

    private suspend fun apply(remote: SyncedSettings) {
        val s = current ?: return
        val st = state ?: return
        val applied = SettingsCodec.decode(remote.data, s)
        val next = SyncState(remote.data.toString(), remote.updatedAt, dirty = false, changedAt = st.changedAt)
        state = next
        current = applied
        lastSeen = applied.synced()
        store.applySynced(applied, next)
    }

    private fun fail(e: Exception) {
        if (e is ApiException && e.code == 401) {
            _status.value = SyncStatus.Failed("Your Clanman server no longer accepts this phone. Sign in again.")
            return
        }
        _status.value = SyncStatus.Failed(e.message ?: "Couldn't reach your Clanman server")
    }

    private fun api(): ConnectApi? {
        val server = connect.server.value ?: return null
        val token = connect.token()?.takeIf { it.isNotBlank() } ?: return null
        if (!connect.signedIn.value) return null
        return ConnectApi(server, token)
    }

    private fun parseData(raw: String?): JsonObject =
        raw?.let { runCatching { ClanJson.parseToJsonElement(it) as? JsonObject }.getOrNull() } ?: JsonObject(emptyMap())

    companion object {
        private const val DEBOUNCE_MS = 1_000L
        private const val PULL_INTERVAL_MS = 60_000L
        private const val MIN_FOREGROUND_PULL_MS = 10_000L
    }
}
