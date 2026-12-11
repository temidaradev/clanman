package dev.clanman.android.data.model

import kotlinx.serialization.EncodeDefault
import kotlinx.serialization.ExperimentalSerializationApi
import kotlinx.serialization.KSerializer
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.descriptors.PrimitiveKind
import kotlinx.serialization.descriptors.PrimitiveSerialDescriptor
import kotlinx.serialization.descriptors.SerialDescriptor
import kotlinx.serialization.encoding.Decoder
import kotlinx.serialization.encoding.Encoder
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonDecoder
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonEncoder
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put

/** Shared JSON config: snake_case fields come straight from the Rust serde structs. */
val ClanJson = Json {
    ignoreUnknownKeys = true
    explicitNulls = false
    coerceInputValues = true
    isLenient = true
}

// ---------------------------------------------------------------- Harness

/**
 * `HarnessKind` is a serde enum with a `Custom(String)` variant, so it arrives either as a
 * plain string (`"claude"`) or as `{"custom":"name"}`. We flatten both to the name.
 */
object HarnessSerializer : KSerializer<String> {
    private val known = setOf("agy", "claude", "codex", "autolith", "open_code")
    override val descriptor: SerialDescriptor = PrimitiveSerialDescriptor("Harness", PrimitiveKind.STRING)

    override fun deserialize(decoder: Decoder): String {
        val json = decoder as? JsonDecoder ?: return decoder.decodeString()
        return harnessName(json.decodeJsonElement())
    }

    override fun serialize(encoder: Encoder, value: String) {
        val json = encoder as? JsonEncoder ?: return encoder.encodeString(value)
        val normalized = if (value == "opencode") "open_code" else value
        if (normalized in known) json.encodeJsonElement(JsonPrimitive(normalized))
        else json.encodeJsonElement(buildJsonObject { put("custom", normalized) })
    }

    fun harnessName(el: JsonElement): String = when (el) {
        is JsonPrimitive -> el.contentOrNull ?: "custom"
        is JsonObject -> el["custom"]?.jsonPrimitive?.contentOrNull ?: el.keys.firstOrNull() ?: "custom"
        else -> "custom"
    }
}

object Harness {
    fun shortName(h: String): String = when (h) {
        "claude" -> "Claude"
        "codex" -> "Codex"
        "agy" -> "Antigravity"
        "autolith" -> "Autolith"
        "open_code", "opencode" -> "OpenCode"
        else -> h.replaceFirstChar { it.uppercase() }
    }

    fun displayName(h: String): String = when (h) {
        "claude" -> "Claude Code"
        "codex" -> "OpenAI Codex"
        "agy" -> "Antigravity (agy)"
        else -> shortName(h)
    }
}

// ---------------------------------------------------------------- Sessions

/** Externally tagged serde enum: `"running"` or `{"needs_attention":{…}}` / `{"exited":{"code":0}}`. */
@Serializable
data class ChatInput(
    val id: String,
    val choices: List<ChatInputChoice>,
    @SerialName("accepts_text") val acceptsText: Boolean,
    val secret: Boolean = false,
)

@Serializable
data class ChatInputChoice(val id: String, val label: String)

@Serializable
data class ChatInputResponse(@SerialName("input_id") val inputId: String, val answer: String)

@Serializable(with = SessionStatusSerializer::class)
sealed interface SessionStatus {
    data object Starting : SessionStatus
    data object Running : SessionStatus
    data object Idle : SessionStatus
    data class NeedsAttention(
        val reason: String,
        val promptSnippet: String,
        val responseFormat: String?,
        val input: ChatInput? = null,
    ) : SessionStatus {
        val isYesNo get() = responseFormat == "yes_no"
    }
    data class Exited(val code: Int) : SessionStatus
    data class Unknown(val raw: String) : SessionStatus
}

object SessionStatusSerializer : KSerializer<SessionStatus> {
    override val descriptor: SerialDescriptor = PrimitiveSerialDescriptor("SessionStatus", PrimitiveKind.STRING)

    override fun deserialize(decoder: Decoder): SessionStatus {
        val json = decoder as JsonDecoder
        val el = json.decodeJsonElement()
        return when (el) {
            is JsonPrimitive -> when (val s = el.contentOrNull) {
                "starting" -> SessionStatus.Starting
                "running" -> SessionStatus.Running
                "idle" -> SessionStatus.Idle
                else -> SessionStatus.Unknown(s ?: "")
            }
            is JsonObject -> {
                val (tag, body) = el.entries.firstOrNull() ?: return SessionStatus.Unknown("")
                val obj = body as? JsonObject
                when (tag) {
                    "needs_attention" -> SessionStatus.NeedsAttention(
                        reason = obj?.get("reason").str() ?: "",
                        promptSnippet = obj?.get("prompt_snippet").str() ?: "",
                        responseFormat = obj?.get("response_format").str(),
                        input = obj?.get("input")?.let {
                            runCatching { json.json.decodeFromJsonElement(ChatInput.serializer(), it) }.getOrNull()
                        },
                    )
                    "exited" -> SessionStatus.Exited((obj?.get("code") as? JsonPrimitive)?.intOrNull ?: 0)
                    else -> SessionStatus.Unknown(tag)
                }
            }
            else -> SessionStatus.Unknown("")
        }
    }

    override fun serialize(encoder: Encoder, value: SessionStatus) {
        val json = encoder as JsonEncoder
        val el: JsonElement = when (value) {
            SessionStatus.Starting -> JsonPrimitive("starting")
            SessionStatus.Running -> JsonPrimitive("running")
            SessionStatus.Idle -> JsonPrimitive("idle")
            is SessionStatus.NeedsAttention -> buildJsonObject {
                put("needs_attention", buildJsonObject {
                    put("reason", value.reason)
                    put("prompt_snippet", value.promptSnippet)
                    value.responseFormat?.let { put("response_format", it) }
                    value.input?.let { put("input", json.json.encodeToJsonElement(ChatInput.serializer(), it)) }
                })
            }
            is SessionStatus.Exited -> buildJsonObject { put("exited", buildJsonObject { put("code", value.code) }) }
            is SessionStatus.Unknown -> JsonPrimitive(value.raw)
        }
        json.encodeJsonElement(el)
    }

    private fun JsonElement?.str(): String? = when (this) {
        null, JsonNull -> null
        is JsonPrimitive -> contentOrNull
        else -> toString()
    }
}

@Serializable
data class Session(
    val id: String,
    val name: String,
    @SerialName("tmux_session") val tmuxSession: String = "",
    @SerialName("workspace_path") val workspacePath: String = "",
    @SerialName("worktree_path") val worktreePath: String? = null,
    val branch: String? = null,
    @Serializable(with = HarnessSerializer::class) val harness: String = "claude",
    @SerialName("profile_id") val profileId: String? = null,
    @SerialName("model_override") val modelOverride: String? = null,
    val status: SessionStatus = SessionStatus.Idle,
    @SerialName("created_at") val createdAt: String = "",
    @SerialName("last_activity_at") val lastActivityAt: String = "",
    val pinned: Boolean = false,
    val archived: Boolean = false,
) {
    val effectiveProfileId get() = profileId ?: "native"
    val needsAttention get() = status as? SessionStatus.NeedsAttention
    /** Last path component of the workspace: the sidebar's project group. */
    val project: String get() = workspacePath.trimEnd('/').substringAfterLast('/').ifEmpty { workspacePath }
}

@OptIn(ExperimentalSerializationApi::class)
@Serializable
data class CreateSessionRequest(
    val name: String? = null,
    @SerialName("workspace_path") val workspacePath: String,
    @Serializable(with = HarnessSerializer::class) val harness: String,
    @SerialName("profile_id") val profileId: String? = null,
    @SerialName("model_override") val modelOverride: String? = null,
    @EncodeDefault @SerialName("use_worktree") val useWorktree: Boolean = false,
    @SerialName("worktree_branch") val worktreeBranch: String? = null,
    @EncodeDefault @SerialName("skip_permissions") val skipPermissions: Boolean = false,
    @SerialName("initial_prompt") val initialPrompt: String? = null,
)

/** PATCH body; absent fields are left unchanged (explicitNulls = false drops nulls). */
@Serializable
data class UpdateSessionRequest(
    @SerialName("model_override") val modelOverride: String? = null,
    @SerialName("profile_id") val profileId: String? = null,
    @Serializable(with = HarnessSerializer::class) val harness: String? = null,
    val name: String? = null,
    val pinned: Boolean? = null,
    val archived: Boolean? = null,
)

@OptIn(ExperimentalSerializationApi::class)
@Serializable
data class SendKeysRequest(val keys: String, @EncodeDefault val enter: Boolean = true)

@Serializable
data class SendPromptRequest(
    val prompt: String,
    /** Paths returned by `POST /sessions/{id}/attachments`; omitted when empty. */
    val attachments: List<String> = emptyList(),
)

/** A file uploaded for a session (`POST /api/v1/sessions/{id}/attachments`). */
@Serializable
data class AttachmentInfo(
    val name: String = "",
    /** Absolute path on the session's machine (inside `.clanman/attachments/`). */
    val path: String = "",
    val size: Long = 0,
    val mime: String? = null,
    @SerialName("is_image") val isImage: Boolean = false,
)

// ---------------------------------------------------------------- Chat

@Serializable
data class ChatTurn(
    val role: String,
    val title: String? = null,
    val content: String = "",
)

@Serializable
data class ChatSnapshot(
    @SerialName("session_id") val sessionId: String = "",
    val turns: List<ChatTurn> = emptyList(),
    @SerialName("is_working") val isWorking: Boolean = false,
    val activity: String? = null,
    val tip: String? = null,
)

@Serializable
data class SubagentInfo(
    val id: String,
    @SerialName("agent_type") val agentType: String = "",
    val description: String = "",
    val model: String? = null,
    val status: String = "done",
    @SerialName("started_at") val startedAt: String? = null,
    @SerialName("updated_at") val updatedAt: String? = null,
    @SerialName("turns_count") val turnsCount: Int = 0,
    @SerialName("tool_calls") val toolCalls: Int = 0,
    @SerialName("last_text") val lastText: String? = null,
) {
    val isRunning get() = status == "running"
}

// ---------------------------------------------------------------- Models

@Serializable
data class ModelGroup(
    val id: String,
    val label: String,
    @Serializable(with = HarnessSerializer::class) val harness: String? = null,
    @SerialName("profile_id") val profileId: String = "native",
    val available: Boolean = false,
    val note: String? = null,
    val models: List<String> = emptyList(),
) {
    val isNative get() = harness != null && profileId == "native"
}

@Serializable
data class ModelCatalog(val groups: List<ModelGroup> = emptyList())

// ---------------------------------------------------------------- Git

@Serializable
data class GitFileChange(
    val path: String,
    val status: String = "M",
    val insertions: Int = 0,
    val deletions: Int = 0,
    val staged: Boolean = false,
    val untracked: Boolean = false,
)

@Serializable
data class GitDiffSummary(
    @SerialName("is_git_repo") val isGitRepo: Boolean = false,
    val branch: String? = null,
    val ahead: Int = 0,
    val behind: Int = 0,
    val files: List<GitFileChange> = emptyList(),
    @SerialName("unified_diff") val unifiedDiff: String = "",
)

@Serializable
data class GitFilePatch(val path: String, val patch: String = "")

@Serializable
data class GitPathsRequest(val paths: List<String> = emptyList())

@Serializable
data class GitDiscardRequest(val path: String)

@Serializable
data class GitCommitRequest(val message: String)

@Serializable
data class GitCommitResponse(
    @SerialName("commit_hash") val commitHash: String = "",
    val summary: String = "",
)

/** Inline review comment attached to a specific diff line and sent with the next prompt. */
data class PatchComment(
    val id: String,
    val file: String,
    val line: Int,
    val snippet: String,
    val text: String,
)

// ---------------------------------------------------------------- Usage

@Serializable
data class UsageLimitWindow(
    val label: String = "",
    @SerialName("used_percent") val usedPercent: Double = 0.0,
    @SerialName("resets_in") val resetsIn: String? = null,
)

@Serializable
data class ProviderUsage(
    val provider: String,
    val label: String = "",
    @SerialName("sessions_count") val sessionsCount: Long = 0,
    @SerialName("turns_count") val turnsCount: Long = 0,
    @SerialName("input_tokens") val inputTokens: Long = 0,
    @SerialName("output_tokens") val outputTokens: Long = 0,
    @SerialName("cost_usd") val costUsd: Double = 0.0,
    @SerialName("used_percent") val usedPercent: Double? = null,
    @SerialName("resets_in") val resetsIn: String? = null,
    val plan: String? = null,
    val limits: List<UsageLimitWindow> = emptyList(),
    @SerialName("limit_note") val limitNote: String = "",
) {
    val hasActivity get() = sessionsCount > 0 || inputTokens + outputTokens > 0 || usedPercent != null || limits.isNotEmpty()
}

@Serializable
data class UsageOverview(
    val providers: List<ProviderUsage> = emptyList(),
    @SerialName("total_input_tokens") val totalInputTokens: Long = 0,
    @SerialName("total_output_tokens") val totalOutputTokens: Long = 0,
    @SerialName("total_cost_usd") val totalCostUsd: Double = 0.0,
    @SerialName("generated_at") val generatedAt: String? = null,
)

// ---------------------------------------------------------------- Remote

@Serializable
data class RemoteHost(
    @SerialName("host_id") val hostId: String = "",
    val hostname: String = "",
    val platform: String = "",
    val endpoints: List<String> = emptyList(),
    val online: Boolean = false,
    @SerialName("is_self") val isSelf: Boolean = false,
    val via: String = "",
)

@Serializable
data class RemoteHostsResponse(
    @SerialName("access_token") val accessToken: String? = null,
    val hosts: List<RemoteHost> = emptyList(),
    @SerialName("tailscale_running") val tailscaleRunning: Boolean = false,
    @SerialName("tailscale_login") val tailscaleLogin: String? = null,
)

/** `GET /api/v1/harnesses`: an agent CLI on that machine and whether it's installed / logged in. */
@Serializable
data class HarnessInfo(
    @Serializable(with = HarnessSerializer::class) val kind: String,
    @SerialName("display_name") val displayName: String = "",
    val available: Boolean = false,
    @SerialName("logged_in") val loggedIn: Boolean = false,
    @SerialName("auth_summary") val authSummary: String? = null,
)

/** `GET /api/v1/profiles` (only the fields the form needs). */
@Serializable
data class ProviderProfile(
    val id: String,
    val name: String = "",
    val description: String? = null,
)

/** `POST /api/v1/sessions/import` result: the continued session and anything to look at. */
@Serializable
data class ImportSessionResponse(
    val session: Session,
    @SerialName("workspace_path") val workspacePath: String = "",
    val warnings: List<String> = emptyList(),
)

// ---------------------------------------------------------------- Clanman Connect (sync server)

@Serializable
data class SyncAccount(
    val id: String = "",
    val email: String = "",
    val name: String = "",
    val provider: String = "",
)

/** One machine registered on the account (`GET /api/v1/devices`). */
@Serializable
data class SyncDevice(
    @SerialName("host_id") val hostId: String = "",
    val hostname: String = "",
    val platform: String = "",
    val endpoints: List<String> = emptyList(),
    @SerialName("last_seen") val lastSeen: String? = null,
)

@Serializable
data class OAuthStartRequest(val hostname: String)

@Serializable
data class OAuthStartResponse(
    @SerialName("device_code") val deviceCode: String,
    @SerialName("user_code") val userCode: String,
    @SerialName("verification_url") val verificationUrl: String,
    @SerialName("expires_at") val expiresAt: String? = null,
)

@Serializable
data class OAuthPollRequest(@SerialName("device_code") val deviceCode: String)

@Serializable
data class OAuthPollResponse(
    val completed: Boolean = false,
    @SerialName("access_token") val accessToken: String? = null,
    val account: SyncAccount? = null,
)

// ---------------------------------------------------------------- Hosts (local)

/**
 * A daemon the phone knows about. The token lives in Keystore-encrypted storage, not here.
 * [connectId] is set for machines that come from a Clanman Connect account (never persisted
 * in the manual host list); their [baseUrl] is the route currently in use.
 */
@Serializable
data class Host(
    val id: String,
    val name: String,
    val baseUrl: String,
    val connectId: String? = null,
)

/** Local reusable session launch template (never stores credentials). */
@Serializable
data class SessionTemplate(
    val id: String,
    val name: String,
    val workspacePath: String,
    val harness: String,
    val profileId: String = "native",
    val modelOverride: String = "",
    val useWorktree: Boolean = false,
    val skipPermissions: Boolean = false,
    val initialPrompt: String = "",
)

// ---------------------------------------------------------------- Outputs

/**
 * A file the agent produced for the user (`GET /api/v1/sessions/{id}/outputs`): a package it built,
 * an image, a document, or anything shared with `clanman share`. `kind` is one of
 * `package`, `executable`, `archive`, `image`, `document`, `media`, `other`;
 * `source` is `shared`, `workspace` or `chat`.
 */
@Serializable
data class SessionOutput(
    val name: String = "",
    /** Absolute path on the session's machine; pass it back to download. */
    val path: String = "",
    @SerialName("rel_path") val relPath: String? = null,
    val size: Long = 0,
    val modified: String? = null,
    val kind: String = "other",
    val source: String = "workspace",
) {
    val isApk: Boolean get() = name.lowercase().endsWith(".apk")
}
