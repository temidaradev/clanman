package dev.clanman.android.ui.screens.akort

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.ArrowUpward
import androidx.compose.material.icons.outlined.Hub
import androidx.compose.material.icons.outlined.PlayArrow
import androidx.compose.material.icons.outlined.Refresh
import androidx.compose.material.icons.outlined.RocketLaunch
import androidx.compose.material.icons.outlined.Stop
import androidx.compose.material3.Text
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
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import dev.clanman.android.data.api.ClanmanApi
import dev.clanman.android.data.model.AkortAgent
import dev.clanman.android.data.model.AkortAnswerRequest
import dev.clanman.android.data.model.AkortCreateMissionRequest
import dev.clanman.android.data.model.AkortCreateProjectRequest
import dev.clanman.android.data.model.AkortHarness
import dev.clanman.android.data.model.AkortMissionDetail
import dev.clanman.android.data.model.AkortOverview
import dev.clanman.android.data.model.AkortSpawnRequest
import dev.clanman.android.data.model.AkortTranscript
import dev.clanman.android.data.repo.ClanmanRepository
import dev.clanman.android.ui.components.Badge
import dev.clanman.android.ui.components.BadgeTone
import dev.clanman.android.ui.components.ButtonKind
import dev.clanman.android.ui.components.ClanButton
import dev.clanman.android.ui.components.ClanCard
import dev.clanman.android.ui.components.ClanIconButton
import dev.clanman.android.ui.components.ClanSwitch
import dev.clanman.android.ui.components.ClanTextField
import dev.clanman.android.ui.components.Dot
import dev.clanman.android.ui.components.EmptyState
import dev.clanman.android.ui.components.SectionLabel
import dev.clanman.android.ui.components.SelectablePill
import dev.clanman.android.ui.theme.Clan
import dev.clanman.android.ui.theme.ClanType
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

private val SPAWN_ROLES = listOf("lead", "implementer", "researcher", "reviewer", "tester")

@Composable
private fun stateColor(state: String): Color {
    val c = Clan.colors
    return when (state) {
        "running" -> c.green
        "waiting", "queued" -> c.cyan
        "needs_you" -> c.yellow
        "failed" -> c.red
        "done" -> c.textMuted
        else -> c.textFaint
    }
}

private fun short(rev: String?) = rev?.take(8) ?: "—"

/**
 * Akort: missions on the host's akortd (supervised by clanmand). Launch a mission with a
 * coordinator route, watch the agent tree, read and steer agents, delegate children
 * (agy, codex, opencode → DeepSeek…), and answer approvals.
 */
@Composable
fun AkortScreen(repo: ClanmanRepository) {
    val c = Clan.colors
    val host by repo.currentHost.collectAsState()
    val scope = rememberCoroutineScope()

    var overview by remember { mutableStateOf<AkortOverview?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var missionId by rememberSaveable { mutableStateOf<String?>(null) }
    var detail by remember { mutableStateOf<AkortMissionDetail?>(null) }
    var agentId by rememberSaveable { mutableStateOf<String?>(null) }
    var transcript by remember { mutableStateOf<AkortTranscript?>(null) }
    var tick by remember { mutableStateOf(0) }

    fun api(): ClanmanApi? = repo.api()

    suspend fun load() {
        val a = api() ?: return
        runCatching { a.akortOverview() }
            .onSuccess { overview = it; error = null }
            .onFailure { error = it.message }
        missionId?.let { id -> runCatching { a.akortMission(id) }.onSuccess { detail = it } }
        val thread = detail?.agents?.firstOrNull { it.id == agentId }?.threadId
        if (thread != null) runCatching { a.akortTranscript(thread) }.onSuccess { transcript = it }
    }

    fun act(label: String, block: suspend ClanmanApi.() -> Unit) {
        val a = api() ?: return
        scope.launch {
            runCatching { a.block() }
                .onSuccess { repo.post(label) }
                .onFailure { repo.post("akortd: ${it.message}") }
            tick++
        }
    }

    val lifecycle = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(host?.id, missionId, agentId, tick, lifecycle) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            while (true) {
                load()
                delay(3_000)
            }
        }
    }

    BackHandler(enabled = missionId != null) {
        if (agentId != null) {
            agentId = null
            transcript = null
        } else {
            missionId = null
            detail = null
        }
    }

    Column(Modifier.fillMaxSize().background(c.canvas).imePadding()) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 10.dp), verticalAlignment = Alignment.CenterVertically) {
            if (missionId != null) {
                ClanIconButton(Icons.AutoMirrored.Outlined.ArrowBack, "Back", onClick = {
                    if (agentId != null) {
                        agentId = null
                        transcript = null
                    } else {
                        missionId = null
                        detail = null
                    }
                })
                Spacer(Modifier.width(4.dp))
            } else {
                Spacer(Modifier.width(8.dp))
            }
            val title = when {
                agentId != null -> detail?.agents?.firstOrNull { it.id == agentId }?.let { "${it.role} · ${it.title}" } ?: "Agent"
                missionId != null -> detail?.mission?.title ?: "Mission"
                else -> "Akort"
            }
            Text(title, style = ClanType.pageTitle, color = c.text, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
            ClanIconButton(Icons.Outlined.Refresh, "Refresh", onClick = { tick++ })
        }

        val o = overview
        when {
            o == null && error != null -> EmptyState(Icons.Outlined.Hub, "Couldn't reach akort", error ?: "")
            o == null -> Box(Modifier.fillMaxWidth().padding(40.dp))
            agentId != null && detail != null -> {
                val agent = detail!!.agents.firstOrNull { it.id == agentId }
                if (agent != null) AgentPane(agent, transcript, o.harnesses, ::act)
            }
            missionId != null -> MissionPane(detail, onOpenAgent = { agentId = it; transcript = null }, act = ::act)
            else -> Home(o, onOpenMission = { missionId = it; detail = null }, act = ::act)
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Home(o: AkortOverview, onOpenMission: (String) -> Unit, act: (String, suspend ClanmanApi.() -> Unit) -> Unit) {
    val c = Clan.colors
    var projectId by rememberSaveable { mutableStateOf<String?>(null) }
    var newProject by rememberSaveable { mutableStateOf("") }
    var goal by rememberSaveable { mutableStateOf("") }
    var harness by rememberSaveable { mutableStateOf<String?>(null) }
    var model by rememberSaveable { mutableStateOf<String?>(null) }
    var fullAccess by rememberSaveable { mutableStateOf(false) }
    var isolated by rememberSaveable { mutableStateOf(false) }
    val project = projectId ?: o.projects.firstOrNull()?.id

    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(horizontal = 16.dp, vertical = 4.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        item("status") {
            val s = o.status
            ClanCard {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Dot(
                        when {
                            s.connected -> c.green
                            s.buildingRev != null -> c.yellow
                            else -> c.red
                        },
                        size = 8.dp,
                    )
                    Spacer(Modifier.width(8.dp))
                    Text(
                        when {
                            !s.enabled -> "akort disabled on this computer"
                            s.connected -> "akortd connected · ${short(s.runningRev)}"
                            s.buildingRev != null -> "Building akortd ${short(s.buildingRev)}…"
                            else -> "akortd not connected"
                        },
                        color = c.text, style = ClanType.body, modifier = Modifier.weight(1f),
                    )
                    ClanButton("Update", onClick = { act("Checking akort for updates") { akortCheckUpdate() } }, kind = ButtonKind.Ghost, height = 30.dp)
                }
                Spacer(Modifier.height(4.dp))
                Text(
                    s.pendingRev?.let { "Update ${short(it)} built, applies when agents are idle" }
                        ?: if (s.autoUpdate) "Tracking akort main · upstream ${short(s.upstreamRev)}" else "Auto-update off",
                    color = c.textMuted, style = ClanType.meta,
                )
                s.lastError?.let { Text(it, color = c.red, style = ClanType.meta) }
            }
        }

        if (o.requests.isNotEmpty()) {
            item("req-h") { SectionLabel("Needs you (${o.requests.size})") }
            items(o.requests, key = { "req-${it.id}" }) { r ->
                ClanCard {
                    Text("${r.kind} · ${r.agentTitle ?: r.missionTitle ?: ""}", color = c.textMuted, style = ClanType.meta)
                    Spacer(Modifier.height(4.dp))
                    Text(r.summary, color = c.text, style = ClanType.body)
                    Spacer(Modifier.height(8.dp))
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        if (r.options.isEmpty()) {
                            ClanButton("Allow once", onClick = { act("Answered") { akortAnswer(r.id, AkortAnswerRequest(approval = "allow_once")) } }, kind = ButtonKind.Success, height = 32.dp)
                            ClanButton("Always", onClick = { act("Answered") { akortAnswer(r.id, AkortAnswerRequest(approval = "allow_scope")) } }, height = 32.dp)
                            ClanButton("Deny", onClick = { act("Answered") { akortAnswer(r.id, AkortAnswerRequest(approval = "deny")) } }, kind = ButtonKind.Danger, height = 32.dp)
                        } else {
                            r.options.forEach { opt ->
                                ClanButton(opt.label.ifBlank { opt.key }, onClick = { act("Answered") { akortAnswer(r.id, AkortAnswerRequest(optionKey = opt.key)) } }, height = 32.dp)
                            }
                        }
                    }
                }
            }
        }

        item("launch") {
            ClanCard {
                Text("New mission", style = ClanType.cardTitle, color = c.text)
                Text("A coordinator plans the goal and delegates to leads, implementers and reviewers.", color = c.textMuted, style = ClanType.meta)
                Spacer(Modifier.height(10.dp))
                SectionLabel("Project")
                Spacer(Modifier.height(6.dp))
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    o.projects.forEach { p ->
                        SelectablePill(
                            p.workspacePath?.substringAfterLast('/')?.ifBlank { null } ?: p.name,
                            selected = project == p.id,
                            onClick = { projectId = p.id },
                        )
                    }
                }
                Spacer(Modifier.height(8.dp))
                Row(verticalAlignment = Alignment.CenterVertically) {
                    ClanTextField(newProject, { newProject = it }, Modifier.weight(1f), placeholder = "Add project: /path/to/repo on the computer", mono = true)
                    Spacer(Modifier.width(8.dp))
                    ClanIconButton(Icons.Outlined.Add, "Add project", onClick = {
                        val path = newProject.trim()
                        if (path.isNotEmpty()) {
                            newProject = ""
                            act("Project added") { akortCreateProject(AkortCreateProjectRequest(path)) }
                        }
                    })
                }
                Spacer(Modifier.height(10.dp))
                SectionLabel("Coordinator")
                Spacer(Modifier.height(6.dp))
                RoutePicker(o.harnesses, harness, model, onHarness = { harness = it; model = null }, onModel = { model = it })
                Spacer(Modifier.height(10.dp))
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text("Full access (no approvals)", color = c.text, style = ClanType.body, modifier = Modifier.weight(1f))
                    ClanSwitch(fullAccess, { fullAccess = it })
                }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text("Worktree per lane", color = c.text, style = ClanType.body, modifier = Modifier.weight(1f))
                    ClanSwitch(isolated, { isolated = it })
                }
                Spacer(Modifier.height(10.dp))
                ClanTextField(goal, { goal = it }, Modifier.fillMaxWidth(), placeholder = "What should the coordinator get done?", singleLine = false, minLines = 3)
                Spacer(Modifier.height(10.dp))
                ClanButton(
                    "Launch",
                    onClick = {
                        val g = goal.trim()
                        if (project != null && g.isNotEmpty()) {
                            goal = ""
                            act("Mission launched") {
                                akortCreateMission(AkortCreateMissionRequest(project, g, harness, model, fullAccess, isolated))
                            }
                        }
                    },
                    kind = ButtonKind.Primary,
                    icon = Icons.Outlined.RocketLaunch,
                    enabled = project != null && goal.isNotBlank(),
                    modifier = Modifier.fillMaxWidth(),
                )
                if (project == null) Text("Add a project first.", color = c.textFaint, style = ClanType.meta)
            }
        }

        val missions = o.missions.filterNot { it.archived }
        item("m-h") { SectionLabel("Missions") }
        if (missions.isEmpty()) {
            item("m-empty") { Text("No missions yet.", color = c.textFaint, style = ClanType.meta, modifier = Modifier.padding(start = 4.dp)) }
        }
        items(missions, key = { "m-${it.id}" }) { m ->
            val live = m.counts.running + m.counts.waiting + m.counts.needsYou
            Row(
                Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).background(c.surface).clickable { onOpenMission(m.id) }.padding(14.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Dot(if (live > 0) c.green else c.textFaint, size = 8.dp)
                Spacer(Modifier.width(10.dp))
                Column(Modifier.weight(1f)) {
                    Text(m.title, color = c.text, style = ClanType.body, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    Text(
                        "${m.counts.running} running · ${m.counts.done} done · ${m.counts.failed} failed${if (m.paused) " · paused" else ""}",
                        color = c.textMuted, style = ClanType.meta,
                    )
                }
                if (m.counts.needsYou > 0) Badge("${m.counts.needsYou} needs you", BadgeTone.Yellow)
            }
        }
        item("pad") { Spacer(Modifier.height(24.dp)) }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun RoutePicker(harnesses: List<AkortHarness>, harness: String?, model: String?, onHarness: (String?) -> Unit, onModel: (String) -> Unit) {
    val c = Clan.colors
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        SelectablePill("Policy default", selected = harness == null, onClick = { onHarness(null) })
        harnesses.forEach { h -> SelectablePill(h.label.ifBlank { h.key }, selected = harness == h.key, onClick = { onHarness(h.key) }) }
    }
    val models = harnesses.firstOrNull { it.key == harness }?.models.orEmpty()
    if (harness != null && models.isEmpty()) {
        Spacer(Modifier.height(6.dp))
        Text("akortd hasn't discovered models for this harness yet, so its policy default route is used.", color = c.textMuted, style = ClanType.meta)
    }
    if (models.isNotEmpty()) {
        Spacer(Modifier.height(8.dp))
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            models.forEach { m -> SelectablePill(m.label.ifBlank { m.key }, selected = model == m.key, onClick = { onModel(m.key) }) }
        }
    }
}

@Composable
private fun MissionPane(detail: AkortMissionDetail?, onOpenAgent: (String) -> Unit, act: (String, suspend ClanmanApi.() -> Unit) -> Unit) {
    val c = Clan.colors
    if (detail == null) {
        Box(Modifier.fillMaxWidth().padding(40.dp))
        return
    }
    val m = detail.mission
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(horizontal = 16.dp, vertical = 4.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        item("controls") {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(
                    "${m.counts.running} running · ${m.counts.waiting} waiting · ${m.counts.done} done",
                    color = c.textMuted, style = ClanType.meta, modifier = Modifier.weight(1f),
                )
                if (m.paused) {
                    ClanButton("Resume", onClick = { act("Resumed") { akortMissionAction(m.id, "resume") } }, icon = Icons.Outlined.PlayArrow, height = 32.dp)
                } else {
                    ClanButton("Pause", onClick = { act("Paused") { akortMissionAction(m.id, "pause") } }, kind = ButtonKind.Ghost, height = 32.dp)
                }
                ClanButton("Stop all", onClick = { act("Stopped") { akortMissionAction(m.id, "stop") } }, kind = ButtonKind.Danger, icon = Icons.Outlined.Stop, height = 32.dp)
            }
            Spacer(Modifier.height(6.dp))
        }
        items(detail.agents, key = { it.id }) { a -> AgentRow(a) { onOpenAgent(a.id) } }
    }
}

@Composable
private fun AgentRow(a: AkortAgent, onClick: () -> Unit) {
    val c = Clan.colors
    Row(
        Modifier
            .fillMaxWidth()
            .padding(start = (a.depth * 16).dp)
            .clip(RoundedCornerShape(10.dp))
            .background(c.surface)
            .clickable(onClick = onClick)
            .padding(horizontal = 12.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Badge(
            a.role,
            when (a.role) {
                "root", "coordinator", "sub_coordinator" -> BadgeTone.Purple
                "lead" -> BadgeTone.Cyan
                "reviewer", "spec_reviewer" -> BadgeTone.Yellow
                else -> BadgeTone.Green
            },
        )
        Spacer(Modifier.width(8.dp))
        Column(Modifier.weight(1f)) {
            Text(a.title.ifBlank { a.id }, color = c.text, style = ClanType.body, maxLines = 1, overflow = TextOverflow.Ellipsis)
            val route = listOfNotNull(a.harness, a.model).joinToString(" · ")
            if (route.isNotEmpty()) Text(route, color = c.textMuted, style = ClanType.meta)
        }
        Dot(stateColor(a.state), size = 8.dp)
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun AgentPane(
    agent: AkortAgent,
    transcript: AkortTranscript?,
    harnesses: List<AkortHarness>,
    act: (String, suspend ClanmanApi.() -> Unit) -> Unit,
) {
    val c = Clan.colors
    var message by rememberSaveable(agent.id) { mutableStateOf("") }
    var role by rememberSaveable(agent.id) { mutableStateOf("implementer") }
    var task by rememberSaveable(agent.id) { mutableStateOf("") }
    var harness by rememberSaveable(agent.id) { mutableStateOf<String?>(null) }
    var model by rememberSaveable(agent.id) { mutableStateOf<String?>(null) }
    val items = transcript?.items.orEmpty()

    Column(Modifier.fillMaxSize()) {
        LazyColumn(Modifier.weight(1f), contentPadding = PaddingValues(horizontal = 16.dp, vertical = 4.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            item("ctl") {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                    Dot(stateColor(agent.state), size = 8.dp)
                    Text(agent.state, color = c.textMuted, style = ClanType.meta, modifier = Modifier.weight(1f))
                    ClanButton("Resume", onClick = { act("Resumed") { akortAgentAction(agent.id, "resume") } }, kind = ButtonKind.Ghost, height = 30.dp)
                    ClanButton("Stop", onClick = { act("Stopped") { akortAgentAction(agent.id, "stop") } }, kind = ButtonKind.Danger, height = 30.dp)
                }
            }
            if (items.isEmpty()) item("empty") { Text("No transcript yet.", color = c.textFaint, style = ClanType.meta) }
            items(items, key = { "t-${it.ordinal}" }) { it ->
                Column {
                    Text(listOfNotNull(it.kind, it.author).joinToString(" · "), color = c.textFaint, fontSize = 11.sp)
                    Text(
                        it.text,
                        color = when (it.kind) {
                            "text" -> c.text
                            "spawn" -> c.purple
                            "approval" -> c.yellow
                            else -> c.textMuted
                        },
                        style = ClanType.body,
                    )
                }
            }
            item("delegate") {
                ClanCard {
                    Text("Delegate a child agent", style = ClanType.cardTitle, color = c.text)
                    Spacer(Modifier.height(8.dp))
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        SPAWN_ROLES.forEach { r -> SelectablePill(r, selected = role == r, onClick = { role = r }) }
                    }
                    Spacer(Modifier.height(8.dp))
                    RoutePicker(harnesses, harness, model, onHarness = { harness = it; model = null }, onModel = { model = it })
                    Spacer(Modifier.height(8.dp))
                    ClanTextField(task, { task = it }, Modifier.fillMaxWidth(), placeholder = "Task for the child agent", singleLine = false, minLines = 2)
                    Spacer(Modifier.height(8.dp))
                    ClanButton(
                        "Spawn $role",
                        onClick = {
                            val t = task.trim().ifBlank { null }
                            task = ""
                            act("Agent spawned") { akortSpawn(AkortSpawnRequest(agent.id, role, t, harness, model)) }
                        },
                        icon = Icons.Outlined.Add,
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
                Spacer(Modifier.height(12.dp))
            }
        }
        Row(
            Modifier.fillMaxWidth().background(c.panel).padding(horizontal = 12.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            ClanTextField(message, { message = it }, Modifier.weight(1f), placeholder = "Message or steer this agent…", singleLine = false)
            Spacer(Modifier.width(8.dp))
            ClanIconButton(Icons.Outlined.ArrowUpward, "Send", onClick = {
                val text = message.trim()
                if (text.isNotEmpty()) {
                    message = ""
                    act("Sent") { akortMessage(agent.threadId, text) }
                }
            }, modifier = Modifier.size(40.dp))
        }
    }
}
