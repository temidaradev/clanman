package dev.clanman.android.data.repo

import android.content.Context
import androidx.datastore.preferences.core.booleanPreferencesKey
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.intPreferencesKey
import androidx.datastore.preferences.core.stringPreferencesKey
import androidx.datastore.preferences.preferencesDataStore
import dev.clanman.android.data.model.ClanJson
import dev.clanman.android.data.model.Host
import dev.clanman.android.data.model.SyncAccount
import dev.clanman.android.data.model.SyncDevice
import dev.clanman.android.ui.theme.ThemeId
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.map
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.builtins.serializer

val Context.clanDataStore by preferencesDataStore(name = "clanman")

/** Spinner glyph sets for the chat working indicator. */
enum class SpinnerStyle(val label: String, val frames: List<String>) {
    Claude("Claude", listOf("·", "✢", "✳", "✶", "✻", "✽").let { up -> up + up.drop(1).dropLast(1).reversed() }),
    Braille("Braille", listOf("⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏")),
    Dots("Dots", listOf("●∙∙", "∙●∙", "∙∙●", "∙●∙")),
}

data class AppSettings(
    val theme: ThemeId = ThemeId.Midnight,
    val spinner: SpinnerStyle = SpinnerStyle.Claude,
    val verbs: List<String> = DEFAULT_VERBS,
    val tips: List<String> = DEFAULT_TIPS,
    val showTips: Boolean = true,
    val showElapsed: Boolean = true,
    val mirrorAgentStatus: Boolean = true,
    val pollSeconds: Int = 4,
) {
    val effectiveVerbs get() = verbs.ifEmpty { DEFAULT_VERBS }

    companion object {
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
        )
    }
}

class SettingsStore(private val context: Context) {
    private object K {
        val theme = stringPreferencesKey("theme")
        val spinner = stringPreferencesKey("spinner")
        val verbs = stringPreferencesKey("verbs")
        val tips = stringPreferencesKey("tips")
        val showTips = booleanPreferencesKey("show_tips")
        val showElapsed = booleanPreferencesKey("show_elapsed")
        val mirror = booleanPreferencesKey("mirror_agent")
        val poll = intPreferencesKey("poll_seconds")
        val hosts = stringPreferencesKey("hosts")
        val currentHost = stringPreferencesKey("current_host")
        val onboarded = booleanPreferencesKey("onboarded")
        val connectServer = stringPreferencesKey("connect_server")
        val connectAccount = stringPreferencesKey("connect_account")
        val connectDevices = stringPreferencesKey("connect_devices")
    }

    private val listSer = ListSerializer(String.serializer())
    private val hostsSer = ListSerializer(Host.serializer())
    private val devicesSer = ListSerializer(SyncDevice.serializer())

    val settings: Flow<AppSettings> = context.clanDataStore.data.map { p ->
        AppSettings(
            theme = p[K.theme]?.let { v -> ThemeId.entries.firstOrNull { it.name == v } } ?: ThemeId.Midnight,
            spinner = p[K.spinner]?.let { v -> SpinnerStyle.entries.firstOrNull { it.name == v } } ?: SpinnerStyle.Claude,
            verbs = p[K.verbs]?.let { decodeList(it) } ?: AppSettings.DEFAULT_VERBS,
            tips = p[K.tips]?.let { decodeList(it) } ?: AppSettings.DEFAULT_TIPS,
            showTips = p[K.showTips] ?: true,
            showElapsed = p[K.showElapsed] ?: true,
            mirrorAgentStatus = p[K.mirror] ?: true,
            pollSeconds = (p[K.poll] ?: 4).coerceIn(1, 30),
        )
    }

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

    private suspend fun set(block: (androidx.datastore.preferences.core.MutablePreferences) -> Unit) {
        context.clanDataStore.edit { block(it) }
    }

    suspend fun setTheme(t: ThemeId) = set { it[K.theme] = t.name }
    suspend fun setSpinner(s: SpinnerStyle) = set { it[K.spinner] = s.name }
    suspend fun setVerbs(v: List<String>) = set { it[K.verbs] = ClanJson.encodeToString(listSer, v) }
    suspend fun setTips(v: List<String>) = set { it[K.tips] = ClanJson.encodeToString(listSer, v) }
    suspend fun setShowTips(b: Boolean) = set { it[K.showTips] = b }
    suspend fun setShowElapsed(b: Boolean) = set { it[K.showElapsed] = b }
    suspend fun setMirror(b: Boolean) = set { it[K.mirror] = b }
    suspend fun setPollSeconds(s: Int) = set { it[K.poll] = s.coerceIn(1, 30) }
    suspend fun setOnboarded(b: Boolean) = set { it[K.onboarded] = b }

    suspend fun resetIndicator() = set { p ->
        p.remove(K.spinner)
        p.remove(K.verbs)
        p.remove(K.tips)
        p.remove(K.showTips)
        p.remove(K.showElapsed)
        p.remove(K.mirror)
    }

    suspend fun saveHosts(hosts: List<Host>) = set { it[K.hosts] = ClanJson.encodeToString(hostsSer, hosts) }
    suspend fun setConnectServer(url: String) = set { it[K.connectServer] = url }
    suspend fun setConnectAccount(a: SyncAccount?) = set {
        if (a == null) it.remove(K.connectAccount) else it[K.connectAccount] = ClanJson.encodeToString(SyncAccount.serializer(), a)
    }
    suspend fun setConnectDevices(d: List<SyncDevice>) = set { it[K.connectDevices] = ClanJson.encodeToString(devicesSer, d) }
    suspend fun setCurrentHost(id: String?) = set { if (id == null) it.remove(K.currentHost) else it[K.currentHost] = id }
}
