package dev.clanman.android.data.model

import dev.clanman.android.data.repo.AppSettings
import dev.clanman.android.data.repo.ShellDock
import dev.clanman.android.data.repo.SpinnerStyle
import dev.clanman.android.ui.theme.ThemeId
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.doubleOrNull
import kotlinx.serialization.json.put
import java.time.Instant
import java.time.OffsetDateTime
import kotlin.math.roundToInt

/**
 * The account's synced settings (`docs/settings-sync.md`): `{ "updated_at", "data" }`.
 * [data] is kept whole, so keys this app doesn't know survive a round trip.
 */
data class SyncedSettings(val updatedAt: String, val data: JsonObject) {

    val instant: Instant get() = parseTime(updatedAt) ?: Instant.EPOCH

    fun encode(): String = buildJsonObject {
        put("updated_at", updatedAt)
        put("data", data)
    }.toString()

    companion object {
        fun parse(body: String): SyncedSettings {
            val obj = ClanJson.parseToJsonElement(body) as? JsonObject ?: throw IllegalArgumentException("settings: not an object")
            val at = (obj["updated_at"] as? JsonPrimitive)?.contentOrNull.orEmpty()
            val data = obj["data"] as? JsonObject ?: JsonObject(emptyMap())
            return SyncedSettings(at, data)
        }

        fun parseTime(raw: String?): Instant? {
            if (raw.isNullOrBlank()) return null
            return runCatching { OffsetDateTime.parse(raw).toInstant() }.getOrNull()
                ?: runCatching { Instant.parse(raw) }.getOrNull()
        }
    }
}

/**
 * Maps [AppSettings] to and from the synced `data` object. Encoding merges into the last
 * object received, so unknown keys (top-level or nested, e.g. `chat.send_with`) are kept.
 */
object SettingsCodec {

    fun encode(s: AppSettings, base: JsonObject = JsonObject(emptyMap())): JsonObject {
        val out = base.toMutableMap()
        out["theme"] = JsonPrimitive(s.theme.syncId)
        out["indicator"] = merge(base["indicator"]) {
            put("style", JsonPrimitive(s.spinner.syncId))
            put("verbs", JsonArray(s.verbs.map(::JsonPrimitive)))
            put("tips", JsonArray(s.tips.map(::JsonPrimitive)))
            put("show_tips", JsonPrimitive(s.showTips))
            put("show_elapsed", JsonPrimitive(s.showElapsed))
            put("mirror_status", JsonPrimitive(s.mirrorAgentStatus))
            put("tip_interval_secs", JsonPrimitive(s.tipIntervalSecs))
        }
        out["chat"] = merge(base["chat"]) { put("font_size", JsonPrimitive(s.chatFontSize)) }
        out["terminal"] = merge(base["terminal"]) {
            put("font_size", JsonPrimitive(s.terminalFontSize))
            put("shell_panel", JsonPrimitive(s.shellPanel.syncId))
        }
        out["new_session"] = merge(base["new_session"]) {
            put("harness", JsonPrimitive(s.newSessionHarness))
            put("profile_id", JsonPrimitive(s.newSessionProfile))
            put("model", JsonPrimitive(s.newSessionModel))
        }
        return JsonObject(out)
    }

    /** Applies the keys present in [data] on top of [base]; missing or malformed keys keep [base]'s value. */
    fun decode(data: JsonObject, base: AppSettings): AppSettings {
        val ind = data["indicator"] as? JsonObject
        val chat = data["chat"] as? JsonObject
        val term = data["terminal"] as? JsonObject
        val ns = data["new_session"] as? JsonObject
        return base.copy(
            theme = ThemeId.fromSyncId(data.str("theme")) ?: base.theme,
            spinner = SpinnerStyle.fromSyncId(ind?.str("style")) ?: base.spinner,
            verbs = ind?.strings("verbs") ?: base.verbs,
            tips = ind?.strings("tips") ?: base.tips,
            showTips = ind?.bool("show_tips") ?: base.showTips,
            showElapsed = ind?.bool("show_elapsed") ?: base.showElapsed,
            mirrorAgentStatus = ind?.bool("mirror_status") ?: base.mirrorAgentStatus,
            tipIntervalSecs = ind?.int("tip_interval_secs")?.coerceIn(AppSettings.TIP_INTERVAL_RANGE) ?: base.tipIntervalSecs,
            chatFontSize = chat?.int("font_size")?.coerceIn(AppSettings.CHAT_FONT_RANGE) ?: base.chatFontSize,
            terminalFontSize = term?.int("font_size")?.coerceIn(AppSettings.TERMINAL_FONT_RANGE) ?: base.terminalFontSize,
            shellPanel = ShellDock.fromSyncId(term?.str("shell_panel")) ?: base.shellPanel,
            newSessionHarness = ns?.str("harness")?.takeIf { it.isNotBlank() } ?: base.newSessionHarness,
            newSessionProfile = ns?.str("profile_id")?.takeIf { it.isNotBlank() } ?: base.newSessionProfile,
            newSessionModel = ns?.str("model") ?: base.newSessionModel,
        )
    }

    private fun merge(existing: JsonElement?, block: MutableMap<String, JsonElement>.() -> Unit): JsonObject {
        val m = (existing as? JsonObject)?.toMutableMap() ?: mutableMapOf()
        m.block()
        return JsonObject(m)
    }

    private fun JsonObject.str(key: String): String? = (this[key] as? JsonPrimitive)?.takeIf { it.isString }?.content
    private fun JsonObject.bool(key: String): Boolean? = (this[key] as? JsonPrimitive)?.booleanOrNull
    private fun JsonObject.int(key: String): Int? = (this[key] as? JsonPrimitive)?.takeIf { !it.isString }?.doubleOrNull?.roundToInt()
    private fun JsonObject.strings(key: String): List<String>? {
        val arr = this[key] as? JsonArray ?: return null
        return arr.mapNotNull { (it as? JsonPrimitive)?.takeIf { p -> p.isString }?.content?.trim()?.takeIf { s -> s.isNotEmpty() } }
    }
}
