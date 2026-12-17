package dev.clanman.android.ui.screens.akort

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.AccountTree
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.Diamond
import androidx.compose.material.icons.outlined.Layers
import androidx.compose.material.icons.outlined.PlayArrow
import androidx.compose.material.icons.outlined.Refresh
import androidx.compose.material.icons.outlined.Tune
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Badge
import androidx.compose.material3.BadgedBox
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.NavigationBarItemDefaults
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import dev.akort.bridge.AccountDrainPolicy
import dev.akort.bridge.AccountLifecycleStatus
import dev.akort.bridge.AccountRecord
import dev.akort.bridge.AkortUiState
import dev.akort.bridge.CapabilitySupport
import dev.akort.bridge.EnvironmentTransport
import dev.akort.bridge.FailbackPolicy
import dev.akort.bridge.FallbackEntry
import dev.akort.bridge.FallbackPolicy
import dev.akort.bridge.HarnessCapabilityRow
import dev.akort.bridge.MissionRow
import dev.akort.bridge.NeedsYouItem
import dev.akort.bridge.NeedsYouOption
import dev.akort.bridge.SovereignMachine
import dev.akort.bridge.ThreadMessage
import dev.akort.bridge.TreeNodeRow
import dev.akort.theme.AgentState as AkortAgentState
import dev.akort.theme.AkortColors
import dev.akort.theme.AkortDimens
import dev.akort.theme.AkortTheme
import dev.akort.ui.AccountsScreen
import dev.akort.ui.InboxScreen
import dev.akort.ui.MissionsScreen
import dev.akort.ui.SettingsScreen
import dev.akort.ui.ThreadScreen
import dev.akort.ui.TreeOutlineScreen
import dev.clanman.android.data.api.ClanmanApi
import dev.clanman.android.data.model.AkortAccount
import dev.clanman.android.data.model.AkortAccountStatusRequest
import dev.clanman.android.data.model.AkortAgent
import dev.clanman.android.data.model.AkortAnswerRequest
import dev.clanman.android.data.model.AkortCreateMissionRequest
import dev.clanman.android.data.model.AkortCreateProjectRequest
import dev.clanman.android.data.model.AkortFallbackEntry as WireFallbackEntry
import dev.clanman.android.data.model.AkortFallbackPolicy as WireFallbackPolicy
import dev.clanman.android.data.model.AkortHarness
import dev.clanman.android.data.model.AkortMission
import dev.clanman.android.data.model.AkortMissionDetail
import dev.clanman.android.data.model.AkortOverview
import dev.clanman.android.data.model.AkortRequest
import dev.clanman.android.data.model.AkortStatus
import dev.clanman.android.data.model.AkortTranscript
import dev.clanman.android.data.model.Host
import dev.clanman.android.data.repo.ClanmanRepository
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Locale

private enum class AkortTab(val label: String, val icon: ImageVector, val tag: String) {
    Missions("Missions", Icons.Outlined.Layers, "clanman.akort.missions"),
    Tree("Tree", Icons.Outlined.AccountTree, "clanman.akort.tree"),
    NeedsYou("Needs you", Icons.Outlined.Diamond, "clanman.akort.inbox"),
    Settings("Settings", Icons.Outlined.Tune, "clanman.akort.settings"),
}

private val timeFormat = DateTimeFormatter.ofPattern("HH:mm", Locale.getDefault()).withZone(ZoneId.systemDefault())

private fun shortRev(rev: String?): String = rev?.take(8) ?: "—"

private fun agentState(raw: String): AkortAgentState = when (raw.lowercase()) {
    "running" -> AkortAgentState.Running
    "waiting" -> AkortAgentState.Waiting
    "needs_you", "needsyou" -> AkortAgentState.NeedsYou
    "queued" -> AkortAgentState.Queued
    "done" -> AkortAgentState.Done
    "failed" -> AkortAgentState.Failed
    "stopped" -> AkortAgentState.Stopped
    else -> AkortAgentState.Waiting
}

private fun missionState(m: AkortMission): AkortAgentState {
    val c = m.counts
    return when {
        c.needsYou > 0 -> AkortAgentState.NeedsYou
        c.running > 0 -> AkortAgentState.Running
        c.waiting > 0 -> AkortAgentState.Waiting
        c.queued > 0 -> AkortAgentState.Queued
        c.failed > 0 -> AkortAgentState.Failed
        c.done > 0 -> AkortAgentState.Done
        c.stopped > 0 -> AkortAgentState.Stopped
        else -> AkortAgentState.Waiting
    }
}

private fun projectLabel(o: AkortOverview, projectId: String): String {
    val p = o.projects.firstOrNull { it.id == projectId }
    return p?.workspacePath?.trimEnd('/')?.substringAfterLast('/')?.ifBlank { null }
        ?: p?.name?.ifBlank { null }
        ?: projectId
}

private fun timeLabel(at: String?): String = runCatching {
    timeFormat.format(Instant.parse(at))
}.getOrDefault("")

private fun toMissionRows(o: AkortOverview, hostName: String): List<MissionRow> =
    o.missions.filterNot { it.archived }.map { m ->
        val c = m.counts
        MissionRow(
            id = m.id,
            project = projectLabel(o, m.projectId),
            title = m.title.ifBlank { m.id },
            hostBadge = hostName,
            state = missionState(m),
            overlay = null,
            activeAgentCount = (c.running + c.waiting + c.needsYou + c.queued).toInt(),
            updatedLabel = if (c.running + c.waiting + c.queued > 0) "${c.running + c.waiting + c.queued} live" else "${c.done} done",
            rootThreadId = "thread-${m.rootId}",
        )
    }

private fun toTreeNodes(detail: AkortMissionDetail?): List<TreeNodeRow> =
    detail?.agents.orEmpty().map { a: AkortAgent ->
        TreeNodeRow(
            id = a.id,
            parentId = a.parentId,
            missionId = detail?.mission?.id.orEmpty(),
            title = a.title.ifBlank { a.id },
            roleLabel = a.role,
            depth = a.depth,
            state = agentState(a.state),
            overlay = null,
            foldedCount = a.childCount.toInt(),
            hasBlockingDescendant = a.childCount > 0 && a.state == "needs_you",
            threadId = a.threadId,
        )
    }

private fun toThreadMessages(transcript: AkortTranscript?): List<ThreadMessage> =
    transcript?.items.orEmpty().map { it ->
        ThreadMessage(
            id = it.ordinal.toString(),
            author = when (it.author) {
                null, "", "you" -> "You"
                else -> it.author
            },
            roleBadge = it.kind,
            body = it.text,
            timestamp = timeLabel(it.at),
            isDecision = it.kind == "handoff" || it.kind == "approval",
            isError = it.kind == "marker" && it.text.contains("fail", ignoreCase = true),
        )
    }

private fun needsYouOptions(r: AkortRequest): List<NeedsYouOption> =
    if (r.options.isNotEmpty()) {
        r.options.map { NeedsYouOption(it.key, it.label.ifBlank { it.key }, false) }
    } else {
        listOf(
            NeedsYouOption("allow_once", "Allow once", true),
            NeedsYouOption("allow_scope", "Always allow", false),
            NeedsYouOption("deny", "Deny", false),
        )
    }

private fun toNeedsYouItems(o: AkortOverview, hostName: String): List<NeedsYouItem> =
    o.requests.map { r ->
        val mission = o.missions.firstOrNull { it.id == r.missionId }
        val lines = r.summary.trim().lines()
        NeedsYouItem(
            requestId = r.id,
            project = mission?.let { projectLabel(o, it.projectId) } ?: "Akort",
            mission = r.missionTitle ?: mission?.title ?: "",
            agent = r.agentTitle ?: "",
            machine = hostName,
            ageLabel = r.kind,
            isBlocking = r.blocking,
            title = lines.firstOrNull().orEmpty().ifBlank { r.kind },
            evidenceSummary = lines.drop(1).joinToString("\n"),
            options = needsYouOptions(r),
        )
    }

private fun toMachines(hosts: List<Host>, currentHostId: String?, connected: Boolean, activeRoots: Int): List<SovereignMachine> =
    hosts.map { h ->
        val connect = h.connectId != null
        SovereignMachine(
            id = h.id,
            name = h.name,
            transport = if (connect) EnvironmentTransport.SelfHostedRelay else EnvironmentTransport.Tailscale,
            latencyMs = 0,
            lastContact = if (h.id == currentHostId && connected) "now" else "—",
            loadSummary = if (h.id == currentHostId) {
                if (connected) "akortd connected" else "akortd offline"
            } else {
                "managed through Clanman"
            },
            activeRoots = if (h.id == currentHostId) activeRoots else 0,
            staleInterval = "15s",
            isConnected = h.id == currentHostId && connected,
            isCurrent = h.id == currentHostId,
        )
    }

private fun toCapabilities(o: AkortOverview): List<HarnessCapabilityRow> =
    o.harnesses.map { h ->
        val connected = h.connected
        HarnessCapabilityRow(
            id = h.key,
            name = h.label.ifBlank { h.key },
            statusLabel = if (connected) "Connected" else "Disabled",
            fields = List(HarnessCapabilityRow.orderedColumns.size) {
                if (connected) CapabilitySupport.Supported else CapabilitySupport.Unknown
            },
        )
    }

private fun accountStatus(raw: String): AccountLifecycleStatus = when (raw.lowercase()) {
    "draining" -> AccountLifecycleStatus.Draining
    "cooldown" -> AccountLifecycleStatus.Cooldown
    "disabled" -> AccountLifecycleStatus.Disabled
    "disconnected" -> AccountLifecycleStatus.Disconnected
    else -> AccountLifecycleStatus.Active
}

private fun toAccountRecords(accounts: List<AkortAccount>, harnesses: List<AkortHarness>): List<AccountRecord> =
    accounts.map { a ->
        val slots = if (a.slotsUsed != null && a.slotsTotal != null) "${a.slotsUsed}/${a.slotsTotal} slots" else ""
        AccountRecord(
            id = a.id,
            harnessId = a.harness,
            harnessName = harnesses.firstOrNull { it.key == a.harness }?.label?.ifBlank { a.harness } ?: a.harness,
            label = a.label.ifBlank { a.id },
            status = accountStatus(a.status),
            activePins = a.activePins.toInt(),
            pinGeneration = 0,
            headroomSummary = listOfNotNull(slots.ifBlank { null }, a.health).joinToString(" · ").ifBlank { "—" },
            resetFiveHour = runCatching { timeFormat.format(Instant.parse(a.resetAt.orEmpty())) }.getOrDefault("no reset window"),
            resetWeekly = "—",
            sampleAge = runCatching { timeFormat.format(Instant.parse(a.measuredAt.orEmpty())) }.getOrDefault("—"),
        )
    }

private fun failbackFromWire(raw: String): FailbackPolicy = when (raw) {
    "next_turn" -> FailbackPolicy.NextTurn
    "manual" -> FailbackPolicy.Manual
    else -> FailbackPolicy.NewAgentsImmediately
}

private fun failbackToWire(p: FailbackPolicy): String = when (p) {
    FailbackPolicy.NextTurn -> "next_turn"
    FailbackPolicy.Manual -> "manual"
    FailbackPolicy.NewAgentsImmediately -> "new_agents_immediately"
}

private fun toFallbackPolicy(w: WireFallbackPolicy?): FallbackPolicy? = w?.let { p ->
    FallbackPolicy(
        scopeLabel = p.scopeLabel.ifBlank { "Route defaults" },
        revision = p.revision,
        entries = p.entries.map {
            FallbackEntry(
                id = it.id,
                harnessId = it.harness,
                harnessDisplay = it.harnessDisplay.ifBlank { it.harness },
                model = it.model,
                effort = it.effort,
                poolLabel = it.poolLabel,
            )
        },
        onMacroQuota = p.onMacroQuota,
        onProviderOutageAfterSecs = p.onProviderOutageAfterSecs?.toInt(),
        onModelError = p.onModelError,
        onOfflineUseLocal = p.onOfflineUseLocal,
        failbackPolicy = failbackFromWire(p.failbackPolicy),
    )
}

private fun toWireFallback(p: FallbackPolicy): WireFallbackPolicy = WireFallbackPolicy(
    scopeLabel = p.scopeLabel,
    revision = p.revision,
    entries = p.entries.map {
        WireFallbackEntry(
            id = it.id,
            harness = it.harnessId,
            harnessDisplay = it.harnessDisplay,
            model = it.model,
            effort = it.effort,
            poolLabel = it.poolLabel,
        )
    },
    onMacroQuota = p.onMacroQuota,
    onProviderOutageAfterSecs = p.onProviderOutageAfterSecs?.toLong(),
    onModelError = p.onModelError,
    onOfflineUseLocal = p.onOfflineUseLocal,
    failbackPolicy = failbackToWire(p.failbackPolicy),
)

@Composable
fun AkortInterfaceScreen(repo: ClanmanRepository) {
    val host by repo.currentHost.collectAsState()
    val hosts by repo.hosts.collectAsState()
    val scope = rememberCoroutineScope()

    var overview by remember { mutableStateOf<AkortOverview?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var detail by remember { mutableStateOf<AkortMissionDetail?>(null) }
    var transcript by remember { mutableStateOf<AkortTranscript?>(null) }
    var accounts by remember { mutableStateOf<List<AkortAccount>>(emptyList()) }
    var fallback by remember { mutableStateOf<WireFallbackPolicy?>(null) }
    var drafts by remember { mutableStateOf<Map<String, String>>(emptyMap()) }
    var tick by remember { mutableStateOf(0) }
    var tab by rememberSaveable { mutableStateOf(AkortTab.Missions) }
    var showAccounts by rememberSaveable { mutableStateOf(false) }
    var openMissionId by rememberSaveable { mutableStateOf<String?>(null) }
    var openThreadId by rememberSaveable { mutableStateOf<String?>(null) }
    var selectedMissionId by rememberSaveable { mutableStateOf<String?>(null) }
    var showNewMission by remember { mutableStateOf(false) }
    var steerTarget by remember { mutableStateOf<Pair<String, String>?>(null) }
    var starting by remember { mutableStateOf(false) }
    var loadedOnce by remember { mutableStateOf(false) }

    fun api(): ClanmanApi? = repo.api()

    suspend fun load() {
        val a = api() ?: return
        overview = runCatching { a.akortOverview() }
            .onSuccess { error = null }
            .onFailure { error = it.message }
            .getOrElse { overview ?: AkortOverview() }
        val o = overview ?: return
        val detailId = selectedMissionId ?: o.missions.firstOrNull { !it.archived }?.id
        if (detailId != null) {
            runCatching { a.akortMission(detailId) }.onSuccess { detail = it }
        }
        val thread = openThreadId
        if (thread != null) {
            runCatching { a.akortTranscript(thread) }.onSuccess { transcript = it }
        }
        runCatching { a.akortAccounts() }.onSuccess { accounts = it }
        runCatching { a.akortFallback() }.onSuccess { fallback = it }
        loadedOnce = true
    }

    fun act(label: String, block: suspend ClanmanApi.() -> Unit) {
        val a = api() ?: return
        scope.launch {
            val res = runCatching { a.block() }
            res.onSuccess { repo.post(label) }
                .onFailure { repo.post("akort: ${it.message}") }
            load()
            tick++
        }
    }

    val lifecycle = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(host?.id, tick, openThreadId, selectedMissionId, lifecycle) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            while (true) {
                load()
                delay(3_000)
            }
        }
    }
    LaunchedEffect(host?.id) {
        detail = null
        transcript = null
        openMissionId = null
        openThreadId = null
        selectedMissionId = null
        overview = null
        loadedOnce = false
        tick++
    }

    val o = overview
    val missionRows = o?.let { toMissionRows(it, host?.name ?: "computer") }.orEmpty()
    val openMission = missionRows.firstOrNull { it.id == openMissionId }
    val viewingMission = openThreadId?.let { tid ->
        openMission?.copy(rootThreadId = tid)
            ?: missionRows.firstOrNull { it.rootThreadId == tid }
    }
    val messagesByThread = openThreadId?.let { mapOf(it to toThreadMessages(transcript)) }.orEmpty()
    val fallbackUi = toFallbackPolicy(fallback)
    val uiState = AkortUiState(
        missions = missionRows,
        treeNodes = toTreeNodes(detail),
        messagesByThread = messagesByThread,
        needsYouItems = o?.let { toNeedsYouItems(it, host?.name ?: "computer") }.orEmpty(),
        machines = toMachines(hosts, host?.id, o?.status?.connected == true, missionRows.count { it.activeAgentCount > 0 }),
        capabilities = o?.let { toCapabilities(it) }.orEmpty(),
        accounts = toAccountRecords(accounts, o?.harnesses.orEmpty()),
        fallbackPolicy = fallbackUi,
        draftsByThread = drafts,
        pendingOutbox = emptyList(),
    )

    fun answerRequest(requestId: String, answer: String) {
        val req = o?.requests?.firstOrNull { it.id == requestId } ?: return
        val trimmed = answer.trim()
        if (trimmed.isEmpty()) return
        val optionMatch = req.options.firstOrNull { it.key == trimmed || it.label == trimmed }
        val lower = trimmed.lowercase()
        val approvalFromLabel = when (lower) {
            "allow_once", "allow once", "approve" -> "allow_once"
            "allow_scope", "always allow", "always", "always approve" -> "allow_scope"
            "deny", "reject" -> "deny"
            else -> null
        }
        val optionKey = (optionMatch?.key ?: trimmed).takeIf {
            it in setOf("allow_once", "allow_scope", "deny") && approvalFromLabel != null
        }
        val reqBody = when {
            req.options.isNotEmpty() && optionMatch != null -> AkortAnswerRequest(optionKey = optionMatch.key)
            approvalFromLabel != null -> AkortAnswerRequest(approval = approvalFromLabel)
            optionKey != null -> AkortAnswerRequest(optionKey = optionKey)
            else -> AkortAnswerRequest(optionKey = trimmed)
        }
        act("Answered") { akortAnswer(requestId, reqBody) }
    }

    BackHandler(enabled = openThreadId != null || showAccounts) {
        when {
            openThreadId != null -> {
                openThreadId = null
                transcript = null
            }
            showAccounts -> showAccounts = false
        }
    }

    AkortTheme {
        Box(Modifier.fillMaxSize().background(AkortColors.Bg), contentAlignment = Alignment.TopCenter) {
            Column(Modifier.fillMaxHeight().widthIn(max = 860.dp).fillMaxWidth()) {
                AkortStatusBar(
                    status = o?.status ?: AkortStatus(),
                    error = error ?: o?.status?.lastError,
                    starting = starting,
                    onRefresh = { tick++ },
                    onStart = {
                        val a = api()
                        if (a != null) {
                            starting = true
                            scope.launch {
                                runCatching { a.akortStart() }
                                    .onSuccess { repo.post("Akort started") }
                                    .onFailure { repo.post("akort: ${it.message}") }
                                starting = false
                                load()
                                tick++
                            }
                        }
                    },
                )
                Box(Modifier.weight(1f).fillMaxWidth()) {
                    when {
                        viewingMission != null && openThreadId != null -> ThreadScreen(
                            state = uiState,
                            mission = viewingMission,
                            onBack = {
                                openThreadId = null
                                transcript = null
                            },
                            onDraftChange = { value ->
                                openThreadId?.let { tid -> drafts = drafts + (tid to value) }
                            },
                            onQueueMessage = { text ->
                                val tid = openThreadId ?: return@ThreadScreen
                                drafts = drafts + (tid to "")
                                act("Sent") { akortMessage(tid, text) }
                            },
                            onResumeAll = {},
                            onDismissRecovery = {},
                            onSteerMessage = { text ->
                                val tid = openThreadId ?: return@ThreadScreen
                                drafts = drafts + (tid to "")
                                act("Steered") { akortMessage(tid, text) }
                            },
                            onStopAgent = {
                                val root = (detail?.takeIf { it.mission.id == openMissionId })
                                    ?.agents?.firstOrNull { it.parentId == null }?.id
                                    ?: detail?.takeIf { it.mission.id == openMissionId }?.mission?.rootId
                                if (root != null) act("Stopped") { akortAgentAction(root, "stop") }
                            },
                        )
                        showAccounts -> AccountsScreen(
                            state = uiState,
                            onBack = { showAccounts = false },
                            onUpdateAccountStatus = { harnessId, accountId, status, drainPolicy ->
                                val wireStatus = status.name.lowercase()
                                val drain = if (drainPolicy == AccountDrainPolicy.ForceMigratePins) "force_migrate_pins" else "keep_pins"
                                act("Account updated") {
                                    akortSetAccountStatus(accountId, AkortAccountStatusRequest(wireStatus, drain))
                                }
                            },
                            onSaveFallbackPolicy = { policy ->
                                act("Route defaults saved") { akortSetFallback(toWireFallback(policy)) }
                            },
                        )
                        else -> when (tab) {
                            AkortTab.Missions -> MissionsScreen(
                                state = uiState,
                                onOpenMission = { m ->
                                    selectedMissionId = m.id
                                    detail = null
                                    transcript = null
                                    openMissionId = m.id
                                    openThreadId = m.rootThreadId
                                    tick++
                                },
                                onOpenNeedsYou = { tab = AkortTab.NeedsYou },
                                onResumeAll = {},
                                onDismissRecovery = {},
                                onNewMission = { showNewMission = true },
                            )
                            AkortTab.Tree -> TreeOutlineScreen(
                                state = uiState,
                                onOpenThread = {
                                    val first = missionRows.firstOrNull()
                                    if (first != null) {
                                        openMissionId = first.id
                                        openThreadId = first.rootThreadId
                                        tick++
                                    }
                                },
                                onOpenThreadOf = { threadId ->
                                    val mission = missionRows.firstOrNull { it.rootThreadId == threadId }
                                        ?: missionRows.firstOrNull { it.id == selectedMissionId }
                                        ?: missionRows.firstOrNull()
                                    if (mission != null) {
                                        selectedMissionId = mission.id
                                        openMissionId = mission.id
                                        openThreadId = threadId
                                        tick++
                                    }
                                },
                                onStopAgent = { id -> act("Stopped") { akortAgentAction(id, "stop") } },
                                onSteerAgent = { id ->
                                    val node = uiState.treeNodes.firstOrNull { it.id == id }
                                    steerTarget = id to (node?.threadId.orEmpty())
                                },
                            )
                            AkortTab.NeedsYou -> InboxScreen(
                                state = uiState,
                                onSubmitAnswer = { requestId, answer -> answerRequest(requestId, answer) },
                            )
                            AkortTab.Settings -> SettingsScreen(
                                state = uiState,
                                onOpenAccounts = { showAccounts = true },
                                onPairMachine = { repo.post("Pair machines from the computer's akortd for now") },
                                onRevokeMachine = { repo.post("Machine management isn't wired to Clanman yet") },
                            )
                        }
                    }
                    if (o == null && !loadedOnce) {
                        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                            CircularProgressIndicator(color = AkortColors.Primary)
                        }
                    }
                }
                if (openThreadId == null && !showAccounts) {
                    NavigationBar(
                        modifier = Modifier.height(AkortDimens.NavBarHeight),
                        containerColor = AkortColors.Nav,
                        tonalElevation = 0.dp,
                    ) {
                        AkortTab.entries.forEach { item ->
                            val selected = tab == item
                            val unresolved = uiState.needsYouItems.count { it.desktopOutcome == null }
                            NavigationBarItem(
                                selected = selected,
                                onClick = { tab = item },
                                icon = {
                                    if (item == AkortTab.NeedsYou && unresolved > 0) {
                                        BadgedBox(badge = {
                                            Badge(containerColor = AkortColors.StateNeedsYou, contentColor = AkortColors.Bg) {
                                                Text(unresolved.toString())
                                            }
                                        }) { Icon(item.icon, item.label) }
                                    } else {
                                        Icon(item.icon, item.label)
                                    }
                                },
                                label = { Text(item.label, fontSize = 11.sp, maxLines = 1) },
                                colors = NavigationBarItemDefaults.colors(
                                    selectedIconColor = AkortColors.Ink,
                                    selectedTextColor = AkortColors.Ink,
                                    unselectedIconColor = AkortColors.Muted,
                                    unselectedTextColor = AkortColors.Muted,
                                    indicatorColor = AkortColors.Tint,
                                ),
                            )
                        }
                    }
                }
            }
        }
    }

    if (showNewMission && o != null) {
        NewMissionDialog(
            overview = o,
            onDismiss = { showNewMission = false },
            onAddProject = { path ->
                act("Project added") { akortCreateProject(AkortCreateProjectRequest(path)) }
            },
            onLaunch = { req ->
                showNewMission = false
                act("Mission launched") { akortCreateMission(req) }
            },
        )
    }

    steerTarget?.let { (agentId, threadId) ->
        SteerDialog(
            agentId = agentId,
            onDismiss = { steerTarget = null },
            onSend = { text ->
                steerTarget = null
                if (threadId.isNotBlank()) {
                    act("Sent") { akortMessage(threadId, text) }
                }
            },
        )
    }
}

@Composable
private fun AkortStatusBar(
    status: AkortStatus,
    error: String?,
    starting: Boolean,
    onRefresh: () -> Unit,
    onStart: () -> Unit,
) {
    val connected = status.connected
    val dot = when {
        !status.enabled -> AkortColors.Disabled
        connected -> AkortColors.StateRunning
        status.buildingRev != null -> AkortColors.StateQueued
        else -> AkortColors.StateFailed
    }
    val label = when {
        !status.enabled -> "Akort is disabled on this computer"
        connected -> "akortd connected · ${shortRev(status.runningRev)}"
        status.buildingRev != null -> "Building akortd ${shortRev(status.buildingRev)}…"
        else -> "akortd not running"
    }
    Column(Modifier.fillMaxWidth().background(AkortColors.Nav)) {
        Row(
            Modifier.fillMaxWidth().height(44.dp).padding(horizontal = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Box(Modifier.size(8.dp).background(dot, RoundedCornerShape(4.dp)))
            Column(Modifier.weight(1f)) {
                Text(label, color = AkortColors.Ink, fontSize = 13.sp, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                val sub = error
                    ?: status.pendingRev?.let { "Update ${shortRev(it)} applies when agents are idle" }
                    ?: if (status.autoUpdate) "Tracking ${shortRev(status.upstreamRev)}" else "Auto-update off"
                if (sub.isNotBlank()) {
                    Text(sub, color = if (error != null) AkortColors.Danger else AkortColors.Muted, fontSize = 11.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
            if (!connected && status.enabled) {
                Button(
                    onClick = onStart,
                    enabled = !starting,
                    modifier = Modifier.heightIn(min = 32.dp),
                    shape = RoundedCornerShape(10.dp),
                    colors = ButtonDefaults.buttonColors(containerColor = AkortColors.Primary, contentColor = AkortColors.OnPrimary),
                ) {
                    if (starting) {
                        CircularProgressIndicator(Modifier.size(14.dp), color = AkortColors.OnPrimary, strokeWidth = 2.dp)
                    } else {
                        Icon(Icons.Outlined.PlayArrow, null, modifier = Modifier.size(16.dp))
                        Spacer(Modifier.width(4.dp))
                        Text("Start Akort", fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
                    }
                }
            }
            IconButton(onClick = onRefresh) {
                Icon(Icons.Outlined.Refresh, "Refresh", tint = AkortColors.Muted, modifier = Modifier.size(18.dp))
            }
        }
        Box(Modifier.fillMaxWidth().height(1.dp).background(AkortColors.Hairline))
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun NewMissionDialog(
    overview: AkortOverview,
    onDismiss: () -> Unit,
    onAddProject: (String) -> Unit,
    onLaunch: (AkortCreateMissionRequest) -> Unit,
) {
    val c = AkortColors
    var projectId by remember { mutableStateOf(overview.projects.firstOrNull()?.id) }
    var newProject by remember { mutableStateOf("") }
    var goal by remember { mutableStateOf("") }
    var harness by remember { mutableStateOf(overview.defaults.coordinatorHarness ?: overview.harnesses.firstOrNull { it.key == "claude" }?.key ?: overview.harnesses.firstOrNull()?.key) }
    var model by remember { mutableStateOf(overview.defaults.coordinatorModel) }
    var fullAccess by remember { mutableStateOf(false) }
    var isolated by remember { mutableStateOf(false) }
    val models = overview.harnesses.firstOrNull { it.key == harness }?.models.orEmpty()

    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = c.Palette,
        title = { Text("New Akort mission", color = c.Ink) },
        text = {
            Column(
                Modifier.heightIn(max = 520.dp).verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Text("Project", color = c.Muted, fontSize = 12.sp)
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    overview.projects.forEach { p ->
                        val label = p.workspacePath?.trimEnd('/')?.substringAfterLast('/')?.ifBlank { null } ?: p.name.ifBlank { p.id }
                        FilterChip(
                            selected = projectId == p.id,
                            onClick = { projectId = p.id },
                            label = { Text(label, maxLines = 1) },
                            colors = FilterChipDefaults.filterChipColors(selectedContainerColor = c.Tint, selectedLabelColor = c.Ink, labelColor = c.Muted, containerColor = c.Panel),
                        )
                    }
                }
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedTextField(
                        value = newProject,
                        onValueChange = { newProject = it },
                        modifier = Modifier.weight(1f),
                        singleLine = true,
                        placeholder = { Text("/path/on/computer", color = c.Muted, fontSize = 12.sp) },
                        textStyle = MaterialTheme.typography.labelSmall.copy(color = c.Ink),
                        colors = OutlinedTextFieldDefaults.colors(focusedBorderColor = c.Focus, unfocusedBorderColor = c.Line, focusedTextColor = c.Ink, unfocusedTextColor = c.Ink, focusedContainerColor = c.Panel, unfocusedContainerColor = c.Panel),
                    )
                    TextButton(onClick = {
                        val path = newProject.trim()
                        if (path.isNotEmpty()) {
                            newProject = ""
                            onAddProject(path)
                        }
                    }) { Text("Add project", color = c.Accent) }
                }
                Text("Coordinator", color = c.Muted, fontSize = 12.sp)
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    overview.harnesses.forEach { h ->
                        FilterChip(
                            selected = harness == h.key,
                            onClick = { harness = h.key; model = overview.defaults.coordinatorModel.takeIf { h.key == overview.defaults.coordinatorHarness } },
                            label = { Text(h.label.ifBlank { h.key }) },
                            colors = FilterChipDefaults.filterChipColors(selectedContainerColor = c.Tint, selectedLabelColor = c.Ink, labelColor = c.Muted, containerColor = c.Panel),
                        )
                    }
                }
                if (models.isNotEmpty()) {
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        models.forEach { m ->
                            FilterChip(
                                selected = model == m.key,
                                onClick = { model = m.key },
                                label = { Text(m.label.ifBlank { m.key }, maxLines = 1) },
                                colors = FilterChipDefaults.filterChipColors(selectedContainerColor = c.Tint, selectedLabelColor = c.Ink, labelColor = c.Muted, containerColor = c.Panel),
                            )
                        }
                    }
                }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text("Full access (no approvals)", color = c.Ink, fontSize = 13.sp, modifier = Modifier.weight(1f))
                    Switch(checked = fullAccess, onCheckedChange = { fullAccess = it })
                }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text("Worktree per lane", color = c.Ink, fontSize = 13.sp, modifier = Modifier.weight(1f))
                    Switch(checked = isolated, onCheckedChange = { isolated = it })
                }
                OutlinedTextField(
                    value = goal,
                    onValueChange = { goal = it },
                    modifier = Modifier.fillMaxWidth(),
                    minLines = 3,
                    placeholder = { Text("What should the coordinator get done?", color = c.Muted) },
                    textStyle = MaterialTheme.typography.bodyMedium.copy(color = c.Ink),
                    colors = OutlinedTextFieldDefaults.colors(focusedBorderColor = c.Focus, unfocusedBorderColor = c.Line, focusedTextColor = c.Ink, unfocusedTextColor = c.Ink, focusedContainerColor = c.Composer, unfocusedContainerColor = c.Composer),
                )
            }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel", color = c.Muted) } },
        confirmButton = {
            Button(
                enabled = projectId != null && goal.isNotBlank(),
                onClick = {
                    val pid = projectId ?: return@Button
                    onLaunch(
                        AkortCreateMissionRequest(
                            projectId = pid,
                            goal = goal.trim(),
                            harness = harness,
                            model = model,
                            fullAccess = fullAccess,
                            isolatedWorktrees = isolated,
                        ),
                    )
                },
                colors = ButtonDefaults.buttonColors(containerColor = c.Primary, contentColor = c.OnPrimary),
            ) { Text("Launch") }
        },
    )
}

@Composable
private fun SteerDialog(agentId: String, onDismiss: () -> Unit, onSend: (String) -> Unit) {
    val c = AkortColors
    var text by remember { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = c.Palette,
        title = { Text("Steer $agentId", color = c.Ink) },
        text = {
            OutlinedTextField(
                value = text,
                onValueChange = { text = it },
                modifier = Modifier.fillMaxWidth(),
                minLines = 2,
                placeholder = { Text("Message for this agent…", color = c.Muted) },
                textStyle = MaterialTheme.typography.bodyMedium.copy(color = c.Ink),
                colors = OutlinedTextFieldDefaults.colors(focusedBorderColor = c.Focus, unfocusedBorderColor = c.Line, focusedTextColor = c.Ink, unfocusedTextColor = c.Ink, focusedContainerColor = c.Composer, unfocusedContainerColor = c.Composer),
            )
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel", color = c.Muted) } },
        confirmButton = {
            Button(
                enabled = text.isNotBlank(),
                onClick = { onSend(text.trim()) },
                colors = ButtonDefaults.buttonColors(containerColor = c.Primary, contentColor = c.OnPrimary),
            ) { Text("Send") }
        },
    )
}
