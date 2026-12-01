package dev.clanman.android

import dev.clanman.android.data.model.ClanJson
import dev.clanman.android.data.model.SettingsCodec
import dev.clanman.android.data.model.SyncedSettings
import dev.clanman.android.data.repo.AppSettings
import dev.clanman.android.data.repo.ShellDock
import dev.clanman.android.data.repo.SpinnerStyle
import dev.clanman.android.data.update.GhRelease
import dev.clanman.android.data.update.Semver
import dev.clanman.android.ui.theme.ThemeId
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.time.Instant

class UpdatesAndSyncTest {

    // ------------------------------------------------------------ Versions

    @Test
    fun comparesVersionsIgnoringLeadingV() {
        assertTrue(Semver.isNewer("v0.1.3", "0.1.2"))
        assertTrue(Semver.isNewer("v0.2.0", "0.1.9"))
        assertTrue(Semver.isNewer("v1.0.0", "0.99.99"))
        assertTrue(Semver.isNewer("0.1.10", "0.1.9"))
        assertFalse(Semver.isNewer("v0.1.3", "0.1.3"))
        assertFalse(Semver.isNewer("v0.1.2", "0.1.3"))
        assertFalse(Semver.isNewer("V0.1.3", "v0.1.3"))
    }

    @Test
    fun preReleasesRankBelowReleases() {
        assertTrue(Semver.isNewer("0.0.0", "0.0.0-dev"))
        assertTrue(Semver.isNewer("v0.1.3", "0.0.0-dev"))
        assertTrue(Semver.isNewer("1.0.0", "1.0.0-rc.1"))
        assertTrue(Semver.isNewer("1.0.0-rc.2", "1.0.0-rc.1"))
        assertTrue(Semver.isNewer("1.0.0-rc.10", "1.0.0-rc.9"))
        assertTrue(Semver.isNewer("1.0.0-beta", "1.0.0-alpha"))
        assertFalse(Semver.isNewer("1.0.0-rc.1", "1.0.0"))
        assertTrue(Semver.isNewer("1.2.3+build.5", "1.2.2"))
    }

    @Test
    fun rejectsNonVersions() {
        assertNull(Semver.parse("latest"))
        assertNull(Semver.parse(""))
        assertFalse(Semver.isNewer("nightly", "0.1.0"))
        assertEquals(Semver(1, 2, 0, emptyList()), Semver.parse("v1.2"))
    }

    @Test
    fun parsesChecksumFiles() {
        val hex = "a".repeat(32) + "0123456789abcdef0123456789ABCDEF"
        assertEquals(hex.lowercase(), Semver.parseChecksum("$hex  Clanman-0.1.3-android.apk\n"))
        assertEquals(hex.lowercase(), Semver.parseChecksum(hex))
        assertNull(Semver.parseChecksum("not a checksum  file.apk"))
        assertNull(Semver.parseChecksum(""))
    }

    @Test
    fun picksTheApkAndItsChecksum() {
        val rel = ClanJson.decodeFromString(
            GhRelease.serializer(),
            """
            {"tag_name":"v0.1.3","body":"## Changes\n- Terminal zoom","assets":[
              {"name":"Clanman-0.1.3-macos.dmg","browser_download_url":"https://x/dmg","size":10},
              {"name":"Clanman-0.1.3-android.apk.sha256","browser_download_url":"https://x/sha","size":90},
              {"name":"Clanman-0.1.3-android.apk","browser_download_url":"https://x/apk","size":12345}
            ]}
            """.trimIndent(),
        )
        assertEquals("0.1.3", rel.version)
        assertEquals("https://x/apk", rel.apk?.url)
        assertEquals(12345L, rel.apk?.size)
        assertEquals("https://x/sha", rel.checksum?.url)
    }

    // ------------------------------------------------------------ Settings sync

    @Test
    fun mapsThemeIds() {
        assertEquals(ThemeId.TokyoNight, ThemeId.fromSyncId("tokyo-night"))
        assertEquals(ThemeId.RosePine, ThemeId.fromSyncId("rose-pine"))
        assertEquals(ThemeId.Midnight, ThemeId.fromSyncId("midnight"))
        assertNull(ThemeId.fromSyncId("solarized"))
        assertEquals(listOf("midnight", "gruvbox", "catppuccin", "tokyo-night", "rose-pine", "nord"), ThemeId.entries.map { it.syncId })
    }

    @Test
    fun decodesTheDocumentedShape() {
        val data = ClanJson.parseToJsonElement(
            """
            {
              "theme": "nord",
              "indicator": {"style": "arc", "verbs": ["Synthesizing", "Pondering"], "tips": ["Tip one"],
                            "show_tips": false, "show_elapsed": false, "mirror_status": false, "tip_interval_secs": 12},
              "chat": {"show_thinking": true, "send_with": "enter", "font_size": 16},
              "terminal": {"font_size": 15, "shell_panel": "right"},
              "new_session": {"harness": "codex", "profile_id": "cliproxy-default", "model": "gpt-5"}
            }
            """.trimIndent(),
        ) as JsonObject
        val s = SettingsCodec.decode(data, AppSettings())
        assertEquals(ThemeId.Nord, s.theme)
        assertEquals(SpinnerStyle.Arc, s.spinner)
        assertEquals(listOf("Synthesizing", "Pondering"), s.verbs)
        assertEquals(listOf("Tip one"), s.tips)
        assertFalse(s.showTips)
        assertFalse(s.showElapsed)
        assertFalse(s.mirrorAgentStatus)
        assertEquals(12, s.tipIntervalSecs)
        assertEquals(16, s.chatFontSize)
        assertEquals(15, s.terminalFontSize)
        assertEquals(ShellDock.Right, s.shellPanel)
        assertEquals("codex", s.newSessionHarness)
        assertEquals("cliproxy-default", s.newSessionProfile)
        assertEquals("gpt-5", s.newSessionModel)
    }

    @Test
    fun missingOrMalformedKeysKeepLocalValues() {
        val local = AppSettings(theme = ThemeId.Gruvbox, terminalFontSize = 18, pollSeconds = 7)
        val data = ClanJson.parseToJsonElement("""{"theme":"unknown-theme","terminal":{"font_size":"big"}}""") as JsonObject
        val s = SettingsCodec.decode(data, local)
        assertEquals(ThemeId.Gruvbox, s.theme)
        assertEquals(18, s.terminalFontSize)
        assertEquals(7, s.pollSeconds) // device-local, never synced
    }

    @Test
    fun encodingPreservesUnknownKeys() {
        val base = ClanJson.parseToJsonElement(
            """{"theme":"midnight","future_key":{"a":1},"chat":{"send_with":"mod_enter","show_thinking":false,"font_size":14}}""",
        ) as JsonObject
        val out = SettingsCodec.encode(AppSettings(theme = ThemeId.Catppuccin, chatFontSize = 17), base)
        assertEquals("catppuccin", out["theme"]?.jsonPrimitive?.content)
        assertEquals(JsonObject(mapOf("a" to JsonPrimitive(1))), out["future_key"])
        val chat = out["chat"]!!.jsonObject
        assertEquals("mod_enter", chat["send_with"]?.jsonPrimitive?.content)
        assertEquals("false", chat["show_thinking"]?.jsonPrimitive?.content)
        assertEquals("17", chat["font_size"]?.jsonPrimitive?.content)
        assertEquals("bottom", out["terminal"]!!.jsonObject["shell_panel"]?.jsonPrimitive?.content)
    }

    @Test
    fun roundTripsEverySyncedField() {
        val s = AppSettings(
            theme = ThemeId.RosePine,
            spinner = SpinnerStyle.Braille,
            verbs = listOf("A", "B"),
            tips = emptyList(),
            showTips = false,
            showElapsed = false,
            mirrorAgentStatus = false,
            tipIntervalSecs = 20,
            chatFontSize = 12,
            terminalFontSize = 9,
            shellPanel = ShellDock.Right,
            newSessionHarness = "agy",
            newSessionProfile = "p1",
            newSessionModel = "m1",
        )
        assertEquals(s.synced(), SettingsCodec.decode(SettingsCodec.encode(s), AppSettings()).synced())
    }

    @Test
    fun parsesTheWireFormat() {
        val s = SyncedSettings.parse("""{"updated_at":"2026-12-01T10:00:00Z","data":{"theme":"nord"}}""")
        assertEquals(Instant.parse("2026-12-01T10:00:00Z"), s.instant)
        assertEquals("nord", s.data["theme"]?.jsonPrimitive?.content)
        val epoch = SyncedSettings.parse("""{"updated_at":"1970-01-01T00:00:00Z","data":{}}""")
        assertEquals(Instant.EPOCH, epoch.instant)
        assertTrue(epoch.data.isEmpty())
        // Nanosecond precision from chrono parses too.
        assertEquals(
            Instant.parse("2026-12-01T10:00:00.123456789Z"),
            SyncedSettings.parse("""{"updated_at":"2026-12-01T10:00:00.123456789Z","data":{}}""").instant,
        )
        val round = SyncedSettings.parse(s.encode())
        assertEquals(s, round)
    }
}
