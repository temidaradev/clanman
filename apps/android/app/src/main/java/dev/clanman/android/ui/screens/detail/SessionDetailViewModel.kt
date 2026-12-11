package dev.clanman.android.ui.screens.detail

import android.content.ContentResolver
import android.net.Uri
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.clanman.android.data.api.ClanmanApi
import dev.clanman.android.data.api.Http
import dev.clanman.android.data.api.StreamingBody
import dev.clanman.android.data.model.ChatSnapshot
import dev.clanman.android.data.model.ClanJson
import dev.clanman.android.data.model.GitDiffSummary
import dev.clanman.android.data.model.GitFilePatch
import dev.clanman.android.data.model.ModelCatalog
import dev.clanman.android.data.model.PatchComment
import dev.clanman.android.data.model.SessionOutput
import dev.clanman.android.data.model.SubagentInfo
import dev.clanman.android.data.model.UpdateSessionRequest
import dev.clanman.android.data.repo.ClanmanRepository
import dev.clanman.android.ui.components.AttachmentText
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.joinAll
import kotlinx.coroutines.flow.update
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonPrimitive
import okhttp3.MediaType.Companion.toMediaTypeOrNull
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import java.io.IOException
import java.util.UUID
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlin.random.Random

enum class DetailTab(val label: String) { Chat("Chat"), Terminal("Terminal"), Shell("Shell"), Changes("Changes"), Files("Files"), Agents("Agents") }

/** The tablet inspector's tabs (right column). */
enum class InspectorTab(val label: String) { Changes("Changes"), Files("Files"), Agents("Agents"), Usage("Usage") }

class SessionDetailViewModel(
    val repo: ClanmanRepository,
    val sessionId: String,
    hostId: String? = null,
) : ViewModel() {

    /** The machine this session lives on, pinned when the screen opens. */
    val hostId: String? = hostId ?: repo.openHost()?.id

    /** Strictly resolves the session's pinned host; never falls back to a different machine. */
    private fun api(): ClanmanApi? {
        val pinned = hostId ?: return repo.api()
        val host = repo.host(pinned) ?: return null
        return runCatching { repo.apiFor(host) }.getOrNull()
    }

    private fun requireApi(action: String): ClanmanApi? {
        val client = api()
        if (client == null) {
            repo.post("Couldn't $action: this session's computer is no longer available.")
        }
        return client
    }

    private val _attachments = MutableStateFlow<List<PendingAttachment>>(emptyList())
    /** Files picked in the composer (uploading, uploaded or failed). */
    val attachments: StateFlow<List<PendingAttachment>> = _attachments.asStateFlow()
    private val uploadJobs = mutableMapOf<String, Job>()
    private val _sending = MutableStateFlow(false)
    /** True from tapping Send until the prompt is accepted (includes waiting for uploads). */
    val sending: StateFlow<Boolean> = _sending.asStateFlow()

    private val _chat = MutableStateFlow<ChatSnapshot?>(null)
    val chat: StateFlow<ChatSnapshot?> = _chat.asStateFlow()
    private val _chatError = MutableStateFlow<String?>(null)
    val chatError: StateFlow<String?> = _chatError.asStateFlow()

    /** Prompts sent but not yet visible in the transcript. */
    private val _pending = MutableStateFlow<List<String>>(emptyList())
    val pending: StateFlow<List<String>> = _pending.asStateFlow()
    private var userTurnsAtSend = 0

    private val _workingSince = MutableStateFlow(System.currentTimeMillis())
    val workingSince: StateFlow<Long> = _workingSince.asStateFlow()
    private val _workingSeed = MutableStateFlow(Random.nextInt(10_000))
    val workingSeed: StateFlow<Int> = _workingSeed.asStateFlow()

    private val _diff = MutableStateFlow<GitDiffSummary?>(null)
    val diff: StateFlow<GitDiffSummary?> = _diff.asStateFlow()
    private val _diffError = MutableStateFlow<String?>(null)
    val diffError: StateFlow<String?> = _diffError.asStateFlow()
    private val _diffLoading = MutableStateFlow(false)
    val diffLoading: StateFlow<Boolean> = _diffLoading.asStateFlow()
    private val _patch = MutableStateFlow<GitFilePatch?>(null)
    val patch: StateFlow<GitFilePatch?> = _patch.asStateFlow()
    private val _gitBusy = MutableStateFlow(false)
    val gitBusy: StateFlow<Boolean> = _gitBusy.asStateFlow()
    private val _patchComments = MutableStateFlow<List<PatchComment>>(emptyList())
    val patchComments: StateFlow<List<PatchComment>> = _patchComments.asStateFlow()
    private val _cancelling = MutableStateFlow(false)
    val cancelling: StateFlow<Boolean> = _cancelling.asStateFlow()

    private val _subagents = MutableStateFlow<List<SubagentInfo>?>(null)
    val subagents: StateFlow<List<SubagentInfo>?> = _subagents.asStateFlow()
    private val _subagentsError = MutableStateFlow<String?>(null)
    val subagentsError: StateFlow<String?> = _subagentsError.asStateFlow()

    private val _catalog = MutableStateFlow<ModelCatalog?>(null)
    val catalog: StateFlow<ModelCatalog?> = _catalog.asStateFlow()
    private val _catalogLoading = MutableStateFlow(false)
    val catalogLoading: StateFlow<Boolean> = _catalogLoading.asStateFlow()

    val draft = MutableStateFlow(repo.draftFor(this.hostId, sessionId))

    private val _findOpen = MutableStateFlow(false)
    val findOpen: StateFlow<Boolean> = _findOpen.asStateFlow()
    private val _findQuery = MutableStateFlow("")
    val findQuery: StateFlow<String> = _findQuery.asStateFlow()
    private val _findMatchIdx = MutableStateFlow(0)
    val findMatchIdx: StateFlow<Int> = _findMatchIdx.asStateFlow()

    private val _viewedDiffFiles = MutableStateFlow<Map<String, Pair<Int, Int>>>(emptyMap())
    val viewedDiffFiles: StateFlow<Map<String, Pair<Int, Int>>> = _viewedDiffFiles.asStateFlow()

    fun updateDraft(text: String) {
        draft.value = text
        repo.saveDraft(hostId, sessionId, text)
    }

    fun toggleFind() {
        val next = !_findOpen.value
        _findOpen.value = next
        if (!next) {
            _findQuery.value = ""
            _findMatchIdx.value = 0
        }
    }

    fun setFindQuery(q: String) {
        _findQuery.value = q
        _findMatchIdx.value = 0
    }

    fun stepFindMatch(delta: Int, total: Int) {
        if (total <= 0) {
            _findMatchIdx.value = 0
            return
        }
        val cur = _findMatchIdx.value.coerceIn(0, total - 1)
        _findMatchIdx.value = ((cur + delta) % total + total) % total
    }

    fun isDiffFileViewed(path: String, ins: Int, del: Int): Boolean =
        _viewedDiffFiles.value[path] == (ins to del)

    fun toggleDiffFileViewed(path: String, ins: Int, del: Int) {
        _viewedDiffFiles.update { map ->
            if (map[path] == (ins to del)) map - path else map + (path to (ins to del))
        }
    }

    private val _tab = MutableStateFlow(DetailTab.Chat)
    val tab: StateFlow<DetailTab> = _tab.asStateFlow()

    private val _inspector = MutableStateFlow(InspectorTab.Changes)
    val inspector: StateFlow<InspectorTab> = _inspector.asStateFlow()
    /** True while the tablet inspector is showing (it polls the Agents list like the tab does). */
    @Volatile private var inspectorVisible = false

    private val _shellOpen = MutableStateFlow(false)
    /** Tablet: the integrated shell panel is showing. */
    val shellOpen: StateFlow<Boolean> = _shellOpen.asStateFlow()
    private val _shellGeneration = MutableStateFlow(0)
    /** Bumped when the shell is killed, so the panel reconnects to a fresh one. */
    val shellGeneration: StateFlow<Int> = _shellGeneration.asStateFlow()

    private var pollJob: Job? = null
    private var eventsSocket: WebSocket? = null

    fun selectTab(t: DetailTab) {
        _tab.value = t
        when (t) {
            DetailTab.Changes -> if (_diff.value == null) loadDiff()
            DetailTab.Agents -> loadSubagents()
            DetailTab.Files -> loadOutputs()
            else -> Unit
        }
    }

    fun selectInspector(t: InspectorTab) {
        _inspector.value = t
        onInspectorShown(true)
    }

    fun onInspectorShown(visible: Boolean) {
        inspectorVisible = visible
        if (!visible) return
        when (_inspector.value) {
            InspectorTab.Changes -> if (_diff.value == null) loadDiff()
            InspectorTab.Agents -> loadSubagents()
            InspectorTab.Files -> loadOutputs()
            InspectorTab.Usage -> Unit
        }
    }

    fun setShellOpen(open: Boolean) {
        _shellOpen.value = open
    }

    /** Kills the integrated shell; an open panel / tab then starts a new one. */
    fun killShell(close: Boolean) {
        val host = hostId ?: return
        repo.closeShell(host, sessionId) {
            _shellGeneration.value++
            if (close) _shellOpen.value = false
        }
    }

    /** Polls chat & listens to real-time `/api/v1/events` WebSocket while the screen is visible. */
    fun setActive(active: Boolean) {
        pollJob?.cancel()
        pollJob = null
        closeEventsSocket()
        if (active) {
            repo.viewingSessionId = sessionId
        } else if (repo.viewingSessionId == sessionId) {
            repo.viewingSessionId = null
        }
        if (!active) return
        openEventsSocket()
        pollJob = viewModelScope.launch {
            var tick = 0
            while (isActive) {
                loadChat()
                if (tick == 0 && _diff.value == null) loadDiff()
                val agentsShown = _tab.value == DetailTab.Agents || (inspectorVisible && _inspector.value == InspectorTab.Agents)
                if (agentsShown && tick % 2 == 0) loadSubagents()
                val filesShown = _tab.value == DetailTab.Files || (inspectorVisible && _inspector.value == InspectorTab.Files)
                if (tick == 0 || (filesShown && tick % 4 == 0)) loadOutputs()
                tick++
                val working = _chat.value?.isWorking == true || _pending.value.isNotEmpty()
                val base = repo.settings.value.pollSeconds * 1000L
                delay(if (working) minOf(base, 1500L) else base)
            }
        }
    }

    private fun openEventsSocket() {
        val api = api() ?: return
        val req = Request.Builder().url(api.eventsUrl()).build()
        eventsSocket = Http.wsClient.newWebSocket(req, object : WebSocketListener() {
            override fun onMessage(webSocket: WebSocket, text: String) {
                val obj = runCatching { ClanJson.parseToJsonElement(text) as? JsonObject }.getOrNull() ?: return
                val type = obj["type"]?.jsonPrimitive?.contentOrNull ?: return
                val evSid = obj["session_id"]?.jsonPrimitive?.contentOrNull
                    ?: (obj["session"] as? JsonObject)?.get("id")?.jsonPrimitive?.contentOrNull
                if (evSid != null && evSid != sessionId) return
                when (type) {
                    "chat_updated", "session_updated" -> viewModelScope.launch { loadChat() }
                    "diff_updated" -> {
                        val diffEl = obj["diff"]
                        if (diffEl != null) {
                            runCatching { ClanJson.decodeFromJsonElement(GitDiffSummary.serializer(), diffEl) }
                                .onSuccess { _diff.value = it; _diffError.value = null }
                        } else {
                            loadDiff()
                        }
                    }
                }
            }

            override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                // Polling stays active as automatic fallback if WS drops or daemon is older.
            }
        })
    }

    private fun closeEventsSocket() {
        eventsSocket?.close(1000, null)
        eventsSocket = null
    }

    suspend fun loadChat() {
        val api = api()
        if (api == null) {
            if (hostId != null) _chatError.value = "This session's computer is no longer available."
            return
        }
        runCatching { api.chat(sessionId) }
            .onSuccess { snap ->
                val prev = _chat.value
                val wasWorking = prev?.isWorking == true || _pending.value.isNotEmpty()
                if (snap.isWorking && !wasWorking) {
                    _workingSince.value = System.currentTimeMillis()
                    _workingSeed.value = Random.nextInt(10_000)
                }
                val userTurns = snap.turns.count { it.role == "user" }
                if (_pending.value.isNotEmpty() && userTurns > userTurnsAtSend) _pending.value = emptyList()
                _chat.value = snap
                _chatError.value = null
                // A finished turn may have built or shared files.
                if (prev?.isWorking == true && !snap.isWorking) loadOutputs()
            }
            .onFailure { _chatError.value = it.message }
    }

    // ---- Attachments

    fun addAttachments(resolver: ContentResolver, uris: List<Uri>) {
        uris.distinct().forEach { uri ->
            if (_attachments.value.any { it.uri == uri }) return@forEach
            val meta = queryFileMeta(resolver, uri)
            val a = PendingAttachment(UUID.randomUUID().toString(), uri, meta.name, meta.mime, meta.size)
            _attachments.update { it + a }
            startUpload(resolver, a)
        }
    }

    fun retryAttachment(resolver: ContentResolver, key: String) {
        _attachments.value.firstOrNull { it.key == key }?.let { startUpload(resolver, it) }
    }

    fun removeAttachment(key: String) {
        uploadJobs.remove(key)?.cancel()
        _attachments.update { list -> list.filterNot { it.key == key } }
    }

    private fun updateAttachment(key: String, f: (PendingAttachment) -> PendingAttachment) {
        _attachments.update { list -> list.map { if (it.key == key) f(it) else it } }
    }

    private fun startUpload(resolver: ContentResolver, a: PendingAttachment) {
        uploadJobs.remove(a.key)?.cancel()
        if (a.size != null && a.size > MAX_ATTACHMENT_BYTES) {
            updateAttachment(a.key) { it.copy(state = UploadState.Failed, error = "Too large (${formatBytes(a.size)}; max 25 MB)") }
            return
        }
        val api = api()
        if (api == null) {
            updateAttachment(a.key) {
                it.copy(state = UploadState.Failed, error = "This session's computer is no longer available")
            }
            return
        }
        val known = a.size?.takeIf { it > 0 }
        updateAttachment(a.key) { it.copy(state = UploadState.Uploading, progress = if (known != null) 0f else null, error = null) }
        var lastPct = -1
        val body = StreamingBody(
            type = (a.mime ?: "application/octet-stream").toMediaTypeOrNull(),
            length = known ?: -1L,
            open = { resolver.openInputStream(a.uri) ?: throw IOException("Can't read ${a.name}") },
            onProgress = { sent, total ->
                if (total > 0) {
                    val pct = (sent * 100 / total).toInt()
                    if (pct != lastPct) {
                        lastPct = pct
                        updateAttachment(a.key) { it.copy(progress = pct / 100f) }
                    }
                }
            },
        )
        uploadJobs[a.key] = viewModelScope.launch {
            try {
                val info = api.uploadAttachment(sessionId, a.name, body)
                updateAttachment(a.key) { it.copy(state = UploadState.Done, path = info.path, progress = 1f, size = it.size ?: info.size) }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                updateAttachment(a.key) { it.copy(state = UploadState.Failed, error = e.message ?: "Upload failed") }
            } finally {
                if (uploadJobs[a.key] == coroutineContext[Job]) uploadJobs.remove(a.key)
            }
        }
    }

    // ---- Patch review comments

    fun addPatchComment(file: String, line: Int, snippet: String, text: String) {
        val clean = text.trim()
        if (clean.isEmpty()) return
        val comment = PatchComment(UUID.randomUUID().toString(), file, line, snippet, clean)
        _patchComments.update { it + comment }
    }

    fun removePatchComment(id: String) {
        _patchComments.update { list -> list.filterNot { it.id == id } }
    }

    // ---- Send & Cancel

    fun cancelTurn() {
        if (_cancelling.value) return
        val api = requireApi("stop turn") ?: return
        _cancelling.value = true
        viewModelScope.launch {
            runCatching { api.cancelTurn(sessionId) }
                .onSuccess {
                    repo.post("Stopping current turn…")
                    delay(400)
                    loadChat()
                }
                .onFailure { repo.post("Couldn't stop turn: ${it.message}") }
            _cancelling.value = false
        }
    }

    /** Sends the draft with any attachments and inline diff review comments. */
    fun send(onSent: () -> Unit) {
        if (draft.value.isBlank() && _attachments.value.isEmpty() && _patchComments.value.isEmpty()) return
        if (_sending.value) return
        val api = requireApi("send prompt") ?: return
        _sending.value = true
        viewModelScope.launch {
            uploadJobs.values.toList().joinAll()
            val atts = _attachments.value
            if (atts.any { it.path == null }) {
                _sending.value = false
                repo.post("An attachment didn't upload. Retry or remove it, then send again.")
                return@launch
            }
            val rawText = draft.value.trim()
            val comments = _patchComments.value
            if (rawText.isEmpty() && atts.isEmpty() && comments.isEmpty()) {
                _sending.value = false
                return@launch
            }
            val composedText = formatPromptWithComments(rawText, comments)
            val paths = atts.mapNotNull { it.path }
            val shown = AttachmentText.compose(composedText, paths)
            updateDraft("")
            _attachments.value = emptyList()
            _patchComments.value = emptyList()
            userTurnsAtSend = _chat.value?.turns?.count { it.role == "user" } ?: 0
            if (_chat.value?.isWorking != true) {
                _workingSince.value = System.currentTimeMillis()
                _workingSeed.value = Random.nextInt(10_000)
            }
            _pending.value = _pending.value + shown
            onSent()
            val result = runCatching { api.sendPrompt(sessionId, composedText, paths) }
            _sending.value = false
            result
                .onSuccess {
                    delay(600)
                    loadChat()
                }
                .onFailure { e ->
                    _pending.value = _pending.value - shown
                    if (draft.value.isEmpty()) updateDraft(rawText)
                    if (_attachments.value.isEmpty()) _attachments.value = atts
                    if (_patchComments.value.isEmpty()) _patchComments.value = comments
                    repo.post("Couldn't send: ${e.message}")
                }
            // Never leave a ghost bubble around if the transcript doesn't echo it.
            delay(30_000)
            _pending.value = _pending.value - shown
        }
    }

    suspend fun respondToInput(inputId: String, answer: String) {
        val api = requireApi("send reply") ?: return
        runCatching { api.respondToInput(sessionId, inputId, answer) }
            .onSuccess { repo.refreshSessions(); loadChat() }
            .onFailure { repo.post("Couldn't send reply: ${it.message}") }
    }

    fun approve(yes: Boolean) {
        val target = if (hostId != null) repo.session(hostId, sessionId) else repo.session(sessionId)
        if (target == null) {
            repo.post("Couldn't respond: this session's computer is no longer available.")
            return
        }
        repo.approve(target, yes, hostId)
        viewModelScope.launch { delay(700); loadChat() }
    }

    fun loadCatalog(force: Boolean = false) {
        viewModelScope.launch {
            _catalogLoading.value = true
            _catalog.value = repo.models(force, hostId = hostId) ?: _catalog.value
            _catalogLoading.value = false
        }
    }

    fun selectModel(req: UpdateSessionRequest) {
        repo.updateSession(sessionId, req, "Couldn't switch model", hostId)
        viewModelScope.launch { delay(800); loadChat() }
    }

    fun loadDiff() {
        val api = api()
        if (api == null) {
            if (hostId != null) _diffError.value = "This session's computer is no longer available."
            return
        }
        viewModelScope.launch {
            _diffLoading.value = true
            runCatching { api.diff(sessionId) }
                .onSuccess { _diff.value = it; _diffError.value = null }
                .onFailure { _diffError.value = it.message }
            _diffLoading.value = false
        }
    }

    private var patchJob: Job? = null

    fun openPatch(path: String?) {
        patchJob?.cancel()
        if (path == null) {
            _patch.value = null
            return
        }
        val api = api() ?: return
        _patch.value = GitFilePatch(path, "")
        patchJob = viewModelScope.launch {
            runCatching { api.filePatch(sessionId, path) }
                .onSuccess { p ->
                    _patch.value = if (p.patch.isEmpty()) GitFilePatch(p.path, "(no diff content)") else p
                }
                .onFailure { e ->
                    // Fall back to slicing the unified diff we already have.
                    val slice = _diff.value?.unifiedDiff?.let { sliceDiff(it, path) }
                    _patch.value = GitFilePatch(path, slice?.ifEmpty { "(no diff content)" } ?: "Couldn't load patch: ${e.message}")
                }
        }
    }

    fun gitStage(paths: List<String> = emptyList()) {
        if (_gitBusy.value) return
        val api = requireApi("stage files") ?: return
        _gitBusy.value = true
        viewModelScope.launch {
            runCatching { api.gitStage(sessionId, paths) }
                .onSuccess { _diff.value = it; _diffError.value = null }
                .onFailure { repo.post("Stage failed: ${it.message}") }
            _gitBusy.value = false
        }
    }

    fun gitUnstage(paths: List<String> = emptyList()) {
        if (_gitBusy.value) return
        val api = requireApi("unstage files") ?: return
        _gitBusy.value = true
        viewModelScope.launch {
            runCatching { api.gitUnstage(sessionId, paths) }
                .onSuccess { _diff.value = it; _diffError.value = null }
                .onFailure { repo.post("Unstage failed: ${it.message}") }
            _gitBusy.value = false
        }
    }

    fun gitDiscard(path: String) {
        if (_gitBusy.value) return
        val api = requireApi("discard changes") ?: return
        _gitBusy.value = true
        viewModelScope.launch {
            runCatching { api.gitDiscard(sessionId, path) }
                .onSuccess {
                    _diff.value = it
                    _diffError.value = null
                    if (_patch.value?.path == path) _patch.value = null
                    _patchComments.update { list -> list.filterNot { c -> c.file == path } }
                    repo.post("Discarded $path")
                }
                .onFailure { repo.post("Discard failed: ${it.message}") }
            _gitBusy.value = false
        }
    }

    fun gitCommit(message: String, onCommitted: () -> Unit = {}) {
        val clean = message.trim()
        if (clean.isEmpty() || _gitBusy.value) return
        val api = requireApi("commit staged changes") ?: return
        _gitBusy.value = true
        viewModelScope.launch {
            runCatching { api.gitCommit(sessionId, clean) }
                .onSuccess { res ->
                    _patch.value = null
                    repo.post("Committed ${res.commitHash} — ${res.summary}")
                    onCommitted()
                    loadDiff()
                }
                .onFailure { repo.post("Commit failed: ${it.message}") }
            _gitBusy.value = false
        }
    }

    fun loadSubagents() {
        val api = api() ?: return
        viewModelScope.launch {
            runCatching { api.subagents(sessionId) }
                .onSuccess { _subagents.value = it; _subagentsError.value = null }
                .onFailure { _subagentsError.value = it.message }
        }
    }

    private val _outputs = MutableStateFlow<List<SessionOutput>?>(null)
    /** Files the agent produced; null until loaded. */
    val outputs: StateFlow<List<SessionOutput>?> = _outputs.asStateFlow()
    private val _outputsError = MutableStateFlow<String?>(null)
    val outputsError: StateFlow<String?> = _outputsError.asStateFlow()
    private val _downloads = MutableStateFlow<Map<String, OutputDownload>>(emptyMap())
    /** Download state per output path. */
    val downloads: StateFlow<Map<String, OutputDownload>> = _downloads.asStateFlow()

    fun loadOutputs() {
        val api = api() ?: return
        viewModelScope.launch {
            runCatching { api.outputs(sessionId) }
                .onSuccess { _outputs.value = it; _outputsError.value = null }
                .onFailure { _outputsError.value = it.message }
        }
    }

    /**
     * Downloads [output] into [dir] (the app cache, shared through the FileProvider) and calls
     * [onReady] with the local file. Reuses a finished download of the same file version.
     */
    fun downloadOutput(output: SessionOutput, dir: java.io.File, onReady: (java.io.File) -> Unit) {
        val key = output.path
        val current = _downloads.value[key]
        if (current is OutputDownload.Running) return
        if (current is OutputDownload.Done && current.file.exists() && current.file.length() == output.size) {
            onReady(current.file)
            return
        }
        val api = requireApi("download ${output.name}") ?: return
        viewModelScope.launch {
            _downloads.update { it + (key to OutputDownload.Running(0f)) }
            val sub = java.io.File(dir, sessionId.take(8) + "/" + Integer.toHexString(key.hashCode())).apply { mkdirs() }
            val dest = java.io.File(sub, output.name.replace('/', '_').ifBlank { "file" })
            runCatching {
                api.downloadOutput(sessionId, output.path, dest) { done, total ->
                    val f = if (total > 0) done.toFloat() / total else if (output.size > 0) done.toFloat() / output.size else -1f
                    _downloads.update { it + (key to OutputDownload.Running(f.coerceAtMost(1f))) }
                }
            }.onSuccess {
                _downloads.update { it + (key to OutputDownload.Done(dest)) }
                onReady(dest)
            }.onFailure { e ->
                if (e is CancellationException) throw e
                _downloads.update { it - key }
                repo.post("Couldn't download ${output.name}: ${e.message}")
            }
        }
    }

    override fun onCleared() {
        closeEventsSocket()
        if (repo.viewingSessionId == sessionId) repo.viewingSessionId = null
    }

    companion object {
        fun formatPromptWithComments(rawPrompt: String, comments: List<PatchComment>): String {
            if (comments.isEmpty()) return rawPrompt
            val lines = mutableListOf("Review comments on the current diff:")
            comments.forEach { c ->
                lines += "- `${c.file}:${c.line}`: ${c.text}"
                if (c.snippet.isNotBlank()) lines += "  `${c.snippet.trim()}`"
            }
            if (rawPrompt.isNotBlank()) {
                lines += ""
                lines += rawPrompt
            }
            return lines.joinToString("\n")
        }

        fun sliceDiff(unified: String, path: String): String? {
            val chunks = unified.split(Regex("(?m)^(?=diff --git )"))
            return chunks.firstOrNull { it.startsWith("diff --git") && (it.contains(" b/$path\n") || it.contains(" a/$path ")) }
        }
    }
}

sealed interface OutputDownload {
    /** [progress] in 0..1, or negative when the size is unknown. */
    data class Running(val progress: Float) : OutputDownload
    data class Done(val file: java.io.File) : OutputDownload
}
