package dev.clanman.android.data.update

import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import androidx.core.net.toUri
import android.os.Build
import android.provider.Settings
import dev.clanman.android.data.api.Http
import dev.clanman.android.data.api.await
import dev.clanman.android.data.model.ClanJson
import dev.clanman.android.data.repo.SettingsStore
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import okhttp3.Request
import java.io.File
import java.io.IOException
import java.security.MessageDigest
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.concurrent.TimeUnit

/** Where an in-app update is at. */
sealed interface InstallPhase {
    data object Idle : InstallPhase
    data class Downloading(val bytes: Long, val total: Long) : InstallPhase {
        val fraction: Float? get() = if (total > 0) (bytes.toFloat() / total).coerceIn(0f, 1f) else null
    }
    data object Verifying : InstallPhase
    /** Downloaded and verified; Android needs "Install unknown apps" for Clanman first. */
    data object NeedsPermission : InstallPhase
    data object Installing : InstallPhase
    data class Failed(val message: String) : InstallPhase
}

data class UpdateState(
    val currentVersion: String,
    val latest: GhRelease? = null,
    val checking: Boolean = false,
    val checkedAt: Long = 0L,
    val checkError: String? = null,
    val dismissedTag: String? = null,
    val phase: InstallPhase = InstallPhase.Idle,
) {
    val available: Boolean get() = latest != null && Semver.isNewer(latest.tagName, currentVersion)
    /** Show the banner: newer release the user hasn't dismissed. */
    val showBanner: Boolean get() = available && latest?.tagName != dismissedTag
}

/**
 * In-app updates from GitHub Releases: checks `releases/latest` (on launch at most every 6 h,
 * or on demand; one API call per check), downloads the APK with progress, verifies it against
 * the `.sha256` asset and installs it with a [PackageInstaller] session.
 */
class AppUpdater(
    private val context: Context,
    private val store: SettingsStore,
    private val scope: CoroutineScope,
    currentVersion: String,
) {
    private val _state = MutableStateFlow(UpdateState(currentVersion))
    val state: StateFlow<UpdateState> = _state.asStateFlow()

    private val _confirm = MutableStateFlow<Intent?>(null)
    /** The system's install confirmation screen, for the visible activity to launch. */
    val confirm: StateFlow<Intent?> = _confirm.asStateFlow()

    private var verifiedApk: File? = null
    private var job: Job? = null
    private val loaded = MutableStateFlow(false)

    private val client = Http.client.newBuilder()
        .readTimeout(60, TimeUnit.SECONDS)
        .followRedirects(true)
        .followSslRedirects(true)
        .build()

    init {
        scope.launch {
            val cached = store.updateRelease.first()?.let { runCatching { ClanJson.decodeFromString(GhRelease.serializer(), it) }.getOrNull() }
            val at = store.updateCheckedAt.first()
            val dismissed = store.updateDismissed.first()
            _state.update { it.copy(latest = it.latest ?: cached, checkedAt = maxOf(it.checkedAt, at), dismissedTag = dismissed) }
            loaded.value = true
        }
    }

    /** On launch: check in the background unless the last check was under 6 h ago. Never blocks. */
    fun checkOnLaunch() {
        scope.launch {
            loaded.first { it }
            if (System.currentTimeMillis() - _state.value.checkedAt >= CHECK_INTERVAL_MS) check()
        }
    }

    /** One call to `releases/latest`. */
    fun check() {
        if (_state.value.checking) return
        _state.update { it.copy(checking = true, checkError = null) }
        scope.launch {
            val result = runCatching { fetchLatest() }
            val now = System.currentTimeMillis()
            result
                .onSuccess { rel ->
                    _state.update { it.copy(latest = rel, checking = false, checkedAt = now, checkError = null) }
                    store.saveUpdateCheck(now, ClanJson.encodeToString(GhRelease.serializer(), rel))
                }
                .onFailure { e ->
                    if (e is CancellationException) throw e
                    // An answer from GitHub (rate limit, 404) still counts as a check; a network failure doesn't.
                    val answered = e is GitHubException
                    _state.update { it.copy(checking = false, checkError = e.message ?: "Couldn't check for updates", checkedAt = if (answered) now else it.checkedAt) }
                    if (answered) store.saveUpdateCheck(now, _state.value.latest?.let { ClanJson.encodeToString(GhRelease.serializer(), it) })
                }
        }
    }

    fun dismissBanner() {
        val tag = _state.value.latest?.tagName ?: return
        _state.update { it.copy(dismissedTag = tag) }
        scope.launch { store.setUpdateDismissed(tag) }
    }

    /** Download → verify → install (asks for "Install unknown apps" first if needed). */
    fun startInstall() {
        val rel = _state.value.latest ?: return
        if (job?.isActive == true) return
        job = scope.launch {
            try {
                val apk = verifiedApk?.takeIf { it.exists() && it.name == rel.apk?.name } ?: download(rel)
                verifiedApk = apk
                if (!context.packageManager.canRequestPackageInstalls()) {
                    _state.update { it.copy(phase = InstallPhase.NeedsPermission) }
                    return@launch
                }
                install(apk)
            } catch (e: CancellationException) {
                _state.update { it.copy(phase = InstallPhase.Idle) }
                throw e
            } catch (e: Exception) {
                _state.update { it.copy(phase = InstallPhase.Failed(e.message ?: "Update failed")) }
            }
        }
    }

    fun cancel() {
        job?.cancel()
        _state.update { it.copy(phase = InstallPhase.Idle) }
    }

    /** Settings screen for "Install unknown apps" for this app. */
    fun permissionIntent(): Intent =
        Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, "package:${context.packageName}".toUri())

    /** The activity resumed: continue an install that was waiting for the permission. */
    fun onResume() {
        if (_state.value.phase == InstallPhase.NeedsPermission && context.packageManager.canRequestPackageInstalls()) {
            val apk = verifiedApk ?: return
            scope.launch {
                runCatching { install(apk) }.onFailure { e ->
                    _state.update { it.copy(phase = InstallPhase.Failed(e.message ?: "Install failed")) }
                }
            }
        }
    }

    fun confirmLaunched() {
        _confirm.value = null
    }

    /** Result of the PackageInstaller session (from [InstallReceiver]). */
    fun onInstallStatus(status: Int, message: String?, confirmIntent: Intent?) {
        when (status) {
            PackageInstaller.STATUS_PENDING_USER_ACTION -> _confirm.value = confirmIntent
            PackageInstaller.STATUS_SUCCESS -> _state.update { it.copy(phase = InstallPhase.Idle) }
            PackageInstaller.STATUS_FAILURE_ABORTED -> _state.update { it.copy(phase = InstallPhase.Idle) }
            PackageInstaller.STATUS_FAILURE_CONFLICT, PackageInstaller.STATUS_FAILURE_INCOMPATIBLE ->
                _state.update { it.copy(phase = InstallPhase.Failed(SIGNATURE_HINT)) }
            else -> _state.update {
                it.copy(phase = InstallPhase.Failed("Android couldn't install the update" + (message?.let { m -> ": $m" } ?: ".")))
            }
        }
    }

    // ------------------------------------------------------------ Internals

    private class GitHubException(message: String) : IOException(message)

    private suspend fun fetchLatest(): GhRelease = withContext(Dispatchers.IO) {
        val req = Request.Builder()
            .url(LATEST_URL)
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .header("User-Agent", "Clanman-Android")
            .build()
        client.newCall(req).await().use { resp ->
            val body = resp.body.string()
            when {
                resp.isSuccessful -> ClanJson.decodeFromString(GhRelease.serializer(), body)
                (resp.code == 403 || resp.code == 429) && resp.header("x-ratelimit-remaining") == "0" -> {
                    val reset = resp.header("x-ratelimit-reset")?.toLongOrNull()?.let {
                        DateTimeFormatter.ofPattern("HH:mm").withZone(ZoneId.systemDefault()).format(Instant.ofEpochSecond(it))
                    }
                    throw GitHubException("GitHub's rate limit was reached" + (reset?.let { " until $it" } ?: "") + ". Try again later.")
                }
                resp.code == 404 -> throw GitHubException("No releases have been published yet.")
                else -> throw GitHubException("GitHub answered HTTP ${resp.code}.")
            }
        }
    }

    private suspend fun download(rel: GhRelease): File {
        val asset = rel.apk ?: throw IOException("The ${rel.tagName} release has no Android APK.")
        val sumAsset = rel.checksum ?: throw IOException("The ${rel.tagName} release has no ${asset.name}.sha256 to verify the download with.")
        _state.update { it.copy(phase = InstallPhase.Downloading(0, asset.size)) }
        val expected = fetchText(sumAsset.url).let(Semver::parseChecksum)
            ?: throw IOException("${sumAsset.name} isn't a SHA-256 checksum.")
        val dir = File(context.cacheDir, "updates").apply { mkdirs() }
        dir.listFiles()?.forEach { if (it.name != asset.name) it.delete() }
        val out = File(dir, asset.name)
        val actual = withContext(Dispatchers.IO) {
            val req = Request.Builder().url(asset.url).header("User-Agent", "Clanman-Android").build()
            client.newCall(req).await().use { resp ->
                if (!resp.isSuccessful) throw IOException("Download failed: HTTP ${resp.code}")
                val total = resp.body.contentLength().takeIf { it > 0 } ?: asset.size
                val digest = MessageDigest.getInstance("SHA-256")
                var done = 0L
                var lastReport = 0L
                resp.body.byteStream().use { input ->
                    out.outputStream().use { file ->
                        val buf = ByteArray(64 * 1024)
                        while (true) {
                            val n = input.read(buf)
                            if (n < 0) break
                            file.write(buf, 0, n)
                            digest.update(buf, 0, n)
                            done += n
                            if (done - lastReport >= 256 * 1024) {
                                lastReport = done
                                _state.update { it.copy(phase = InstallPhase.Downloading(done, total)) }
                            }
                        }
                    }
                }
                _state.update { it.copy(phase = InstallPhase.Verifying) }
                digest.digest().joinToString("") { "%02x".format(it) }
            }
        }
        if (actual != expected) {
            out.delete()
            throw IOException("The download didn't match its SHA-256 checksum, so it wasn't installed. Try again.")
        }
        return out
    }

    private suspend fun fetchText(url: String): String = withContext(Dispatchers.IO) {
        val req = Request.Builder().url(url).header("User-Agent", "Clanman-Android").build()
        client.newCall(req).await().use { resp ->
            if (!resp.isSuccessful) throw IOException("Couldn't fetch the checksum: HTTP ${resp.code}")
            resp.body.string()
        }
    }

    private suspend fun install(apk: File) {
        _state.update { it.copy(phase = InstallPhase.Installing) }
        withContext(Dispatchers.IO) {
            val installer = context.packageManager.packageInstaller
            val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply {
                setAppPackageName(context.packageName)
                setSize(apk.length())
            }
            val id = installer.createSession(params)
            installer.openSession(id).use { session ->
                session.openWrite("clanman.apk", 0, apk.length()).use { out ->
                    apk.inputStream().use { it.copyTo(out) }
                    session.fsync(out)
                }
                val intent = Intent(context, InstallReceiver::class.java).setAction(InstallReceiver.ACTION)
                // The installer adds the status extras, so the PendingIntent must be mutable.
                val flags = PendingIntent.FLAG_UPDATE_CURRENT or
                    (if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) PendingIntent.FLAG_MUTABLE else 0)
                val pending = PendingIntent.getBroadcast(context, id, intent, flags)
                session.commit(pending.intentSender)
            }
        }
    }

    companion object {
        const val LATEST_URL = "https://api.github.com/repos/temidaradev/clanman/releases/latest"
        private const val CHECK_INTERVAL_MS = 6 * 60 * 60 * 1000L
        const val SIGNATURE_HINT =
            "This update is signed with a different key than the installed app. Uninstall Clanman once, then install the new version " +
                "(v0.1.3 is the first release signed with the stable key; later updates install in place)."
    }
}
