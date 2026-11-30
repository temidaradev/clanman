package dev.clanman.android.data.api

import dev.clanman.android.data.model.ChatSnapshot
import dev.clanman.android.data.model.ClanJson
import dev.clanman.android.data.model.CreateSessionRequest
import dev.clanman.android.data.model.GitDiffSummary
import dev.clanman.android.data.model.GitFilePatch
import dev.clanman.android.data.model.ModelCatalog
import dev.clanman.android.data.model.RemoteHostsResponse
import dev.clanman.android.data.model.SendKeysRequest
import dev.clanman.android.data.model.SendPromptRequest
import dev.clanman.android.data.model.Session
import dev.clanman.android.data.model.SubagentInfo
import dev.clanman.android.data.model.UpdateSessionRequest
import dev.clanman.android.data.model.UsageOverview
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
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
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response
import java.io.IOException
import java.util.concurrent.TimeUnit
import kotlin.coroutines.resumeWithException

/** An HTTP error from the daemon; [message] is its `{"error": …}` text when present. */
class ApiException(val code: Int, message: String) : IOException(message)

/** One daemon's REST API. Cheap to create; all instances share [Http.client]. */
class ClanmanApi(val baseUrl: String, val token: String?) {

    private val base: HttpUrl = normalize(baseUrl).toHttpUrlOrNull()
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

    suspend fun sendKeys(id: String, keys: String, enter: Boolean = true) {
        request("POST", "api/v1/sessions/$id/keys", ClanJson.encodeToString(SendKeysRequest.serializer(), SendKeysRequest(keys, enter)))
    }

    suspend fun sendPrompt(id: String, prompt: String) {
        request("POST", "api/v1/sessions/$id/prompt", ClanJson.encodeToString(SendPromptRequest.serializer(), SendPromptRequest(prompt)))
    }

    // ---- Chat / agents

    suspend fun chat(id: String): ChatSnapshot = get("api/v1/sessions/$id/chat")
    suspend fun subagents(id: String): List<SubagentInfo> = get("api/v1/sessions/$id/subagents")
    suspend fun subagentChat(id: String, agentId: String): ChatSnapshot =
        get("api/v1/sessions/$id/subagents/${urlSegment(agentId)}")

    // ---- Models / diff / usage

    suspend fun models(): ModelCatalog = get("api/v1/models")
    suspend fun diff(id: String): GitDiffSummary = get("api/v1/sessions/$id/diff")
    suspend fun filePatch(id: String, path: String): GitFilePatch =
        get("api/v1/sessions/$id/diff/file", "path" to path)

    suspend fun usage(refresh: Boolean = false): UsageOverview =
        if (refresh) get("api/v1/usage", "refresh" to "true") else get("api/v1/usage")

    // ---- WebSocket

    /** `ws://…/api/v1/sessions/{id}/pty?token=…` */
    fun ptyUrl(id: String): String {
        val b = base.newBuilder().addPathSegments("api/v1/sessions/$id/pty")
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
    ): String = withContext(Dispatchers.IO) {
        val url = base.newBuilder().addPathSegments(path).apply {
            query.forEach { (k, v) -> addQueryParameter(k, v) }
        }.build()
        val body = when {
            jsonBody != null -> jsonBody.toRequestBody(JSON)
            method == "POST" || method == "PATCH" -> "{}".toRequestBody(JSON)
            else -> null
        }
        val req = Request.Builder().url(url).method(method, body).apply {
            header("Accept", "application/json")
            if (auth) token?.takeIf { it.isNotBlank() }?.let { header("Authorization", "Bearer $it") }
        }.build()
        Http.client.newCall(req).await().use { resp ->
            val text = resp.body.string()
            if (!resp.isSuccessful) throw ApiException(resp.code, errorText(resp.code, text))
            text
        }
    }

    private fun errorText(code: Int, body: String): String {
        val msg = runCatching {
            (ClanJson.parseToJsonElement(body) as JsonObject)["error"]?.jsonPrimitive?.contentOrNull
        }.getOrNull()
        return when {
            !msg.isNullOrBlank() -> msg
            code == 401 -> "Unauthorized: this daemon needs a token (or Tailscale from the same account)."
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
