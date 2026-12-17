package dev.clanman.android.data.api

import dev.clanman.android.data.model.AttachmentInfo
import dev.clanman.android.data.model.ChatSnapshot
import dev.clanman.android.data.model.ClanJson
import dev.clanman.android.data.model.CreateSessionRequest
import dev.clanman.android.data.model.GitCommitRequest
import dev.clanman.android.data.model.GitCommitResponse
import dev.clanman.android.data.model.GitDiffSummary
import dev.clanman.android.data.model.GitDiscardRequest
import dev.clanman.android.data.model.GitFilePatch
import dev.clanman.android.data.model.GitPathsRequest
import dev.clanman.android.data.model.HarnessInfo
import dev.clanman.android.data.model.ImportSessionResponse
import dev.clanman.android.data.model.ProviderProfile
import dev.clanman.android.data.model.ModelCatalog
import dev.clanman.android.data.model.RemoteHostsResponse
import dev.clanman.android.data.model.SendKeysRequest
import dev.clanman.android.data.model.SendPromptRequest
import dev.clanman.android.data.model.Session
import dev.clanman.android.data.model.SessionOutput
import dev.clanman.android.data.model.SubagentInfo
import dev.clanman.android.data.model.UpdateSessionRequest
import dev.clanman.android.data.model.UsageOverview
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import kotlinx.serialization.builtins.serializer
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonPrimitive
import okhttp3.Call
import okhttp3.Callback
import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response
import java.io.IOException
import java.util.concurrent.TimeUnit
import kotlin.coroutines.resumeWithException

/** An HTTP error from the daemon; [message] is its `{"error": …}` text when present. */
class ApiException(val code: Int, message: String) : IOException(message)

/**
 * One daemon's REST API. Cheap to create; all instances share [Http.client].
 * With [exact], [baseUrl] is used as given (no default port), e.g. `https://sync/relay/<id>`.
 */
class ClanmanApi(val baseUrl: String, val token: String?, exact: Boolean = false) {

    private val base: HttpUrl = (if (exact) baseUrl.trim().trimEnd('/') + "/" else normalize(baseUrl)).toHttpUrlOrNull()
        ?: throw IllegalArgumentException("Invalid endpoint: $baseUrl")

    // ---- Health / discovery

    suspend fun health(): Boolean {
        val body = request("GET", "api/v1/health", auth = false)
        return runCatching { ClanJson.parseToJsonElement(body) as JsonObject }
            .getOrNull()?.get("ok")?.jsonPrimitive?.contentOrNull == "true"
    }

    suspend fun remoteHosts(): RemoteHostsResponse = get("api/v1/remote/hosts")

    // ---- Sessions

    suspend fun sessions(): List<Session> = get("api/v1/sessions")

    suspend fun createSession(req: CreateSessionRequest): Session =
        decode(request("POST", "api/v1/sessions", ClanJson.encodeToString(CreateSessionRequest.serializer(), req)))

    suspend fun updateSession(id: String, req: UpdateSessionRequest): Session =
        decode(request("PATCH", "api/v1/sessions/$id", ClanJson.encodeToString(UpdateSessionRequest.serializer(), req)))

    suspend fun deleteSession(id: String) {
        request("DELETE", "api/v1/sessions/$id")
    }

    suspend fun respondToInput(id: String, inputId: String, answer: String) {
        val reply = dev.clanman.android.data.model.ChatInputResponse(inputId, answer)
        request("POST", "api/v1/sessions/$id/input", ClanJson.encodeToString(
            dev.clanman.android.data.model.ChatInputResponse.serializer(), reply,
        ))
    }

    suspend fun sendKeys(id: String, keys: String, enter: Boolean = true) {
        request("POST", "api/v1/sessions/$id/keys", ClanJson.encodeToString(SendKeysRequest.serializer(), SendKeysRequest(keys, enter)))
    }

    suspend fun sendPrompt(id: String, prompt: String, attachments: List<String> = emptyList()) {
        request(
            "POST", "api/v1/sessions/$id/prompt",
            ClanJson.encodeToString(SendPromptRequest.serializer(), SendPromptRequest(prompt, attachments)),
        )
    }

    suspend fun cancelTurn(id: String) {
        request("POST", "api/v1/sessions/$id/cancel")
    }

    suspend fun restartSession(id: String): Session =
        decode(request("POST", "api/v1/sessions/$id/restart"))

    /** `GET /sessions/{id}/export`: the SessionExport JSON, kept raw (it can be several MB). */
    suspend fun exportSession(id: String): String =
        request("GET", "api/v1/sessions/$id/export", client = Http.uploadClient)

    /** Continues an exported session here (`POST /sessions/import`); the export is embedded verbatim. */
    suspend fun importSession(exportJson: String, targetWorkspace: String? = null): ImportSessionResponse {
        val target = targetWorkspace?.let { ClanJson.encodeToString(String.serializer(), it) } ?: "null"
        return decode(
            request("POST", "api/v1/sessions/import", "{\"export\":$exportJson,\"target_workspace\":$target}", client = Http.uploadClient),
        )
    }

    /** Uploads one file (raw bytes, max 25 MB; 413 when larger). The body should carry its Content-Type. */
    suspend fun uploadAttachment(id: String, name: String, body: RequestBody): AttachmentInfo = decode(
        request(
            "POST", "api/v1/sessions/$id/attachments",
            query = listOf("name" to name), body = body, client = Http.uploadClient,
        ),
    )

    // ---- Chat / agents

    suspend fun chat(id: String): ChatSnapshot = get("api/v1/sessions/$id/chat")
    suspend fun subagents(id: String): List<SubagentInfo> = get("api/v1/sessions/$id/subagents")

    /** Files the agent produced (packages, images, documents, shared files). */
    suspend fun outputs(id: String): List<SessionOutput> = get("api/v1/sessions/$id/outputs")

    /** Streams one of [outputs] into [dest], reporting (bytesSoFar, total or -1). */
    suspend fun downloadOutput(id: String, path: String, dest: java.io.File, onProgress: (Long, Long) -> Unit = { _, _ -> }) =
        withContext(Dispatchers.IO) {
            val url = base.newBuilder().addPathSegments("api/v1/sessions/$id/outputs/download")
                .addQueryParameter("path", path).build()
            val req = Request.Builder().url(url).apply {
                token?.takeIf { it.isNotBlank() }?.let { header("Authorization", "Bearer $it") }
            }.build()
            Http.downloadClient.newCall(req).await().use { resp ->
                if (!resp.isSuccessful) throw ApiException(resp.code, errorText(resp.code, resp.body.string()))
                val total = resp.body.contentLength()
                val tmp = java.io.File(dest.parentFile, dest.name + ".part")
                var done = 0L
                var last = 0L
                resp.body.byteStream().use { input ->
                    tmp.outputStream().use { out ->
                        val buf = ByteArray(64 * 1024)
                        while (true) {
                            val n = input.read(buf)
                            if (n < 0) break
                            out.write(buf, 0, n)
                            done += n
                            if (done - last >= 256 * 1024) { last = done; onProgress(done, total) }
                        }
                    }
                }
                if (!tmp.renameTo(dest)) { tmp.copyTo(dest, overwrite = true); tmp.delete() }
                onProgress(done, total)
            }
        }
    suspend fun subagentChat(id: String, agentId: String): ChatSnapshot =
        get("api/v1/sessions/$id/subagents/${urlSegment(agentId)}")

    // ---- Models / diff / usage

    // ---- Akort (akortd orchestration, proxied by clanmand)

    suspend fun akortOverview(): dev.clanman.android.data.model.AkortOverview = get("api/v1/akort/overview")

    suspend fun akortMission(id: String): dev.clanman.android.data.model.AkortMissionDetail =
        get("api/v1/akort/missions/${urlSegment(id)}")

    suspend fun akortTranscript(threadId: String): dev.clanman.android.data.model.AkortTranscript =
        get("api/v1/akort/threads/${urlSegment(threadId)}/transcript")

    suspend fun akortCheckUpdate() {
        request("POST", "api/v1/akort/update")
    }

    suspend fun akortCreateProject(req: dev.clanman.android.data.model.AkortCreateProjectRequest): dev.clanman.android.data.model.AkortReceipt =
        decode(request("POST", "api/v1/akort/projects", ClanJson.encodeToString(dev.clanman.android.data.model.AkortCreateProjectRequest.serializer(), req)))

    suspend fun akortCreateMission(req: dev.clanman.android.data.model.AkortCreateMissionRequest): dev.clanman.android.data.model.AkortReceipt =
        decode(request("POST", "api/v1/akort/missions", ClanJson.encodeToString(dev.clanman.android.data.model.AkortCreateMissionRequest.serializer(), req)))

    /** [action] = `stop` | `pause` | `resume`. */
    suspend fun akortMissionAction(id: String, action: String): dev.clanman.android.data.model.AkortReceipt =
        decode(request("POST", "api/v1/akort/missions/${urlSegment(id)}/$action"))

    suspend fun akortSpawn(req: dev.clanman.android.data.model.AkortSpawnRequest): dev.clanman.android.data.model.AkortReceipt =
        decode(request("POST", "api/v1/akort/agents/spawn", ClanJson.encodeToString(dev.clanman.android.data.model.AkortSpawnRequest.serializer(), req)))

    /** [action] = `stop` | `resume`. */
    suspend fun akortAgentAction(id: String, action: String): dev.clanman.android.data.model.AkortReceipt =
        decode(request("POST", "api/v1/akort/agents/${urlSegment(id)}/$action"))

    suspend fun akortMessage(threadId: String, text: String): dev.clanman.android.data.model.AkortReceipt =
        decode(request("POST", "api/v1/akort/threads/${urlSegment(threadId)}/messages", ClanJson.encodeToString(dev.clanman.android.data.model.AkortMessageRequest.serializer(), dev.clanman.android.data.model.AkortMessageRequest(text))))

    suspend fun akortAnswer(requestId: String, req: dev.clanman.android.data.model.AkortAnswerRequest): dev.clanman.android.data.model.AkortReceipt =
        decode(request("POST", "api/v1/akort/requests/${urlSegment(requestId)}/answer", ClanJson.encodeToString(dev.clanman.android.data.model.AkortAnswerRequest.serializer(), req)))

    suspend fun akortRevive(id: String): dev.clanman.android.data.model.AkortReceipt =
        decode(request("POST", "api/v1/akort/agents/${urlSegment(id)}/revive"))

    suspend fun akortSetRoute(id: String, req: dev.clanman.android.data.model.AkortRouteRequest): dev.clanman.android.data.model.AkortReceipt =
        decode(request("POST", "api/v1/akort/agents/${urlSegment(id)}/route", ClanJson.encodeToString(dev.clanman.android.data.model.AkortRouteRequest.serializer(), req)))

    suspend fun akortStart(): dev.clanman.android.data.model.AkortStatus =
        decode(request("POST", "api/v1/akort/start"))

    suspend fun akortDefaults(): dev.clanman.android.data.model.AkortRouteDefaults =
        get("api/v1/akort/defaults")

    suspend fun akortSetDefaults(req: dev.clanman.android.data.model.AkortRouteDefaults): dev.clanman.android.data.model.AkortRouteDefaults =
        decode(request("POST", "api/v1/akort/defaults", ClanJson.encodeToString(dev.clanman.android.data.model.AkortRouteDefaults.serializer(), req)))

    suspend fun akortAccounts(): List<dev.clanman.android.data.model.AkortAccount> = get("api/v1/akort/accounts")

    suspend fun akortSetAccountStatus(id: String, req: dev.clanman.android.data.model.AkortAccountStatusRequest): dev.clanman.android.data.model.AkortReceipt =
        decode(request("POST", "api/v1/akort/accounts/${urlSegment(id)}/status", ClanJson.encodeToString(dev.clanman.android.data.model.AkortAccountStatusRequest.serializer(), req)))

    suspend fun akortFallback(): dev.clanman.android.data.model.AkortFallbackPolicy = get("api/v1/akort/fallback")

    suspend fun akortSetFallback(req: dev.clanman.android.data.model.AkortFallbackPolicy): dev.clanman.android.data.model.AkortFallbackPolicy =
        decode(request("POST", "api/v1/akort/fallback", ClanJson.encodeToString(dev.clanman.android.data.model.AkortFallbackPolicy.serializer(), req)))

    suspend fun models(): ModelCatalog = get("api/v1/models")
    suspend fun harnesses(): List<HarnessInfo> = get("api/v1/harnesses")
    suspend fun profiles(): List<ProviderProfile> = get("api/v1/profiles")
    suspend fun diff(id: String): GitDiffSummary = get("api/v1/sessions/$id/diff")
    suspend fun filePatch(id: String, path: String): GitFilePatch =
        get("api/v1/sessions/$id/diff/file", "path" to path)

    suspend fun gitStage(id: String, paths: List<String> = emptyList()): GitDiffSummary = decode(
        request("POST", "api/v1/sessions/$id/git/stage", ClanJson.encodeToString(GitPathsRequest.serializer(), GitPathsRequest(paths))),
    )

    suspend fun gitUnstage(id: String, paths: List<String> = emptyList()): GitDiffSummary = decode(
        request("POST", "api/v1/sessions/$id/git/unstage", ClanJson.encodeToString(GitPathsRequest.serializer(), GitPathsRequest(paths))),
    )

    suspend fun gitDiscard(id: String, path: String): GitDiffSummary = decode(
        request("POST", "api/v1/sessions/$id/git/discard", ClanJson.encodeToString(GitDiscardRequest.serializer(), GitDiscardRequest(path))),
    )

    suspend fun gitCommit(id: String, message: String): GitCommitResponse = decode(
        request("POST", "api/v1/sessions/$id/git/commit", ClanJson.encodeToString(GitCommitRequest.serializer(), GitCommitRequest(message))),
    )

    suspend fun usage(refresh: Boolean = false): UsageOverview =
        if (refresh) get("api/v1/usage", "refresh" to "true") else get("api/v1/usage")

    // ---- WebSocket

    /** `ws://…/api/v1/sessions/{id}/pty?token=…` */
    fun ptyUrl(id: String): String = wsUrl("api/v1/sessions/$id/pty")

    /** The session's integrated shell (same framing as `/pty`); reopening reattaches to it. */
    fun shellUrl(id: String): String = wsUrl("api/v1/sessions/$id/shell")

    /** Real-time daemon events WebSocket (`ws://…/api/v1/events?token=…`). */
    fun eventsUrl(): String = wsUrl("api/v1/events")

    /** Kills the session's integrated shell; the next [shellUrl] connection starts a fresh one. */
    suspend fun closeShell(id: String) {
        request("DELETE", "api/v1/sessions/$id/shell")
    }

    private fun wsUrl(path: String): String {
        val b = base.newBuilder().addPathSegments(path)
        token?.takeIf { it.isNotBlank() }?.let { b.addQueryParameter("token", it) }
        return b.build().toString().replaceFirst("http", "ws")
    }

    // ---- Plumbing

    private suspend inline fun <reified T> get(path: String, vararg query: Pair<String, String>): T =
        decode(request("GET", path, query = query.toList()))

    private inline fun <reified T> decode(body: String): T = ClanJson.decodeFromString(body)

    suspend fun request(
        method: String,
        path: String,
        jsonBody: String? = null,
        query: List<Pair<String, String>> = emptyList(),
        auth: Boolean = true,
        body: RequestBody? = null,
        client: OkHttpClient = Http.client,
    ): String = withContext(Dispatchers.IO) {
        val url = base.newBuilder().addPathSegments(path).apply {
            query.forEach { (k, v) -> addQueryParameter(k, v) }
        }.build()
        val payload = when {
            body != null -> body
            jsonBody != null -> jsonBody.toRequestBody(JSON)
            method == "POST" || method == "PATCH" -> "{}".toRequestBody(JSON)
            else -> null
        }
        val req = Request.Builder().url(url).method(method, payload).apply {
            header("Accept", "application/json")
            if (auth) token?.takeIf { it.isNotBlank() }?.let { header("Authorization", "Bearer $it") }
        }.build()
        client.newCall(req).await().use { resp ->
            val text = resp.body.string()
            if (!resp.isSuccessful) throw ApiException(resp.code, errorText(resp.code, text))
            text
        }
    }

    private fun errorText(code: Int, body: String): String {
        val msg = runCatching {
            (ClanJson.parseToJsonElement(body) as JsonObject)["error"]?.jsonPrimitive?.contentOrNull
        }.getOrNull()
        // The relay answers some errors with a short plain-text body ("machine didn't answer in time").
        val plain = body.trim().takeIf { it.isNotEmpty() && it.length <= 200 && !it.startsWith("<") && !it.startsWith("{") }
        return when {
            !msg.isNullOrBlank() -> msg
            code == 401 -> "Unauthorized: this daemon needs a token (or Tailscale from the same account)."
            code == 413 -> "Too large: attachments can be at most 25 MB."
            plain != null -> plain
            code == 403 -> "Forbidden"
            code == 404 -> "Not found"
            else -> "HTTP $code"
        }
    }

    companion object {
        private val JSON = "application/json; charset=utf-8".toMediaType()

        /** Accepts `my-mac.ts.net`, `100.1.2.3:7420` or full URLs; defaults to http and port 7420. */
        fun normalize(raw: String): String {
            var s = raw.trim().trimEnd('/')
            if (!s.startsWith("http://") && !s.startsWith("https://")) s = "http://$s"
            val parsed = s.toHttpUrlOrNull() ?: return s
            val hasPort = Regex("^https?://[^/]+:\\d+").containsMatchIn(s)
            val withPort = if (!hasPort && parsed.scheme == "http") parsed.newBuilder().port(7420).build() else parsed
            return withPort.toString().trimEnd('/') + "/"
        }

        private fun urlSegment(s: String) = java.net.URLEncoder.encode(s, "UTF-8").replace("+", "%20")
    }
}

object Http {
    val client: OkHttpClient = OkHttpClient.Builder()
        .connectTimeout(6, TimeUnit.SECONDS)
        .readTimeout(30, TimeUnit.SECONDS)
        .writeTimeout(15, TimeUnit.SECONDS)
        .pingInterval(20, TimeUnit.SECONDS)
        .retryOnConnectionFailure(true)
        .build()

    /** Long-lived terminal sockets: no read timeout, keep-alive pings instead. */
    val wsClient: OkHttpClient = client.newBuilder()
        .readTimeout(0, TimeUnit.MILLISECONDS)
        .pingInterval(15, TimeUnit.SECONDS)
        .build()

    /** Attachment uploads (up to 25 MB, possibly through the relay): generous timeouts. */
    val uploadClient: OkHttpClient = client.newBuilder()
        .writeTimeout(60, TimeUnit.SECONDS)
        .readTimeout(90, TimeUnit.SECONDS)
        .retryOnConnectionFailure(false)
        .build()

    /** Agent output downloads (packages can be hundreds of MB, possibly through the relay). */
    val downloadClient: OkHttpClient = client.newBuilder()
        .readTimeout(120, TimeUnit.SECONDS)
        .retryOnConnectionFailure(false)
        .build()

    /** Route probes (`/health` on each endpoint): give up fast, never retry. */
    val probeClient: OkHttpClient = client.newBuilder()
        .callTimeout(1500, TimeUnit.MILLISECONDS)
        .connectTimeout(1500, TimeUnit.MILLISECONDS)
        .retryOnConnectionFailure(false)
        .build()
}

suspend fun Call.await(): Response = suspendCancellableCoroutine { cont ->
    enqueue(object : Callback {
        override fun onFailure(call: Call, e: IOException) {
            if (!cont.isCancelled) cont.resumeWithException(e)
        }

        override fun onResponse(call: Call, response: Response) {
            cont.resume(response) { _, r, _ -> r.close() }
        }
    })
    cont.invokeOnCancellation { runCatching { cancel() } }
}
