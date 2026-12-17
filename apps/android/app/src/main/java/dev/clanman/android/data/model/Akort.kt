package dev.clanman.android.data.model

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

// Shapes of clanmand's akortd bridge (`/api/v1/akort/*`), see crates/clanman-protocol/src/akort.rs.

@Serializable
data class AkortStatus(
    val enabled: Boolean = false,
    val connected: Boolean = false,
    val managed: Boolean = false,
    @SerialName("running_rev") val runningRev: String? = null,
    @SerialName("upstream_rev") val upstreamRev: String? = null,
    @SerialName("pending_rev") val pendingRev: String? = null,
    @SerialName("building_rev") val buildingRev: String? = null,
    @SerialName("auto_update") val autoUpdate: Boolean = false,
    @SerialName("last_error") val lastError: String? = null,
)

@Serializable
data class AkortProject(
    val id: String,
    val name: String = "",
    @SerialName("workspace_path") val workspacePath: String? = null,
)

@Serializable
data class AkortAgentCounts(
    val running: Long = 0,
    val waiting: Long = 0,
    @SerialName("needs_you") val needsYou: Long = 0,
    val queued: Long = 0,
    val done: Long = 0,
    val failed: Long = 0,
    val stopped: Long = 0,
)

@Serializable
data class AkortMission(
    val id: String,
    @SerialName("project_id") val projectId: String = "",
    @SerialName("root_id") val rootId: String = "",
    val title: String = "",
    val paused: Boolean = false,
    val archived: Boolean = false,
    val counts: AkortAgentCounts = AkortAgentCounts(),
)

@Serializable
data class AkortAgent(
    val id: String,
    @SerialName("parent_id") val parentId: String? = null,
    @SerialName("thread_id") val threadId: String = "",
    val title: String = "",
    val role: String = "",
    val state: String = "",
    val depth: Int = 0,
    val harness: String? = null,
    val model: String? = null,
)

@Serializable
data class AkortModel(val key: String, val label: String = "")

@Serializable
data class AkortHarness(
    val key: String,
    val label: String = "",
    val models: List<AkortModel> = emptyList(),
)

@Serializable
data class AkortOption(val key: String, val label: String = "")

@Serializable
data class AkortRequest(
    val id: String,
    @SerialName("mission_title") val missionTitle: String? = null,
    @SerialName("agent_title") val agentTitle: String? = null,
    val kind: String = "",
    val summary: String = "",
    val options: List<AkortOption> = emptyList(),
)

@Serializable
data class AkortOverview(
    val status: AkortStatus = AkortStatus(),
    val projects: List<AkortProject> = emptyList(),
    val missions: List<AkortMission> = emptyList(),
    val harnesses: List<AkortHarness> = emptyList(),
    val requests: List<AkortRequest> = emptyList(),
)

@Serializable
data class AkortMissionDetail(val mission: AkortMission, val agents: List<AkortAgent> = emptyList())

@Serializable
data class AkortTranscriptItem(
    val ordinal: Long = 0,
    val kind: String = "",
    val author: String? = null,
    val text: String = "",
)

@Serializable
data class AkortTranscript(
    @SerialName("thread_id") val threadId: String = "",
    val items: List<AkortTranscriptItem> = emptyList(),
)

@Serializable
data class AkortReceipt(val accepted: Boolean = false, val phase: String = "", @SerialName("result_id") val resultId: String? = null)

@Serializable
data class AkortCreateProjectRequest(@SerialName("workspace_path") val workspacePath: String)

@Serializable
data class AkortCreateMissionRequest(
    @SerialName("project_id") val projectId: String,
    val goal: String,
    val harness: String? = null,
    val model: String? = null,
    @SerialName("full_access") val fullAccess: Boolean = false,
    @SerialName("isolated_worktrees") val isolatedWorktrees: Boolean = false,
)

@Serializable
data class AkortSpawnRequest(
    @SerialName("parent_id") val parentId: String,
    val role: String,
    val task: String? = null,
    val harness: String? = null,
    val model: String? = null,
)

@Serializable
data class AkortMessageRequest(val text: String)

@Serializable
data class AkortAnswerRequest(
    @SerialName("option_key") val optionKey: String? = null,
    val approval: String? = null,
)
