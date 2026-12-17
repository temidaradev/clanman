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
    @SerialName("child_count") val childCount: Long = 0,
    val harness: String? = null,
    val model: String? = null,
)

@Serializable
data class AkortModel(val key: String, val label: String = "")

@Serializable
data class AkortHarness(
    val key: String,
    val label: String = "",
    val adapter: String = "",
    val connected: Boolean = true,
    val models: List<AkortModel> = emptyList(),
)

@Serializable
data class AkortOption(val key: String, val label: String = "")

@Serializable
data class AkortRequest(
    val id: String,
    @SerialName("mission_id") val missionId: String? = null,
    @SerialName("mission_title") val missionTitle: String? = null,
    @SerialName("agent_title") val agentTitle: String? = null,
    val kind: String = "",
    val blocking: Boolean = false,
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
    val defaults: AkortRouteDefaults = AkortRouteDefaults(),
)

@Serializable
data class AkortMissionDetail(val mission: AkortMission, val agents: List<AkortAgent> = emptyList())

@Serializable
data class AkortTranscriptItem(
    val ordinal: Long = 0,
    val kind: String = "",
    val author: String? = null,
    val text: String = "",
    val at: String? = null,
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

@Serializable
data class AkortRouteDefaults(
    @SerialName("coordinator_harness") val coordinatorHarness: String? = null,
    @SerialName("coordinator_model") val coordinatorModel: String? = null,
    @SerialName("agent_harness") val agentHarness: String? = null,
    @SerialName("agent_model") val agentModel: String? = null,
)

@Serializable
data class AkortRouteRequest(val harness: String, val model: String)

@Serializable
data class AkortAccount(
    val id: String,
    val harness: String = "",
    val label: String = "",
    val status: String = "active",
    val health: String? = null,
    @SerialName("active_pins") val activePins: Long = 0,
    @SerialName("reset_at") val resetAt: String? = null,
    @SerialName("slots_used") val slotsUsed: Long? = null,
    @SerialName("slots_total") val slotsTotal: Long? = null,
    @SerialName("measured_at") val measuredAt: String? = null,
)

@Serializable
data class AkortAccountStatusRequest(val status: String, @SerialName("drain_policy") val drainPolicy: String? = null)

@Serializable
data class AkortFallbackEntry(
    val id: String = "",
    val harness: String = "",
    @SerialName("harness_display") val harnessDisplay: String = "",
    val model: String = "",
    val effort: String = "default",
    @SerialName("pool_label") val poolLabel: String = "",
)

@Serializable
data class AkortFallbackPolicy(
    @SerialName("scope_label") val scopeLabel: String = "",
    val revision: Long = 1,
    val entries: List<AkortFallbackEntry> = emptyList(),
    @SerialName("on_macro_quota") val onMacroQuota: Boolean = true,
    @SerialName("on_provider_outage_after_secs") val onProviderOutageAfterSecs: Long? = null,
    @SerialName("on_model_error") val onModelError: Boolean = true,
    @SerialName("on_offline_use_local") val onOfflineUseLocal: Boolean = false,
    @SerialName("failback_policy") val failbackPolicy: String = "new_agents_immediately",
)
