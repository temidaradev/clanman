package dev.clanman.android.data.api

import dev.clanman.android.data.model.ClanJson
import dev.clanman.android.data.model.OAuthPollRequest
import dev.clanman.android.data.model.OAuthPollResponse
import dev.clanman.android.data.model.OAuthStartRequest
import dev.clanman.android.data.model.OAuthStartResponse
import dev.clanman.android.data.model.SyncDevice
import dev.clanman.android.data.model.SyncedSettings
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonPrimitive
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.Request
import java.time.Duration
import java.time.Instant
import java.time.OffsetDateTime

/** How the phone reaches a Connect machine. */
enum class RouteKind(val label: String) {
    Tailscale("Direct (Tailscale)"),
    Lan("LAN"),
    Direct("Direct"),
    Relay("Relay"),
}

data class ConnectRoute(val baseUrl: String, val kind: RouteKind)

/** The self-hosted sync server ("Clanman Connect"): device-code sign-in, device list, logout. */
class ConnectApi(serverUrl: String, private val token: String?) {
    private val api = ClanmanApi(serverUrl, token, exact = true)

    /** The `service` named by `GET /api/v1/health` (`clanman-sync` for a sync server). */
    suspend fun service(): String? {
        val body = api.request("GET", "api/v1/health", auth = false)
        val obj = runCatching { ClanJson.parseToJsonElement(body) as JsonObject }.getOrNull() ?: return null
        if (obj["ok"]?.jsonPrimitive?.contentOrNull != "true") return null
        return obj["service"]?.jsonPrimitive?.contentOrNull ?: ""
    }

    suspend fun start(deviceName: String): OAuthStartResponse = ClanJson.decodeFromString(
        api.request(
            "POST", "api/v1/auth/oauth/start",
            ClanJson.encodeToString(OAuthStartRequest.serializer(), OAuthStartRequest(deviceName)), auth = false,
        ),
    )

    /** Throws [ApiException] 404 once the code has expired (or was already redeemed). */
    suspend fun poll(deviceCode: String): OAuthPollResponse = ClanJson.decodeFromString(
        api.request(
            "POST", "api/v1/auth/oauth/poll",
            ClanJson.encodeToString(OAuthPollRequest.serializer(), OAuthPollRequest(deviceCode)), auth = false,
        ),
    )

    suspend fun devices(): List<SyncDevice> = ClanJson.decodeFromString(api.request("GET", "api/v1/devices"))

    /** `GET /api/v1/settings`: the account's synced settings (epoch + `{}` until first saved). */
    suspend fun settings(): SyncedSettings = SyncedSettings.parse(api.request("GET", "api/v1/settings"))

    /** `PUT /api/v1/settings`; returns the copy now in effect (the server keeps the newest). */
    suspend fun putSettings(s: SyncedSettings): SyncedSettings =
        SyncedSettings.parse(api.request("PUT", "api/v1/settings", s.encode()))

    suspend fun logout() {
        if (!token.isNullOrBlank()) api.request("POST", "api/v1/auth/logout")
    }

    companion object {
        const val DEFAULT_PORT = 7430
        /** A machine counts as online when it registered within this window. */
        val ONLINE_WINDOW: Duration = Duration.ofMinutes(6)

        /**
         * `https://sync.example.com`, `http://10.0.0.5:7430` or a bare host. Without a scheme,
         * IPs, `.local` names and anything with a port get `http://` (and `:7430` if no port);
         * other names get `https://`. Returns null when it can't be a URL.
         */
        fun normalizeServer(raw: String): String? {
            val s = raw.trim().trimEnd('/')
            if (s.isEmpty()) return null
            val withScheme = if (s.startsWith("http://") || s.startsWith("https://")) {
                s
            } else {
                val hostPart = s.substringBefore('/')
                val hasPort = Regex(":\\d+$").containsMatchIn(hostPart)
                val bare = hostPart.substringBefore(':')
                val isIp = bare.all { it.isDigit() || it == '.' }
                val local = isIp || bare == "localhost" || bare.endsWith(".local") || !bare.contains('.')
                when {
                    hasPort -> "http://$s"
                    local -> "http://$hostPart:$DEFAULT_PORT" + s.removePrefix(hostPart)
                    else -> "https://$s"
                }
            }
            val url = withScheme.toHttpUrlOrNull() ?: return null
            return url.toString().trimEnd('/')
        }

        fun isLoopback(endpoint: String): Boolean {
            val host = endpoint.toHttpUrlOrNull()?.host ?: return false
            return host == "localhost" || host.startsWith("127.") || host == "::1" || host == "[::1]" || host == "0.0.0.0"
        }

        /** `…/relay/<hostId>` on any server. */
        fun isRelay(endpoint: String): Boolean =
            endpoint.toHttpUrlOrNull()?.pathSegments?.let { it.size >= 2 && it[0] == "relay" } == true

        fun classify(endpoint: String): RouteKind {
            if (isRelay(endpoint)) return RouteKind.Relay
            val host = endpoint.toHttpUrlOrNull()?.host ?: return RouteKind.Direct
            if (host.endsWith(".ts.net") || inCidr(host, 100, 64, 10)) return RouteKind.Tailscale
            if (host.endsWith(".local") || inCidr(host, 10, 0, 8) || inCidr(host, 192, 168, 16) ||
                inCidr(host, 172, 16, 12) || inCidr(host, 169, 254, 16)
            ) return RouteKind.Lan
            return RouteKind.Direct
        }

        private fun inCidr(host: String, a: Int, b: Int, bits: Int): Boolean {
            val parts = host.split('.').mapNotNull { it.toIntOrNull() }
            if (parts.size != 4 || parts.any { it !in 0..255 }) return false
            val ip = (parts[0] shl 24) or (parts[1] shl 16) or (parts[2] shl 8) or parts[3]
            val net = (a shl 24) or (b shl 16)
            val mask = if (bits == 0) 0 else -1 shl (32 - bits)
            return (ip and mask) == (net and mask)
        }

        /**
         * Endpoints to probe, in the server's preference order, without loopback. The relay
         * endpoint is rebuilt on [serverUrl] (the URL this phone knows works), so a server
         * without `CLANMAN_SYNC_PUBLIC_URL` behind a TLS proxy still yields `https://…/relay/…`.
         */
        fun candidates(endpoints: List<String>, serverUrl: String, hostId: String): List<String> =
            endpoints.asSequence()
                .map { it.trim().trimEnd('/') }
                .filter { it.isNotEmpty() && !isLoopback(it) }
                .map { if (isRelay(it)) "${serverUrl.trimEnd('/')}/relay/$hostId" else it }
                .distinct()
                .toList()

        fun parseInstant(raw: String?): Instant? {
            if (raw.isNullOrBlank()) return null
            return runCatching { OffsetDateTime.parse(raw).toInstant() }.getOrNull()
                ?: runCatching { Instant.parse(raw) }.getOrNull()
        }

        fun isOnline(lastSeen: String?, now: Instant = Instant.now()): Boolean {
            val t = parseInstant(lastSeen) ?: return false
            return Duration.between(t, now) <= ONLINE_WINDOW
        }

        /** True when `GET {endpoint}/api/v1/health` answers `{"ok":true}` within ~1.5 s. */
        suspend fun healthy(endpoint: String): Boolean = withTimeoutOrNull(1_800) {
            runCatching {
                val url = (endpoint.trimEnd('/') + "/api/v1/health").toHttpUrlOrNull() ?: return@runCatching false
                val req = Request.Builder().url(url).header("Accept", "application/json").build()
                Http.probeClient.newCall(req).await().use { resp ->
                    if (!resp.isSuccessful) return@use false
                    val obj = ClanJson.parseToJsonElement(resp.body.string()) as? JsonObject
                    obj?.get("ok")?.jsonPrimitive?.contentOrNull == "true"
                }
            }.getOrDefault(false)
        } ?: false

        /**
         * Probes every candidate at once but honours their order: returns the first endpoint
         * (in list order) whose health check passes, so the total wait is ~1.5 s, not 1.5 s each.
         */
        suspend fun pickRoute(candidates: List<String>, check: suspend (String) -> Boolean = ::healthy): ConnectRoute? =
            coroutineScope {
                val probes = candidates.map { ep -> async { check(ep) } }
                var picked: ConnectRoute? = null
                for ((i, probe) in probes.withIndex()) {
                    if (probe.await()) {
                        picked = ConnectRoute(candidates[i], classify(candidates[i]))
                        break
                    }
                }
                probes.forEach { it.cancel() }
                picked
            }
    }
}
