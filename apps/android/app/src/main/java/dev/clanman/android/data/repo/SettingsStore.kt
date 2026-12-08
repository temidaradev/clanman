package dev.clanman.android.data.repo

import android.content.Context
import androidx.datastore.preferences.core.MutablePreferences
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.booleanPreferencesKey
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.intPreferencesKey
import androidx.datastore.preferences.core.longPreferencesKey
import androidx.datastore.preferences.core.stringPreferencesKey
import androidx.datastore.preferences.preferencesDataStore
import dev.clanman.android.data.model.ClanJson
import dev.clanman.android.data.model.Host
import dev.clanman.android.data.model.SessionTemplate
import dev.clanman.android.data.model.SyncAccount
import dev.clanman.android.data.model.SyncDevice
import dev.clanman.android.ui.theme.ThemeId
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.builtins.MapSerializer
import kotlinx.serialization.builtins.serializer

val Context.clanDataStore by preferencesDataStore(name = "clanman")

/** Spinner glyph sets for the chat working indicator; [syncId] is the synced `indicator.style`. */
enum class SpinnerStyle(val label: String, val syncId: String, val frames: List<String>) {
    Claude("Claude", "claude", listOf("·", "✢", "✳", "✶", "✻", "✽").let { up -> up + up.drop(1).dropLast(1).reversed() }),
    Braille("Braille", "braille", listOf("⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏")),
    Dots("Dots", "dots", listOf("●∙∙", "∙●∙", "∙∙●", "∙●∙")),
    Arc("Arc", "arc", listOf("◜", "◠", "◝", "◞", "◡", "◟")),
    ;

    companion object {
        fun fromSyncId(id: String?): SpinnerStyle? = entries.firstOrNull { it.syncId == id?.trim()?.lowercase() }
    }
}

/** Where the integrated shell panel docks on tablets (`terminal.shell_panel`). */
enum class ShellDock(val syncId: String, val label: String) {
    Bottom("bottom", "Bottom"),
    Right("right", "Right"),
    ;

    companion object {
        fun fromSyncId(id: String?): ShellDock? = entries.firstOrNull { it.syncId == id?.trim()?.lowercase() }
    }
}

data class AppSettings(
    val theme: ThemeId = ThemeId.Midnight,
    val spinner: SpinnerStyle = SpinnerStyle.Claude,
    val verbs: List<String> = DEFAULT_VERBS,
    val tips: List<String> = DEFAULT_TIPS,
    val showTips: Boolean = true,
    val showElapsed: Boolean = true,
    val mirrorAgentStatus: Boolean = true,
    val tipIntervalSecs: Int = 8,
    val chatFontSize: Int = DEFAULT_CHAT_FONT,
    val terminalFontSize: Int = DEFAULT_TERMINAL_FONT,
    val shellPanel: ShellDock = ShellDock.Bottom,
    val newSessionHarness: String = "claude",
    val newSessionProfile: String = "native",
    val newSessionModel: String = "",
    /** Device-local (not synced). */
    val pollSeconds: Int = 4,
) {
    val effectiveVerbs get() = verbs.ifEmpty { DEFAULT_VERBS }

    /** The part that's shared across devices (everything but the device-local fields). */
    fun synced(): AppSettings = copy(pollSeconds = 0)

    companion object {
        const val DEFAULT_CHAT_FONT = 14
        const val DEFAULT_TERMINAL_FONT = 13
        val CHAT_FONT_RANGE = 11..22
        val TERMINAL_FONT_RANGE = 6..32
        val TIP_INTERVAL_RANGE = 2..120

        val DEFAULT_VERBS = listOf(
            "Synthesizing", "Pondering", "Noodling", "Clauding", "Percolating", "Conjuring", "Brewing",
            "Cogitating", "Finagling", "Moseying", "Schlepping", "Spelunking", "Tinkering", "Vibing",
            "Whirring", "Wrangling", "Zigzagging", "Marinating", "Ruminating", "Simmering", "Honking",
            "Puttering", "Forging", "Hatching", "Incubating", "Manifesting", "Orbiting", "Philosophising",
            "Reticulating", "Musing",
        )
        val DEFAULT_TIPS = listOf(
            "Swipe to the Terminal tab to drive the raw tmux pane",
            "Tap the model chip to switch agent or model for the next turn",
            "Swipe a session left to archive it, right to pin it",
            "Isolate risky work in a git worktree from New session",
            "Pull down on Usage to force a fresh snapshot",
            "The Changes tab shows the working tree diff",
            "Approve a pending prompt straight from the session list",
            "Pinch the terminal to change its font size",
        )
    }
}

/** What the settings sync remembers between launches (see [SettingsSync]). */
data class SyncState(
    /** The last `data` object received from (or accepted by) the server, unknown keys included. */
    val data: String?,
    /** Its `updated_at`, as the server sent it. */
    val updatedAt: String?,
    /** Local changes not pushed yet, and when they were made (epoch ms). */
    val dirty: Boolean,
    val changedAt: Long,
)

class SettingsStore(private val context: Context) {
    private object K {
        val theme = stringPreferencesKey("theme")
        val spinner = stringPreferencesKey("spinner")
        val verbs = stringPreferencesKey("verbs")
        val tips = stringPreferencesKey("tips")
        val showTips = booleanPreferencesKey("show_tips")
        val showElapsed = booleanPreferencesKey("show_elapsed")
        val mirror = booleanPreferencesKey("mirror_agent")
        val tipInterval = intPreferencesKey("tip_interval_secs")
        val chatFont = intPreferencesKey("chat_font_size")
        val terminalFont = intPreferencesKey("terminal_font_size")
        val shellPanel = stringPreferencesKey("shell_panel")
        val nsHarness = stringPreferencesKey("new_session_harness")
        val nsProfile = stringPreferencesKey("new_session_profile")
        val nsModel = stringPreferencesKey("new_session_model")
        val poll = intPreferencesKey("poll_seconds")
        val hosts = stringPreferencesKey("hosts")
        val currentHost = stringPreferencesKey("current_host")
        val onboarded = booleanPreferencesKey("onboarded")
        val connectServer = stringPreferencesKey("connect_server")
        val connectAccount = stringPreferencesKey("connect_account")
        val connectDevices = stringPreferencesKey("connect_devices")

        val syncData = stringPreferencesKey("sync_data")
        val syncUpdatedAt = stringPreferencesKey("sync_updated_at")
        val syncDirty = booleanPreferencesKey("sync_dirty")
        val syncChangedAt = longPreferencesKey("sync_changed_at")

        val updateCheckedAt = longPreferencesKey("update_checked_at")
        val updateRelease = stringPreferencesKey("update_release")
        val updateDismissed = stringPreferencesKey("update_dismissed")
        val sessionDrafts = stringPreferencesKey("session_drafts")
        val sessionTemplates = stringPreferencesKey("session_templates")
    }

    private val listSer = ListSerializer(String.serializer())
    private val mapSer = MapSerializer(String.serializer(), String.serializer())
    private val hostsSer = ListSerializer(Host.serializer())
    private val devicesSer = ListSerializer(SyncDevice.serializer())
    private val templatesSer = ListSerializer(SessionTemplate.serializer())

    private fun read(p: Preferences) = AppSettings(
        theme = p[K.theme]?.let { v -> ThemeId.entries.firstOrNull { it.name == v } } ?: ThemeId.Midnight,
        spinner = p[K.spinner]?.let { v -> SpinnerStyle.entries.firstOrNull { it.name == v } } ?: SpinnerStyle.Claude,
        verbs = p[K.verbs]?.let { decodeList(it) } ?: AppSettings.DEFAULT_VERBS,
        tips = p[K.tips]?.let { decodeList(it) } ?: AppSettings.DEFAULT_TIPS,
        showTips = p[K.showTips] ?: true,
        showElapsed = p[K.showElapsed] ?: true,
        mirrorAgentStatus = p[K.mirror] ?: true,
        tipIntervalSecs = (p[K.tipInterval] ?: 8).coerceIn(AppSettings.TIP_INTERVAL_RANGE),
        chatFontSize = (p[K.chatFont] ?: AppSettings.DEFAULT_CHAT_FONT).coerceIn(AppSettings.CHAT_FONT_RANGE),
        terminalFontSize = (p[K.terminalFont] ?: AppSettings.DEFAULT_TERMINAL_FONT).coerceIn(AppSettings.TERMINAL_FONT_RANGE),
        shellPanel = ShellDock.fromSyncId(p[K.shellPanel]) ?: ShellDock.Bottom,
        newSessionHarness = p[K.nsHarness] ?: "claude",
        newSessionProfile = p[K.nsProfile] ?: "native",
        newSessionModel = p[K.nsModel] ?: "",
        pollSeconds = (p[K.poll] ?: 4).coerceIn(1, 30),
    )

    val settings: Flow<AppSettings> = context.clanDataStore.data.map(::read)

    val hosts: Flow<List<Host>> = context.clanDataStore.data.map { p ->
        p[K.hosts]?.let { runCatching { ClanJson.decodeFromString(hostsSer, it) }.getOrNull() } ?: emptyList()
    }

    val currentHostId: Flow<String?> = context.clanDataStore.data.map { it[K.currentHost] }
    val onboarded: Flow<Boolean> = context.clanDataStore.data.map { it[K.onboarded] ?: false }

    /** Clanman Connect: the remembered server URL, signed-in account and last device list. */
    val connectServer: Flow<String?> = context.clanDataStore.data.map { it[K.connectServer] }
    val connectAccount: Flow<SyncAccount?> = context.clanDataStore.data.map { p ->
        p[K.connectAccount]?.let { runCatching { ClanJson.decodeFromString(SyncAccount.serializer(), it) }.getOrNull() }
    }
    val connectDevices: Flow<List<SyncDevice>> = context.clanDataStore.data.map { p ->
        p[K.connectDevices]?.let { runCatching { ClanJson.decodeFromString(devicesSer, it) }.getOrNull() } ?: emptyList()
    }

    private fun decodeList(s: String) = runCatching { ClanJson.decodeFromString(listSer, s) }.getOrNull()

    private suspend fun set(block: (MutablePreferences) -> Unit) {
        context.clanDataStore.edit { block(it) }
    }

    suspend fun setTheme(t: ThemeId) = set { it[K.theme] = t.name }
    suspend fun setSpinner(s: SpinnerStyle) = set { it[K.spinner] = s.name }
    suspend fun setVerbs(v: List<String>) = set { it[K.verbs] = ClanJson.encodeToString(listSer, v) }
    suspend fun setTips(v: List<String>) = set { it[K.tips] = ClanJson.encodeToString(listSer, v) }
    suspend fun setShowTips(b: Boolean) = set { it[K.showTips] = b }
    suspend fun setShowElapsed(b: Boolean) = set { it[K.showElapsed] = b }
    suspend fun setMirror(b: Boolean) = set { it[K.mirror] = b }
    suspend fun setTipInterval(s: Int) = set { it[K.tipInterval] = s.coerceIn(AppSettings.TIP_INTERVAL_RANGE) }
    suspend fun setChatFontSize(s: Int) = set { it[K.chatFont] = s.coerceIn(AppSettings.CHAT_FONT_RANGE) }
    suspend fun setTerminalFontSize(s: Int) = set { it[K.terminalFont] = s.coerceIn(AppSettings.TERMINAL_FONT_RANGE) }
    suspend fun setShellPanel(d: ShellDock) = set { it[K.shellPanel] = d.syncId }
    suspend fun setNewSessionDefaults(harness: String, profile: String, model: String) = set {
        it[K.nsHarness] = harness
        it[K.nsProfile] = profile
        it[K.nsModel] = model
    }
    suspend fun setPollSeconds(s: Int) = set { it[K.poll] = s.coerceIn(1, 30) }
    suspend fun setOnboarded(b: Boolean) = set { it[K.onboarded] = b }

    suspend fun resetIndicator() = set { p ->
        p.remove(K.spinner)
        p.remove(K.verbs)
        p.remove(K.tips)
        p.remove(K.showTips)
        p.remove(K.showElapsed)
        p.remove(K.mirror)
        p.remove(K.tipInterval)
    }

    suspend fun saveHosts(hosts: List<Host>) = set { it[K.hosts] = ClanJson.encodeToString(hostsSer, hosts) }
    suspend fun setConnectServer(url: String) = set { it[K.connectServer] = url }
    suspend fun setConnectAccount(a: SyncAccount?) = set {
        if (a == null) it.remove(K.connectAccount) else it[K.connectAccount] = ClanJson.encodeToString(SyncAccount.serializer(), a)
    }
    suspend fun setConnectDevices(d: List<SyncDevice>) = set { it[K.connectDevices] = ClanJson.encodeToString(devicesSer, d) }
    suspend fun setCurrentHost(id: String?) = set { if (id == null) it.remove(K.currentHost) else it[K.currentHost] = id }

    // ------------------------------------------------------------ Settings sync

    suspend fun syncState(): SyncState = context.clanDataStore.data.first().let { p ->
        SyncState(p[K.syncData], p[K.syncUpdatedAt], p[K.syncDirty] ?: false, p[K.syncChangedAt] ?: 0L)
    }

    suspend fun saveSyncState(s: SyncState) = set { p ->
        if (s.data == null) p.remove(K.syncData) else p[K.syncData] = s.data
        if (s.updatedAt == null) p.remove(K.syncUpdatedAt) else p[K.syncUpdatedAt] = s.updatedAt
        p[K.syncDirty] = s.dirty
        p[K.syncChangedAt] = s.changedAt
    }

    /**
     * Writes every synced field of [s] and the sync bookkeeping in one transaction, so the
     * settings flow emits once with the remote copy already recorded as the baseline.
     */
    suspend fun applySynced(s: AppSettings, state: SyncState) = set { p ->
        p[K.theme] = s.theme.name
        p[K.spinner] = s.spinner.name
        p[K.verbs] = ClanJson.encodeToString(listSer, s.verbs)
        p[K.tips] = ClanJson.encodeToString(listSer, s.tips)
        p[K.showTips] = s.showTips
        p[K.showElapsed] = s.showElapsed
        p[K.mirror] = s.mirrorAgentStatus
        p[K.tipInterval] = s.tipIntervalSecs
        p[K.chatFont] = s.chatFontSize
        p[K.terminalFont] = s.terminalFontSize
        p[K.shellPanel] = s.shellPanel.syncId
        p[K.nsHarness] = s.newSessionHarness
        p[K.nsProfile] = s.newSessionProfile
        p[K.nsModel] = s.newSessionModel
        if (state.data == null) p.remove(K.syncData) else p[K.syncData] = state.data
        if (state.updatedAt == null) p.remove(K.syncUpdatedAt) else p[K.syncUpdatedAt] = state.updatedAt
        p[K.syncDirty] = state.dirty
        p[K.syncChangedAt] = state.changedAt
    }

    /** Raw settings + sync bookkeeping, read together (consistent snapshot). */
    val settingsWithSync: Flow<Pair<AppSettings, SyncState>> = context.clanDataStore.data.map { p ->
        read(p) to SyncState(p[K.syncData], p[K.syncUpdatedAt], p[K.syncDirty] ?: false, p[K.syncChangedAt] ?: 0L)
    }

    // ------------------------------------------------------------ In-app updates

    val updateCheckedAt: Flow<Long> = context.clanDataStore.data.map { it[K.updateCheckedAt] ?: 0L }
    val updateRelease: Flow<String?> = context.clanDataStore.data.map { it[K.updateRelease] }
    val updateDismissed: Flow<String?> = context.clanDataStore.data.map { it[K.updateDismissed] }

    suspend fun saveUpdateCheck(at: Long, releaseJson: String?) = set { p ->
        p[K.updateCheckedAt] = at
        if (releaseJson == null) p.remove(K.updateRelease) else p[K.updateRelease] = releaseJson
    }

    suspend fun setUpdateDismissed(tag: String?) = set { if (tag == null) it.remove(K.updateDismissed) else it[K.updateDismissed] = tag }

    // ------------------------------------------------------------ Drafts & Templates

    val drafts: Flow<Map<String, String>> = context.clanDataStore.data.map { p ->
        p[K.sessionDrafts]?.let { runCatching { ClanJson.decodeFromString(mapSer, it) }.getOrNull() } ?: emptyMap()
    }

    suspend fun saveDrafts(map: Map<String, String>) = set { p ->
        if (map.isEmpty()) p.remove(K.sessionDrafts) else p[K.sessionDrafts] = ClanJson.encodeToString(mapSer, map)
    }

    val templates: Flow<List<SessionTemplate>> = context.clanDataStore.data.map { p ->
        p[K.sessionTemplates]?.let { runCatching { ClanJson.decodeFromString(templatesSer, it) }.getOrNull() } ?: emptyList()
    }

    suspend fun saveTemplates(list: List<SessionTemplate>) = set { p ->
        if (list.isEmpty()) p.remove(K.sessionTemplates) else p[K.sessionTemplates] = ClanJson.encodeToString(templatesSer, list)
    }
}
