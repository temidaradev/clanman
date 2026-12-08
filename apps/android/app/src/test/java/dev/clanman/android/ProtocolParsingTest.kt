package dev.clanman.android

import dev.clanman.android.data.api.ClanmanApi
import dev.clanman.android.data.model.ChatSnapshot
import dev.clanman.android.data.model.ClanJson
import dev.clanman.android.data.model.CreateSessionRequest
import dev.clanman.android.data.model.GitCommitRequest
import dev.clanman.android.data.model.GitCommitResponse
import dev.clanman.android.data.model.GitDiscardRequest
import dev.clanman.android.data.model.GitPathsRequest
import dev.clanman.android.data.model.ModelCatalog
import dev.clanman.android.data.model.PatchComment
import dev.clanman.android.data.model.Session
import dev.clanman.android.data.model.SessionStatus
import dev.clanman.android.data.model.SessionTemplate
import dev.clanman.android.data.model.UpdateSessionRequest
import dev.clanman.android.data.repo.SessionListReconciler
import dev.clanman.android.ui.components.ChatItem
import dev.clanman.android.ui.components.Markdown
import dev.clanman.android.ui.components.MdBlock
import dev.clanman.android.ui.components.splitActivity
import dev.clanman.android.ui.screens.detail.SessionDetailViewModel
import dev.clanman.android.ui.screens.detail.annotateDiffLines
import dev.clanman.android.ui.screens.sessions.groupProjectsByWorkspace
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** JSON shapes mirror the serde structs in crates/clanman-protocol. */
class ProtocolParsingTest {

    private val sessionsJson = """
        [
          {"id":"a","name":"fix-auth","tmux_session":"cm-a","workspace_path":"/p/app","worktree_path":null,
           "branch":"main","harness":"claude","profile_id":null,"model_override":null,"status":"running",
           "created_at":"2026-11-30T18:26:10.561947Z","last_activity_at":"2026-11-30T18:26:10.561947Z",
           "pinned":true,"archived":false},
          {"id":"b","name":"ask","tmux_session":"cm-b","workspace_path":"/p/app","harness":"codex",
           "status":{"needs_attention":{"reason":"Permission","prompt_snippet":"Run rm?","response_format":"yes_no"}},
           "created_at":"2026-11-30T18:26:10Z","last_activity_at":"2026-11-30T18:26:10Z"},
          {"id":"c","name":"done","tmux_session":"cm-c","workspace_path":"/p/other","harness":{"custom":"aider"},
           "status":{"exited":{"code":2}},"created_at":"2026-11-30T18:26:10Z","last_activity_at":"2026-11-30T18:26:10Z",
           "pinned":false,"archived":true}
        ]
    """.trimIndent()

    @Test
    fun parsesSessionsAndExternallyTaggedStatus() {
        val sessions = ClanJson.decodeFromString<List<Session>>(sessionsJson)
        assertEquals(3, sessions.size)
        assertEquals(SessionStatus.Running, sessions[0].status)
        assertEquals("native", sessions[0].effectiveProfileId)
        val attention = sessions[1].status as SessionStatus.NeedsAttention
        assertEquals("Run rm?", attention.promptSnippet)
        assertTrue(attention.isYesNo)
        assertFalse(sessions[1].pinned)
        assertEquals(SessionStatus.Exited(2), sessions[2].status)
        assertEquals("aider", sessions[2].harness)
        assertEquals("other", sessions[2].project)
    }

    @Test
    fun encodesPatchWithoutAbsentFields() {
        val json = ClanJson.encodeToString(
            UpdateSessionRequest.serializer(),
            UpdateSessionRequest(harness = "codex", profileId = "native", modelOverride = ""),
        )
        assertEquals("""{"model_override":"","profile_id":"native","harness":"codex"}""", json)
        val pin = ClanJson.encodeToString(UpdateSessionRequest.serializer(), UpdateSessionRequest(pinned = true))
        assertEquals("""{"pinned":true}""", pin)
    }

    @Test
    fun encodesCreateRequestWithSessionOptions() {
        val json = ClanJson.encodeToString(
            CreateSessionRequest.serializer(),
            CreateSessionRequest(workspacePath = "/p/app", harness = "claude"),
        )
        assertEquals("""{"workspace_path":"/p/app","harness":"claude","use_worktree":false,"skip_permissions":false}""", json)
    }

    @Test
    fun parsesChatAndGroupsToolRuns() {
        val snap = ClanJson.decodeFromString<ChatSnapshot>(
            """
            {"session_id":"a","turns":[
              {"role":"user","title":null,"content":"hi"},
              {"role":"thinking","content":"hmm"},
              {"role":"tool","title":"Read","content":"a.rs"},
              {"role":"tool","title":"Bash","content":"ls"},
              {"role":"tool","title":"Bash","content":"pwd"},
              {"role":"assistant","content":"done"},
              {"role":"tool","title":"Edit","content":"b.rs"}
            ],"is_working":true,"activity":"Synthesizing… (3s · ↓ 1k tokens)","tip":"⎿ Tip: x"}
            """.trimIndent(),
        )
        val items = ChatItem.build(snap.turns)
        assertEquals(listOf(0, 1, 2, 5, 6), items.map { it.index })
        assertTrue(items[2] is ChatItem.ToolRun)
        assertEquals(3, (items[2] as ChatItem.ToolRun).tools.size)
        assertTrue(items[4] is ChatItem.Turn)
        assertEquals("Synthesizing…" to "(3s · ↓ 1k tokens)", splitActivity(snap.activity))
    }

    @Test
    fun parsesModelCatalogWithNullHarness() {
        val catalog = ClanJson.decodeFromString<ModelCatalog>(
            """{"groups":[{"id":"claude","label":"Claude Code","harness":"claude","profile_id":"native","available":true,"models":["opus"]},
               {"id":"cliproxy","label":"CLIProxyAPI","harness":null,"profile_id":"cliproxy-default","available":false,"models":["gpt-5"]}]}""",
        )
        assertTrue(catalog.groups[0].isNative)
        assertFalse(catalog.groups[1].isNative)
        assertEquals(null, catalog.groups[1].harness)
    }

    @Test
    fun normalizesEndpoints() {
        assertEquals("http://my-mac.tail.ts.net:7420/", ClanmanApi.normalize("my-mac.tail.ts.net"))
        assertEquals("http://100.1.2.3:7420/", ClanmanApi.normalize("100.1.2.3:7420"))
        assertEquals("http://100.1.2.3:8000/", ClanmanApi.normalize("http://100.1.2.3:8000/"))
        assertEquals("ws://h:7420/api/v1/sessions/x/pty?token=t%2Bk", ClanmanApi("h", "t+k").ptyUrl("x"))
        assertEquals("ws://h:7420/api/v1/events?token=t%2Bk", ClanmanApi("h", "t+k").eventsUrl())
    }

    @Test
    fun parsesGitActionRequestsAndCommitResponse() {
        assertEquals(
            """{"paths":["src/main.rs"]}""",
            ClanJson.encodeToString(GitPathsRequest.serializer(), GitPathsRequest(listOf("src/main.rs"))),
        )
        assertEquals(
            """{"path":"src/main.rs"}""",
            ClanJson.encodeToString(GitDiscardRequest.serializer(), GitDiscardRequest("src/main.rs")),
        )
        assertEquals(
            """{"message":"feat: ship"}""",
            ClanJson.encodeToString(GitCommitRequest.serializer(), GitCommitRequest("feat: ship")),
        )
        val res = ClanJson.decodeFromString<GitCommitResponse>("""{"commit_hash":"abc1234","summary":"feat: ship"}""")
        assertEquals("abc1234", res.commitHash)
        assertEquals("feat: ship", res.summary)
    }

    @Test
    fun annotatesUnifiedDiffLineNumbers() {
        val patch = """
            diff --git a/foo.kt b/foo.kt
            --- a/foo.kt
            +++ b/foo.kt
            @@ -10,3 +20,4 @@
             context
            -removed
            +added1
            +added2
             tail
        """.trimIndent()
        val lines = annotateDiffLines(patch)
        assertEquals(listOf(null, null, null, null, 20, null, 21, 22, 23), lines.map { it.lineNumber })
    }

    @Test
    fun formatsPromptWithPatchReviewComments() {
        val comments = listOf(
            PatchComment("1", "src/app.kt", 42, "val x = 1", "Rename to count"),
            PatchComment("2", "src/ui.kt", 7, "", "Use theme token"),
        )
        val formatted = SessionDetailViewModel.formatPromptWithComments("Please apply these.", comments)
        assertTrue(formatted.contains("Review comments on the current diff:"))
        assertTrue(formatted.contains("- `src/app.kt:42`: Rename to count"))
        assertTrue(formatted.contains("  `val x = 1`"))
        assertTrue(formatted.contains("- `src/ui.kt:7`: Use theme token"))
        assertTrue(formatted.endsWith("\n\nPlease apply these."))
        assertEquals("plain", SessionDetailViewModel.formatPromptWithComments("plain", emptyList()))
    }

    @Test
    fun reconcilerRollsBackOnlyFailedSessionWithoutOverwritingConcurrentSuccess() {
        val baseA = Session("a", "alpha", "cm-a", "/p/app", null, "main", "claude", null, null, SessionStatus.Running, "2026-12-07T00:00:00Z", "2026-12-07T00:00:00Z", pinned = false)
        val baseB = Session("b", "beta", "cm-b", "/p/app", null, "main", "codex", null, null, SessionStatus.Running, "2026-12-07T00:00:00Z", "2026-12-07T00:00:00Z", pinned = false)
        // Both sessions were optimistically pinned; B succeeded while A failed.
        val current = listOf(baseA.copy(pinned = true), baseB.copy(pinned = true))
        val afterRollback = SessionListReconciler.rollbackUpdate(current, "a", baseA, isLatestMutation = true)
        assertFalse(afterRollback.first { it.id == "a" }.pinned)
        assertTrue(afterRollback.first { it.id == "b" }.pinned)

        // If a newer mutation superseded A's failed request, rollback must be ignored.
        val ignored = SessionListReconciler.rollbackUpdate(current, "a", baseA, isLatestMutation = false)
        assertTrue(ignored.first { it.id == "a" }.pinned)
    }

    @Test
    fun groupsProjectsByWorkspacePathAndDisambiguatesCollisions() {
        val s1 = Session("1", "s1", "cm-1", "/work/client-a/api", null, "main", "claude", null, null, SessionStatus.Running, "2026-12-07T00:00:00Z", "2026-12-07T00:00:00Z")
        val s2 = Session("2", "s2", "cm-2", "/work/client-b/api", null, "main", "codex", null, null, SessionStatus.Running, "2026-12-07T00:00:00Z", "2026-12-07T00:00:00Z")
        val s3 = Session("3", "s3", "cm-3", "/work/unique", null, "main", "agy", null, null, SessionStatus.Running, "2026-12-07T00:00:00Z", "2026-12-07T00:00:00Z")
        val groups = groupProjectsByWorkspace(listOf(s1, s2, s3))
        assertEquals(3, groups.size)
        val labels = groups.map { it.label }.toSet()
        assertTrue("client-a/api" in labels)
        assertTrue("client-b/api" in labels)
        assertTrue("unique" in labels)
    }

    @Test
    fun roundTripsSessionTemplateJson() {
        val tpl = SessionTemplate("t1", "API · Claude", "/work/api", "claude", "native", "opus", true, false, "Check tests")
        val decoded = ClanJson.decodeFromString<SessionTemplate>(ClanJson.encodeToString(SessionTemplate.serializer(), tpl))
        assertEquals(tpl, decoded)
    }

    @Test
    fun parsesMarkdownBlocks() {
        val blocks = Markdown.parse("# Title\n\nSome **bold** text\n\n- one\n- two\n\n```kotlin\nval x = 1\n```\n")
        assertTrue(blocks[0] is MdBlock.Heading)
        assertTrue(blocks[1] is MdBlock.Paragraph)
        assertEquals(2, (blocks[2] as MdBlock.ListBlock).items.size)
        assertEquals("val x = 1", (blocks[3] as MdBlock.Code).code)
    }
}
