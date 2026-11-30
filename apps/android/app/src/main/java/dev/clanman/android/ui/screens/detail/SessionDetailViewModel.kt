package dev.clanman.android.ui.screens.detail

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.clanman.android.data.model.ChatSnapshot
import dev.clanman.android.data.model.GitDiffSummary
import dev.clanman.android.data.model.GitFilePatch
import dev.clanman.android.data.model.ModelCatalog
import dev.clanman.android.data.model.SubagentInfo
import dev.clanman.android.data.model.UpdateSessionRequest
import dev.clanman.android.data.repo.ClanmanRepository
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlin.random.Random

enum class DetailTab(val label: String) { Chat("Chat"), Terminal("Terminal"), Changes("Changes"), Agents("Agents") }

class SessionDetailViewModel(val repo: ClanmanRepository, val sessionId: String) : ViewModel() {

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

    private val _subagents = MutableStateFlow<List<SubagentInfo>?>(null)
    val subagents: StateFlow<List<SubagentInfo>?> = _subagents.asStateFlow()
    private val _subagentsError = MutableStateFlow<String?>(null)
    val subagentsError: StateFlow<String?> = _subagentsError.asStateFlow()

    private val _catalog = MutableStateFlow<ModelCatalog?>(null)
    val catalog: StateFlow<ModelCatalog?> = _catalog.asStateFlow()
    private val _catalogLoading = MutableStateFlow(false)
    val catalogLoading: StateFlow<Boolean> = _catalogLoading.asStateFlow()

    val draft = MutableStateFlow("")

    private val _tab = MutableStateFlow(DetailTab.Chat)
    val tab: StateFlow<DetailTab> = _tab.asStateFlow()

    private var pollJob: Job? = null

    fun selectTab(t: DetailTab) {
        _tab.value = t
        when (t) {
            DetailTab.Changes -> if (_diff.value == null) loadDiff()
            DetailTab.Agents -> loadSubagents()
            else -> Unit
        }
    }

    /** Polls chat (and the Agents list when that tab is open) while the screen is visible. */
    fun setActive(active: Boolean) {
        pollJob?.cancel()
        pollJob = null
        repo.viewingSessionId = if (active) sessionId else null
        if (!active) return
        pollJob = viewModelScope.launch {
            var tick = 0
            while (isActive) {
                loadChat()
                if (_tab.value == DetailTab.Agents && tick % 2 == 0) loadSubagents()
                tick++
                val working = _chat.value?.isWorking == true || _pending.value.isNotEmpty()
                val base = repo.settings.value.pollSeconds * 1000L
                delay(if (working) minOf(base, 1500L) else base)
            }
        }
    }

    suspend fun loadChat() {
        val api = repo.api() ?: return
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
            }
            .onFailure { _chatError.value = it.message }
    }

    fun send(onSent: () -> Unit) {
        val text = draft.value.trim()
        if (text.isEmpty()) return
        val api = repo.api() ?: return
        draft.value = ""
        userTurnsAtSend = _chat.value?.turns?.count { it.role == "user" } ?: 0
        if (_chat.value?.isWorking != true) {
            _workingSince.value = System.currentTimeMillis()
            _workingSeed.value = Random.nextInt(10_000)
        }
        _pending.value = _pending.value + text
        onSent()
        viewModelScope.launch {
            runCatching { api.sendPrompt(sessionId, text) }
                .onSuccess {
                    delay(600)
                    loadChat()
                }
                .onFailure { e ->
                    _pending.value = _pending.value - text
                    if (draft.value.isEmpty()) draft.value = text
                    repo.post("Couldn't send: ${e.message}")
                }
            // Never leave a ghost bubble around if the transcript doesn't echo it.
            delay(30_000)
            _pending.value = _pending.value - text
        }
    }

    fun approve(yes: Boolean) {
        repo.session(sessionId)?.let { repo.approve(it, yes) }
        viewModelScope.launch { delay(700); loadChat() }
    }

    fun loadCatalog(force: Boolean = false) {
        viewModelScope.launch {
            _catalogLoading.value = true
            _catalog.value = repo.models(force) ?: _catalog.value
            _catalogLoading.value = false
        }
    }

    fun selectModel(req: UpdateSessionRequest) {
        repo.updateSession(sessionId, req, "Couldn't switch model")
        viewModelScope.launch { delay(800); loadChat() }
    }

    fun loadDiff() {
        val api = repo.api() ?: return
        viewModelScope.launch {
            _diffLoading.value = true
            runCatching { api.diff(sessionId) }
                .onSuccess { _diff.value = it; _diffError.value = null }
                .onFailure { _diffError.value = it.message }
            _diffLoading.value = false
        }
    }

    fun openPatch(path: String?) {
        if (path == null) {
            _patch.value = null
            return
        }
        val api = repo.api() ?: return
        _patch.value = GitFilePatch(path, "")
        viewModelScope.launch {
            runCatching { api.filePatch(sessionId, path) }
                .onSuccess { _patch.value = it }
                .onFailure { e ->
                    // Fall back to slicing the unified diff we already have.
                    val slice = _diff.value?.unifiedDiff?.let { sliceDiff(it, path) }
                    _patch.value = GitFilePatch(path, slice ?: "Couldn't load patch: ${e.message}")
                }
        }
    }

    fun loadSubagents() {
        val api = repo.api() ?: return
        viewModelScope.launch {
            runCatching { api.subagents(sessionId) }
                .onSuccess { _subagents.value = it; _subagentsError.value = null }
                .onFailure { _subagentsError.value = it.message }
        }
    }

    override fun onCleared() {
        if (repo.viewingSessionId == sessionId) repo.viewingSessionId = null
    }

    companion object {
        fun sliceDiff(unified: String, path: String): String? {
            val chunks = unified.split(Regex("(?m)^(?=diff --git )"))
            return chunks.firstOrNull { it.startsWith("diff --git") && (it.contains(" b/$path\n") || it.contains(" a/$path ")) }
        }
    }
}
