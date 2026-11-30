package dev.clanman.android

import dev.clanman.android.data.api.ConnectApi
import dev.clanman.android.data.api.RouteKind
import dev.clanman.android.data.model.ClanJson
import dev.clanman.android.data.model.HarnessInfo
import dev.clanman.android.data.model.ProviderProfile
import dev.clanman.android.data.model.ImportSessionResponse
import dev.clanman.android.data.model.OAuthPollResponse
import dev.clanman.android.data.model.OAuthStartResponse
import dev.clanman.android.data.model.SendPromptRequest
import dev.clanman.android.data.model.SyncDevice
import dev.clanman.android.data.repo.ConnectManager
import dev.clanman.android.ui.components.AttachmentText
import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.time.Instant

class ConnectAndAttachmentsTest {

    @Test
    fun normalizesServerUrls() {
        assertEquals("https://clanman.example.com", ConnectApi.normalizeServer(" https://clanman.example.com/ "))
        assertEquals("http://10.0.0.5:7430", ConnectApi.normalizeServer("http://10.0.0.5:7430"))
        assertEquals("http://10.0.0.5:7430", ConnectApi.normalizeServer("10.0.0.5"))
        assertEquals("http://my-box:7430", ConnectApi.normalizeServer("my-box"))
        assertEquals("http://sync.lan:8080", ConnectApi.normalizeServer("sync.lan:8080"))
        assertEquals("https://sync.example.com", ConnectApi.normalizeServer("sync.example.com"))
        assertNull(ConnectApi.normalizeServer("   "))
    }

    @Test
    fun classifiesEndpoints() {
        assertEquals(RouteKind.Tailscale, ConnectApi.classify("http://mac.tail1234.ts.net:7420"))
        assertEquals(RouteKind.Tailscale, ConnectApi.classify("http://100.101.102.103:7420"))
        assertEquals(RouteKind.Lan, ConnectApi.classify("http://192.168.1.20:7420"))
        assertEquals(RouteKind.Lan, ConnectApi.classify("http://10.0.0.7:7420"))
        assertEquals(RouteKind.Lan, ConnectApi.classify("http://172.20.1.1:7420"))
        assertEquals(RouteKind.Relay, ConnectApi.classify("https://sync.example.com/relay/abc"))
        assertEquals(RouteKind.Direct, ConnectApi.classify("https://mac.example.com"))
        // 100.128.x is outside Tailscale's CGNAT range.
        assertEquals(RouteKind.Direct, ConnectApi.classify("http://100.128.0.1:7420"))
    }

    @Test
    fun candidatesSkipLoopbackAndRebaseRelay() {
        val endpoints = listOf(
            "http://mac.tail.ts.net:7420",
            "http://100.64.0.2:7420",
            "http://192.168.1.20:7420",
            "http://127.0.0.1:7420",
            "http://sync.example.com/relay/host-1",
        )
        val c = ConnectApi.candidates(endpoints, "https://sync.example.com", "host-1")
        assertEquals(
            listOf(
                "http://mac.tail.ts.net:7420",
                "http://100.64.0.2:7420",
                "http://192.168.1.20:7420",
                "https://sync.example.com/relay/host-1",
            ),
            c,
        )
        assertTrue(ConnectApi.isLoopback("http://localhost:7420"))
        assertFalse(ConnectApi.isRelay("http://192.168.1.20:7420"))
    }

    @Test
    fun pickRouteHonoursOrderButProbesInParallel() = runBlocking {
        val candidates = listOf("http://a", "http://192.168.1.2:7420", "https://s/relay/h")
        val started = System.currentTimeMillis()
        val route = ConnectApi.pickRoute(candidates) { ep ->
            when (ep) {
                "http://a" -> { delay(300); false }
                "http://192.168.1.2:7420" -> { delay(200); true }
                else -> true // relay answers first, but LAN is preferred
            }
        }
        assertEquals("http://192.168.1.2:7420", route?.baseUrl)
        assertEquals(RouteKind.Lan, route?.kind)
        assertTrue(System.currentTimeMillis() - started < 700)
        assertNull(ConnectApi.pickRoute(candidates) { false })
    }

    @Test
    fun onlineWithinSixMinutes() {
        val now = Instant.parse("2026-12-01T12:00:00Z")
        assertTrue(ConnectApi.isOnline("2026-12-01T11:55:00Z", now))
        assertFalse(ConnectApi.isOnline("2026-12-01T11:53:00.123456Z", now))
        assertFalse(ConnectApi.isOnline(null, now))
    }

    @Test
    fun rebasesVerificationLinkOntoEnteredServer() {
        assertEquals(
            "https://sync.example.com/oauth/authorize?code=ABCD-1234",
            ConnectManager.rebase("http://sync.example.com/oauth/authorize?code=ABCD-1234", "https://sync.example.com"),
        )
        // A different public URL is kept as is.
        assertEquals(
            "https://public.example.com/oauth/authorize?code=X",
            ConnectManager.rebase("https://public.example.com/oauth/authorize?code=X", "http://10.0.0.5:7430"),
        )
    }

    @Test
    fun parsesSyncServerShapes() {
        val start = ClanJson.decodeFromString<OAuthStartResponse>(
            """{"device_code":"d1","user_code":"ABCD-1234","verification_url":"http://h:7430/oauth/authorize?code=ABCD-1234","expires_at":"2026-12-01T12:10:00.5Z"}""",
        )
        assertEquals("ABCD-1234", start.userCode)
        val poll = ClanJson.decodeFromString<OAuthPollResponse>(
            """{"completed":true,"access_token":"cmsync_x","account":{"id":"acct-me","email":"me","name":"Me","provider":"clanman-sync"}}""",
        )
        assertEquals("cmsync_x", poll.accessToken)
        assertEquals("Me", poll.account?.name)
        val waiting = ClanJson.decodeFromString<OAuthPollResponse>("""{"completed":false,"access_token":null,"account":null}""")
        assertFalse(waiting.completed)
        val devices = ClanJson.decodeFromString<List<SyncDevice>>(
            """[{"host_id":"h1","hostname":"mac","platform":"macos","endpoints":["http://127.0.0.1:7420"],"last_seen":"2026-12-01T11:59:00Z"}]""",
        )
        assertEquals("mac", devices.single().hostname)
    }

    @Test
    fun splitsAttachedSuffix() {
        val (text, files) = AttachmentText.split("look at this\n\nAttached:\n/w/.clanman/attachments/shot.png\n/w/.clanman/attachments/log.txt")
        assertEquals("look at this", text)
        assertEquals(listOf("/w/.clanman/attachments/shot.png", "/w/.clanman/attachments/log.txt"), files)
        assertTrue(AttachmentText.isImage(files[0]))
        assertFalse(AttachmentText.isImage(files[1]))
        assertEquals("shot.png", AttachmentText.fileName(files[0]))

        val (empty, only) = AttachmentText.split("Attached:\nC:\\w\\.clanman\\attachments\\a.png")
        assertEquals("", empty)
        assertEquals(1, only.size)

        // Prose that merely mentions "Attached:" stays text.
        val plain = "Notes\n\nAttached: see the PR"
        assertEquals(plain to emptyList<String>(), AttachmentText.split(plain))
        assertEquals("hi\n\nAttached:\n/a\n/b", AttachmentText.compose("hi", listOf("/a", "/b")))
        assertEquals("Attached:\n/a", AttachmentText.compose("", listOf("/a")))
    }

    @Test
    fun parsesMachineSetup() {
        val h = ClanJson.decodeFromString<List<HarnessInfo>>(
            """[{"kind":"claude","display_name":"Claude Code","binary":"claude","resolved_path":null,"available":true,
               "logged_in":true,"auth_summary":"Max","default_args":[],"extra_env":{}},
               {"kind":{"custom":"aider"},"display_name":"Aider","binary":"aider","available":false,"default_args":[],"extra_env":{}}]""",
        )
        assertEquals("claude", h[0].kind)
        assertTrue(h[0].loggedIn)
        assertEquals("aider", h[1].kind)
        assertFalse(h[1].loggedIn)
        val p = ClanJson.decodeFromString<List<ProviderProfile>>(
            """[{"id":"native","name":"Native Subscription","description":null,"backend":{"kind":"native"},"extra_env":{}}]""",
        )
        assertEquals("native", p.single().id)
    }

    @Test
    fun parsesImportResponse() {
        val r = ClanJson.decodeFromString<ImportSessionResponse>(
            """{"session":{"id":"n1","name":"fix-auth","tmux_session":"cm-n1","workspace_path":"/w","harness":"claude",
               "status":"starting","created_at":"2026-12-01T10:00:00Z","last_activity_at":"2026-12-01T10:00:00Z"},
               "workspace_path":"/w","warnings":["Uncommitted changes were not copied"]}""",
        )
        assertEquals("n1", r.session.id)
        assertEquals(listOf("Uncommitted changes were not copied"), r.warnings)
    }

    @Test
    fun promptRequestOmitsEmptyAttachments() {
        assertEquals("""{"prompt":"hi"}""", ClanJson.encodeToString(SendPromptRequest.serializer(), SendPromptRequest("hi")))
        assertEquals(
            """{"prompt":"","attachments":["/a"]}""",
            ClanJson.encodeToString(SendPromptRequest.serializer(), SendPromptRequest("", listOf("/a"))),
        )
    }
}
