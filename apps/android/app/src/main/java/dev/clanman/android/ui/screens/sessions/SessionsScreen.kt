package dev.clanman.android.ui.screens.sessions

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.Archive
import androidx.compose.material.icons.outlined.Check
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.Computer
import androidx.compose.material.icons.outlined.ExpandMore
import androidx.compose.material.icons.outlined.NotificationsActive
import androidx.compose.material.icons.outlined.PushPin
import androidx.compose.material.icons.outlined.Refresh
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material.icons.outlined.Terminal
import androidx.compose.material.icons.outlined.Unarchive
import androidx.compose.material.icons.outlined.UnfoldMore
import androidx.compose.material.icons.outlined.WifiOff
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FloatingActionButton
import androidx.compose.material3.Icon
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.SwipeToDismissBox
import androidx.compose.material3.SwipeToDismissBoxValue
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.material3.rememberSwipeToDismissBoxState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.clanman.android.data.api.ConnectApi
import dev.clanman.android.data.api.RouteKind
import dev.clanman.android.data.model.Harness
import dev.clanman.android.data.model.Session
import dev.clanman.android.data.model.SessionStatus
import dev.clanman.android.data.model.UpdateSessionRequest
import dev.clanman.android.data.repo.ClanmanRepository
import dev.clanman.android.ui.components.Badge
import dev.clanman.android.ui.components.BadgeTone
import dev.clanman.android.ui.components.ButtonKind
import dev.clanman.android.ui.components.ClanButton
import dev.clanman.android.ui.components.ClanCard
import dev.clanman.android.ui.components.ClanIconButton
import dev.clanman.android.ui.components.ClanTextField
import dev.clanman.android.ui.components.Dot
import dev.clanman.android.ui.components.EmptyState
import dev.clanman.android.ui.components.SectionLabel
import dev.clanman.android.ui.components.SelectablePill
import dev.clanman.android.ui.components.StatusDot
import dev.clanman.android.ui.components.reachabilityColor
import dev.clanman.android.ui.components.relativeTime
import dev.clanman.android.ui.screens.hosts.HostSwitcherSheet
import dev.clanman.android.ui.screens.hosts.platformIcon
import dev.clanman.android.ui.screens.hosts.routeTone
import dev.clanman.android.ui.theme.Clan
import dev.clanman.android.ui.theme.ClanRadius
import dev.clanman.android.ui.theme.ClanType

internal data class ProjectGroup(
    val key: String,
    val label: String,
    val workspacePath: String,
    val sessions: List<Session>,
)

internal fun groupProjectsByWorkspace(sessions: List<Session>): List<ProjectGroup> {
    val byPath = sessions.groupBy { s ->
        s.workspacePath.trimEnd('/').ifBlank { s.project }
    }
    val baseNameCounts = byPath.keys.groupingBy { path ->
        path.substringAfterLast('/').ifBlank { path }
    }.eachCount()

    return byPath.entries.map { (normPath, list) ->
        val base = normPath.substringAfterLast('/').ifBlank { normPath }
        val label = if ((baseNameCounts[base] ?: 0) > 1) {
            val parent = normPath.substringBeforeLast('/', "").substringAfterLast('/')
            if (parent.isNotBlank()) "$parent/$base" else normPath
        } else {
            base
        }
        ProjectGroup(
            key = normPath,
            label = label,
            workspacePath = list.first().workspacePath,
            sessions = list,
        )
    }
}

private data class SessionGroups(
    val attention: List<Session>,
    val pinned: List<Session>,
    val projects: List<ProjectGroup>,
    val archived: List<Session>,
)

private fun group(sessions: List<Session>): SessionGroups {
    val byRecent = sessions.sortedByDescending { it.lastActivityAt }
    val live = byRecent.filterNot { it.archived }
    val attention = live.filter { it.needsAttention != null }.sortedByDescending { it.pinned }
    val rest = live.filter { it.needsAttention == null }
    val pinned = rest.filter { it.pinned }
    val projects = groupProjectsByWorkspace(rest.filterNot { it.pinned })
    return SessionGroups(attention, pinned, projects, byRecent.filter { it.archived })
}

/** A session together with the machine it runs on. */
private data class HostSession(val hostId: String, val session: Session)

private enum class SessionFilter(val label: String) {
    All("All"),
    Inbox("Inbox"),
    Active("Active"),
    Archived("Archived"),
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SessionsScreen(
    repo: ClanmanRepository,
    onOpenSession: (hostId: String, sessionId: String) -> Unit,
    onManageHosts: () -> Unit,
    /** Tablet sidebar: the open session (host id, session id) is highlighted. */
    selected: Pair<String, String>? = null,
    sidebar: Boolean = false,
    banner: @Composable () -> Unit = {},
) {
    val c = Clan.colors
    val background = if (sidebar) c.panel else c.canvas
    val host by repo.currentHost.collectAsState()
    val hosts by repo.hosts.collectAsState()
    val multi by repo.multiHost.collectAsState()
    val byHost by repo.sessionsByHost.collectAsState()
    val errors by repo.errorsByHost.collectAsState()
    val lastRefreshByHost by repo.lastRefreshByHost.collectAsState()
    val hostStatus by repo.hostStatus.collectAsState()
    val drafts by repo.drafts.collectAsState()
    val routes by repo.connect.routes.collectAsState()
    val devices by repo.connect.devices.collectAsState()
    val refreshing by repo.refreshing.collectAsState()
    var searching by rememberSaveable { mutableStateOf(false) }
    var query by rememberSaveable { mutableStateOf("") }
    var filter by rememberSaveable { mutableStateOf(SessionFilter.All) }
    var showInbox by remember { mutableStateOf(false) }
    var openArchived by remember { mutableStateOf(setOf<String>()) }
    var collapsedProjects by remember { mutableStateOf(setOf<String>()) }
    var showSwitcher by remember { mutableStateOf(false) }
    var showNew by remember { mutableStateOf(false) }
    var newSessionHostId by remember { mutableStateOf<String?>(null) }
    var newSessionWorkspace by remember { mutableStateOf<String?>(null) }
    var renaming by remember { mutableStateOf<HostSession?>(null) }
    var ending by remember { mutableStateOf<HostSession?>(null) }
    var moving by remember { mutableStateOf<HostSession?>(null) }
    val focus = remember { FocusRequester() }

    fun openNewSession(hostId: String? = null, workspace: String? = null) {
        newSessionHostId = hostId
        newSessionWorkspace = workspace
        showNew = true
    }

    // Single host: just the open one. All-machines list: every host, in host order.
    val shown = if (multi) hosts else listOfNotNull(host)
    val inboxItems = remember(hosts, byHost) {
        hosts.flatMap { h ->
            byHost[h.id].orEmpty()
                .filter { !it.archived && (it.needsAttention != null || (it.status as? SessionStatus.Exited)?.code?.let { c -> c != 0 } == true) }
                .map { h to it }
        }.sortedByDescending { it.second.lastActivityAt }
    }
    val q = query.trim().lowercase()
    fun matches(s: Session): Boolean {
        val textMatch = q.isEmpty() || s.name.lowercase().contains(q) || s.project.lowercase().contains(q) ||
            s.workspacePath.lowercase().contains(q) || (s.branch?.lowercase()?.contains(q) == true) ||
            s.harness.contains(q)
        val filterMatch = when (filter) {
            SessionFilter.All -> true
            SessionFilter.Inbox -> !s.archived && (s.needsAttention != null || (s.status as? SessionStatus.Exited)?.code?.let { c -> c != 0 } == true)
            SessionFilter.Active -> !s.archived && (s.status == SessionStatus.Running || s.status == SessionStatus.Starting)
            SessionFilter.Archived -> s.archived
        }
        return textMatch && filterMatch
    }
    val filtering = q.isNotEmpty() || filter != SessionFilter.All

    Box(Modifier.fillMaxSize().background(background)) {
        Column(Modifier.fillMaxSize()) {
            // ---- Top bar: host chip + search
            Row(
                Modifier.fillMaxWidth().padding(start = 12.dp, end = 4.dp, top = 6.dp, bottom = 2.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Row(
                    Modifier
                        .weight(1f, fill = false)
                        .clip(RoundedCornerShape(ClanRadius.row))
                        .clickable { showSwitcher = true }
                        .padding(horizontal = 8.dp, vertical = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text("Sessions", style = ClanType.pageTitle, color = c.text)
                    Spacer(Modifier.width(10.dp))
                    if (multi) {
                        Text(if (hosts.size == 1) "1 computer" else "${hosts.size} computers", color = c.textMuted, fontSize = 13.sp, fontWeight = FontWeight.Medium, maxLines = 1)
                    } else {
                        Dot(reachabilityColor(host?.let { hostStatus[it.id]?.reachability }))
                        Spacer(Modifier.width(6.dp))
                        Text(host?.name ?: "No host", color = c.textMuted, fontSize = 13.sp, fontWeight = FontWeight.Medium, maxLines = 1)
                        host?.connectId?.let { cid ->
                            routes[cid]?.let { r ->
                                Spacer(Modifier.width(6.dp))
                                Badge(r.kind.label, routeTone(r.kind))
                            }
                        }
                    }
                    Icon(Icons.Outlined.UnfoldMore, "Switch host", tint = c.textFaint, modifier = Modifier.size(16.dp))
                }
                Spacer(Modifier.weight(1f))
                if (inboxItems.isNotEmpty()) {
                    Row(
                        Modifier
                            .clip(RoundedCornerShape(50))
                            .background(c.yellowSoft)
                            .clickable { showInbox = true }
                            .padding(horizontal = 8.dp, vertical = 5.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Icon(Icons.Outlined.NotificationsActive, "Attention inbox", tint = c.yellow, modifier = Modifier.size(14.dp))
                        Spacer(Modifier.width(4.dp))
                        Text("${inboxItems.size}", color = c.yellow, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
                    }
                    Spacer(Modifier.width(2.dp))
                }
                if (sidebar && host != null) ClanIconButton(Icons.Outlined.Add, "New session", { openNewSession() })
                ClanIconButton(
                    if (searching) Icons.Outlined.Close else Icons.Outlined.Search,
                    if (searching) "Close search" else "Search",
                    { searching = !searching; if (!searching) query = "" },
                    active = searching,
                )
            }
            AnimatedVisibility(searching) {
                ClanTextField(
                    value = query,
                    onValueChange = { query = it },
                    placeholder = if (multi) "Search by name, folder, path, branch…" else "Search sessions & paths",
                    leading = { Icon(Icons.Outlined.Search, null, tint = c.textFaint, modifier = Modifier.size(16.dp)) },
                    modifier = Modifier.padding(horizontal = 16.dp, vertical = 6.dp).focusRequester(focus),
                )
                androidx.compose.runtime.LaunchedEffect(Unit) { runCatching { focus.requestFocus() } }
            }
            Row(
                Modifier
                    .fillMaxWidth()
                    .horizontalScroll(rememberScrollState())
                    .padding(horizontal = 16.dp, vertical = 4.dp),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                SessionFilter.entries.forEach { f ->
                    val label = if (f == SessionFilter.Inbox && inboxItems.isNotEmpty()) "${f.label} (${inboxItems.size})" else f.label
                    SelectablePill(
                        text = label,
                        selected = filter == f,
                        onClick = { filter = f },
                    )
                }
            }
            banner()
            val shared by repo.shareInbox.collectAsState()
            if (shared.isNotEmpty()) {
                SharedBanner(shared.size, onDismiss = { repo.shareInbox.value = emptyList() })
            }
            val singleError = host?.let { errors[it.id] }
            if (!multi && singleError != null && host != null) {
                ReconnectBanner(host!!.name, singleError, lastRefreshByHost[host!!.id]) { repo.refreshSessions(reprobe = true) }
            }

            PullToRefreshBox(
                isRefreshing = refreshing,
                onRefresh = { repo.refreshAll() },
                modifier = Modifier.fillMaxSize(),
            ) {
                LazyColumn(
                    Modifier.fillMaxSize(),
                    contentPadding = PaddingValues(start = 8.dp, end = 8.dp, top = 4.dp, bottom = if (sidebar) 16.dp else 96.dp),
                ) {
                    var anyResults = false
                    var anySessions = false
                    shown.forEach { h ->
                        val list = byHost[h.id].orEmpty()
                        val row: @Composable (Session) -> Unit = { s ->
                            val hasDraft = drafts[repo.draftKey(h.id, s.id)]?.isNotBlank() == true
                            SwipeableSessionRow(
                                session = s,
                                hasDraft = hasDraft,
                                background = if (selected == (h.id to s.id)) c.elevated else background,
                                onOpen = { onOpenSession(h.id, s.id) },
                                onPin = { repo.updateSession(s.id, UpdateSessionRequest(pinned = !s.pinned), hostId = h.id) },
                                onArchive = { repo.updateSession(s.id, UpdateSessionRequest(archived = !s.archived), hostId = h.id) },
                                onRestart = { repo.restartSession(s.id, hostId = h.id) },
                                onApprove = { yes -> repo.approve(s, yes, hostId = h.id) },
                                onRename = { renaming = HostSession(h.id, s) },
                                onEnd = { ending = HostSession(h.id, s) },
                                onContinue = if (hosts.size > 1) ({ moving = HostSession(h.id, s) }) else null,
                            )
                        }
                        val results = if (!filtering) emptyList() else list.filter(::matches)
                        if (filtering && results.isEmpty()) return@forEach
                        anyResults = anyResults || results.isNotEmpty()
                        anySessions = anySessions || list.isNotEmpty()
                        if (multi) {
                            item("m-${h.id}") {
                                val device = h.connectId?.let { cid -> devices.firstOrNull { it.hostId == cid } }
                                MachineHeader(
                                    name = h.name,
                                    icon = device?.let { platformIcon(it.platform) } ?: Icons.Outlined.Computer,
                                    dot = when {
                                        hostStatus[h.id] != null -> reachabilityColor(hostStatus[h.id]?.reachability)
                                        device != null && ConnectApi.isOnline(device.lastSeen) -> c.green
                                        else -> c.border
                                    },
                                    route = if (h.connectId != null) routes[h.connectId]?.kind else RouteKind.Direct,
                                    count = list.count { !it.archived },
                                    open = h.id == host?.id,
                                    error = errors[h.id],
                                    onClick = { repo.selectHost(h.id) },
                                    onRetry = { repo.selectHost(h.id); repo.refreshSessions(reprobe = true) },
                                )
                            }
                        }
                        val prefix = h.id
                        if (filtering) {
                            section("$prefix-results", if (multi) null else if (q.isNotEmpty()) "Results" else filter.label, results, row)
                        } else {
                            sessionGroups(
                                prefix = prefix,
                                list = list,
                                row = row,
                                collapsedProjects = collapsedProjects,
                                onToggleProject = { key ->
                                    collapsedProjects = if (key in collapsedProjects) collapsedProjects - key else collapsedProjects + key
                                },
                                onNewInWorkspace = { ws -> openNewSession(hostId = h.id, workspace = ws) },
                                archivedOpen = prefix in openArchived,
                                onToggleArchived = { openArchived = if (prefix in openArchived) openArchived - prefix else openArchived + prefix },
                            )
                        }
                    }
                    if (filtering && !anyResults) item("no-results") {
                        Column(Modifier.fillMaxWidth().padding(20.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(10.dp)) {
                            Text(
                                if (q.isNotEmpty()) "No sessions match \"$query\"." else "No sessions in ${filter.label}.",
                                color = c.textFaint,
                                style = ClanType.body,
                            )
                            ClanButton(
                                "Clear search & filter",
                                { query = ""; filter = SessionFilter.All },
                                kind = ButtonKind.Secondary,
                                icon = Icons.Outlined.Close,
                                height = 32.dp,
                            )
                        }
                    }
                    // No empty state when every machine failed: their errors say what to do.
                    val anyReachable = if (multi) shown.any { errors[it.id] == null } else singleError == null
                    if (!filtering && !anySessions && anyReachable) {
                        item("empty") {
                            EmptyState(
                                icon = Icons.Outlined.Terminal,
                                title = "No sessions yet",
                                description = "Start an agent in a workspace on ${host?.name ?: "this computer"}.",
                                action = { ClanButton("New session", { openNewSession() }, kind = ButtonKind.Primary, icon = Icons.Outlined.Add) },
                            )
                        }
                    }
                }
            }
        }

        if (host != null && !sidebar) {
            FloatingActionButton(
                onClick = { openNewSession() },
                containerColor = c.accent,
                contentColor = c.onAccent,
                shape = RoundedCornerShape(16.dp),
                modifier = Modifier.align(Alignment.BottomEnd).padding(20.dp),
            ) { Icon(Icons.Outlined.Add, "New session") }
        }
    }

    if (showSwitcher) HostSwitcherSheet(repo, onManage = onManageHosts, onDismiss = { showSwitcher = false })
    if (showInbox) {
        AttentionInboxSheet(
            items = inboxItems,
            onOpen = { hid, sid -> showInbox = false; onOpenSession(hid, sid) },
            onApprove = { hid, s, yes -> repo.approve(s, yes, hostId = hid) },
            onRestart = { hid, sid -> repo.restartSession(sid, hostId = hid) },
            onDismiss = { showInbox = false },
        )
    }
    if (showNew) {
        NewSessionSheet(
            repo = repo,
            initialHostId = newSessionHostId,
            initialWorkspace = newSessionWorkspace,
            onDismiss = { showNew = false },
            onCreated = { hostId, s -> showNew = false; onOpenSession(hostId, s.id) },
        )
    }
    renaming?.let { r ->
        RenameDialog(r.session.name, onDismiss = { renaming = null }) { name ->
            repo.updateSession(r.session.id, UpdateSessionRequest(name = name), "Couldn't rename", hostId = r.hostId)
            renaming = null
        }
    }
    moving?.let { r ->
        ContinueOnDialog(
            repo = repo,
            sourceHostId = r.hostId,
            session = r.session,
            onDismiss = { moving = null },
            onDone = { target, id -> moving = null; onOpenSession(target, id) },
        )
    }
    ending?.let { r ->
        AlertDialog(
            onDismissRequest = { ending = null },
            containerColor = c.surface,
            title = { Text("End ${r.session.name}?", color = c.text) },
            text = { Text("This kills the tmux session and the agent running in it.", color = c.textMuted) },
            confirmButton = {
                TextButton(onClick = { repo.deleteSession(r.session.id, hostId = r.hostId); ending = null }) { Text("End session", color = c.red) }
            },
            dismissButton = { TextButton(onClick = { ending = null }) { Text("Cancel", color = c.textMuted) } },
        )
    }
}

/** One machine's sessions: Needs attention, Pinned, one collapsible group per project, then a collapsible Archived. */
private fun LazyListScope.sessionGroups(
    prefix: String,
    list: List<Session>,
    row: @Composable (Session) -> Unit,
    collapsedProjects: Set<String>,
    onToggleProject: (String) -> Unit,
    onNewInWorkspace: (String) -> Unit,
    archivedOpen: Boolean,
    onToggleArchived: () -> Unit,
) {
    val groups = group(list)
    section("$prefix-attention", "Needs attention", groups.attention, row)
    section("$prefix-pinned", "Pinned", groups.pinned, row)
    groups.projects.forEach { pg ->
        val groupKey = "$prefix-p-${pg.key}"
        val collapsed = groupKey in collapsedProjects
        val workspacePath = pg.workspacePath.ifBlank { null }
        item("h-$groupKey") {
            val c = Clan.colors
            Row(
                Modifier
                    .fillMaxWidth()
                    .padding(top = 14.dp, bottom = 2.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Row(
                    Modifier
                        .weight(1f)
                        .clip(RoundedCornerShape(ClanRadius.row))
                        .clickable { onToggleProject(groupKey) }
                        .padding(start = 12.dp, end = 8.dp, top = 4.dp, bottom = 4.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        pg.label,
                        style = ClanType.label.copy(fontWeight = FontWeight.SemiBold),
                        color = c.textFaint,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f, fill = false),
                    )
                    Spacer(Modifier.width(4.dp))
                    Icon(
                        Icons.Outlined.ExpandMore,
                        if (collapsed) "Expand ${pg.label}" else "Collapse ${pg.label}",
                        tint = c.textFaint,
                        modifier = Modifier.size(14.dp).rotate(if (collapsed) -90f else 0f),
                    )
                    if (collapsed) {
                        Spacer(Modifier.width(6.dp))
                        Text("${pg.sessions.size}", color = c.textFaint, fontSize = 11.sp)
                    }
                }
                if (workspacePath != null) {
                    Box(
                        Modifier
                            .padding(end = 6.dp)
                            .size(28.dp)
                            .clip(RoundedCornerShape(ClanRadius.control))
                            .clickable { onNewInWorkspace(workspacePath) },
                        contentAlignment = Alignment.Center,
                    ) {
                        Icon(Icons.Outlined.Add, "New session in ${pg.label}", tint = c.textFaint, modifier = Modifier.size(15.dp))
                    }
                }
            }
        }
        if (!collapsed) {
            items(pg.sessions, key = { "$groupKey-${it.id}" }) { row(it) }
        }
    }
    if (groups.archived.isEmpty()) return
    item("$prefix-archived-header") {
        val c = Clan.colors
        Row(
            Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(ClanRadius.row))
                .clickable(onClick = onToggleArchived)
                .padding(start = 12.dp, end = 12.dp, top = 18.dp, bottom = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text("Archived", style = ClanType.label.copy(fontWeight = FontWeight.SemiBold), color = c.textFaint)
            Spacer(Modifier.width(4.dp))
            Icon(
                Icons.Outlined.ExpandMore,
                null,
                tint = c.textFaint,
                modifier = Modifier.size(14.dp).rotate(if (archivedOpen) 0f else -90f),
            )
            Spacer(Modifier.weight(1f))
            if (!archivedOpen) Text("${groups.archived.size}", color = c.textFaint, fontSize = 11.sp)
        }
    }
    if (archivedOpen) {
        items(groups.archived, key = { "$prefix-archived-${it.id}" }) { s ->
            Box(Modifier.alpha(0.7f)) { row(s) }
        }
    }
}

private fun LazyListScope.section(
    key: String,
    title: String?,
    list: List<Session>,
    row: @Composable (Session) -> Unit,
) {
    if (list.isEmpty()) return
    if (title != null) item("h-$key") {
        SectionLabel(title, Modifier.padding(start = 12.dp, end = 12.dp, top = 18.dp, bottom = 6.dp))
    }
    items(list, key = { "$key-${it.id}" }) { row(it) }
}

/** Machine header in the all-machines list: icon, name, online dot, route badge, count, error. */
@Composable
private fun MachineHeader(
    name: String,
    icon: androidx.compose.ui.graphics.vector.ImageVector,
    dot: androidx.compose.ui.graphics.Color,
    route: RouteKind?,
    count: Int,
    open: Boolean,
    error: String?,
    onClick: () -> Unit,
    onRetry: () -> Unit,
) {
    val c = Clan.colors
    Column(
        Modifier
            .fillMaxWidth()
            .padding(top = 14.dp)
            .clip(RoundedCornerShape(ClanRadius.row))
            .clickable(onClick = onClick)
            .padding(horizontal = 8.dp, vertical = 6.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Icon(icon, null, tint = c.textMuted, modifier = Modifier.size(16.dp))
            Spacer(Modifier.width(8.dp))
            Text(
                name,
                color = c.text,
                fontSize = 14.sp,
                fontWeight = FontWeight.SemiBold,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f, fill = false),
            )
            Spacer(Modifier.width(8.dp))
            Dot(dot)
            if (route != null) {
                Spacer(Modifier.width(8.dp))
                Badge(route.label, routeTone(route))
            }
            Spacer(Modifier.weight(1f))
            if (open) {
                Icon(Icons.Outlined.Check, "Open computer (new sessions start here)", tint = c.accent, modifier = Modifier.size(14.dp))
                Spacer(Modifier.width(6.dp))
            }
            if (count > 0) Text("$count", color = c.textFaint, fontSize = 11.sp)
        }
        if (error != null) {
            Row(Modifier.padding(start = 24.dp), verticalAlignment = Alignment.CenterVertically) {
                Icon(Icons.Outlined.WifiOff, null, tint = c.textFaint, modifier = Modifier.size(12.dp))
                Spacer(Modifier.width(6.dp))
                Text(error, color = c.textFaint, style = ClanType.meta, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                TextButton(
                    onClick = onRetry,
                    contentPadding = PaddingValues(horizontal = 8.dp, vertical = 0.dp),
                    modifier = Modifier.height(28.dp),
                ) { Text("Retry", color = c.accent, fontSize = 12.sp) }
            }
        }
    }
}

@Composable
private fun SharedBanner(count: Int, onDismiss: () -> Unit) {
    val c = Clan.colors
    Row(
        Modifier.fillMaxWidth().background(c.accentSoft).padding(start = 16.dp, end = 4.dp, top = 6.dp, bottom = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            if (count == 1) "1 shared image: open a session to attach it." else "$count shared images: open a session to attach them.",
            color = c.text,
            style = ClanType.meta,
            modifier = Modifier.weight(1f),
        )
        TextButton(onClick = onDismiss) { Text("Discard", color = c.textMuted, fontSize = 12.sp) }
    }
}

@Composable
private fun ReconnectBanner(host: String, error: String, lastRefreshMs: Long?, onRetry: () -> Unit) {
    val c = Clan.colors
    val cachedNote = lastRefreshMs?.let { ts ->
        val secs = ((System.currentTimeMillis() - ts) / 1000L).coerceAtLeast(0)
        val age = when {
            secs < 60 -> "${secs}s ago"
            secs < 3600 -> "${secs / 60}m ago"
            else -> "${secs / 3600}h ago"
        }
        "Showing cached list ($age) · $error"
    } ?: "Retrying… $error"
    Column(Modifier.fillMaxWidth().background(c.yellowSoft)) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            Icon(Icons.Outlined.WifiOff, null, tint = c.yellow, modifier = Modifier.size(16.dp))
            Spacer(Modifier.width(10.dp))
            Column(Modifier.weight(1f)) {
                Text("Can't reach $host.", color = c.text, fontSize = 13.sp, fontWeight = FontWeight.Medium)
                Text(cachedNote, color = c.textFaint, fontSize = 11.sp, maxLines = 2, overflow = TextOverflow.Ellipsis)
            }
            ClanButton("Reconnect", onRetry, height = 30.dp)
        }
        Box(Modifier.fillMaxWidth().height(1.dp).background(c.yellow.copy(alpha = 0.3f)))
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun AttentionInboxSheet(
    items: List<Pair<dev.clanman.android.data.model.Host, Session>>,
    onOpen: (hostId: String, sessionId: String) -> Unit,
    onApprove: (hostId: String, Session, Boolean) -> Unit,
    onRestart: (hostId: String, sessionId: String) -> Unit,
    onDismiss: () -> Unit,
) {
    val c = Clan.colors
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = sheetState, containerColor = c.surface, scrimColor = c.scrim) {
        Column(
            Modifier
                .fillMaxWidth()
                .navigationBarsPadding()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 20.dp, vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Icon(Icons.Outlined.NotificationsActive, null, tint = c.yellow, modifier = Modifier.size(18.dp))
                Spacer(Modifier.width(8.dp))
                Text("Attention Inbox", style = ClanType.cardTitle, color = c.text, modifier = Modifier.weight(1f))
                Badge("${items.size} waiting", BadgeTone.Yellow)
            }
            if (items.isEmpty()) {
                Text("Everything is running smoothly across your computers.", color = c.textMuted, style = ClanType.body)
            } else {
                items.forEach { (h, s) ->
                    val attention = s.needsAttention
                    val exited = s.status as? SessionStatus.Exited
                    ClanCard(padding = PaddingValues(12.dp)) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            StatusDot(s.status)
                            Spacer(Modifier.width(8.dp))
                            Column(Modifier.weight(1f)) {
                                Text(s.name, color = c.text, fontSize = 14.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                Text(
                                    "${h.name} · ${s.project} · ${relativeTime(s.lastActivityAt)}",
                                    color = c.textFaint,
                                    style = ClanType.monoStyle(11),
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                        }
                        val snippet = attention?.promptSnippet?.ifBlank { attention.reason }
                            ?: exited?.let { "Exited with status ${it.code}" }
                            ?: ""
                        if (snippet.isNotBlank()) {
                            Text(
                                snippet,
                                color = if (attention != null) c.yellow else c.red,
                                fontSize = 12.sp,
                                maxLines = 3,
                                overflow = TextOverflow.Ellipsis,
                                modifier = Modifier.padding(top = 6.dp),
                            )
                        }
                        Row(Modifier.padding(top = 10.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            if (attention != null && attention.isYesNo && attention.input == null) {
                                ClanButton("Approve", { onApprove(h.id, s, true) }, kind = ButtonKind.Success, height = 32.dp)
                                ClanButton("Deny", { onApprove(h.id, s, false) }, kind = ButtonKind.Danger, height = 32.dp)
                            }
                            if (exited != null) {
                                ClanButton("Restart", { onRestart(h.id, s.id) }, kind = ButtonKind.Secondary, icon = Icons.Outlined.Refresh, height = 32.dp)
                            }
                            ClanButton(
                                if (attention != null) "Open prompt" else "Inspect",
                                { onOpen(h.id, s.id) },
                                kind = ButtonKind.Primary,
                                height = 32.dp,
                            )
                        }
                    }
                }
            }
            Spacer(Modifier.height(16.dp))
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun SwipeableSessionRow(
    session: Session,
    hasDraft: Boolean,
    background: androidx.compose.ui.graphics.Color,
    onOpen: () -> Unit,
    onPin: () -> Unit,
    onArchive: () -> Unit,
    onRestart: () -> Unit,
    onApprove: (Boolean) -> Unit,
    onRename: () -> Unit,
    onEnd: () -> Unit,
    onContinue: (() -> Unit)? = null,
) {
    val c = Clan.colors
    val haptic = LocalHapticFeedback.current
    val state = rememberSwipeToDismissBoxState()
    // Trigger the action and snap back instead of dismissing the row.
    androidx.compose.runtime.LaunchedEffect(state.currentValue) {
        when (state.currentValue) {
            SwipeToDismissBoxValue.StartToEnd -> {
                haptic.performHapticFeedback(HapticFeedbackType.LongPress)
                onPin()
                state.reset()
            }
            SwipeToDismissBoxValue.EndToStart -> {
                haptic.performHapticFeedback(HapticFeedbackType.LongPress)
                onArchive()
                state.reset()
            }
            SwipeToDismissBoxValue.Settled -> Unit
        }
    }
    SwipeToDismissBox(
        state = state,
        backgroundContent = {
            val dir = state.dismissDirection
            val (icon, label, align) = when (dir) {
                SwipeToDismissBoxValue.StartToEnd -> Triple(Icons.Outlined.PushPin, if (session.pinned) "Unpin" else "Pin", Alignment.CenterStart)
                SwipeToDismissBoxValue.EndToStart -> Triple(
                    if (session.archived) Icons.Outlined.Unarchive else Icons.Outlined.Archive,
                    if (session.archived) "Unarchive" else "Archive",
                    Alignment.CenterEnd,
                )
                SwipeToDismissBoxValue.Settled -> Triple(null, "", Alignment.Center)
            }
            Box(
                Modifier.fillMaxSize().clip(RoundedCornerShape(ClanRadius.row)).background(c.elevated).padding(horizontal = 18.dp),
                contentAlignment = align,
            ) {
                if (icon != null) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Icon(icon, null, tint = c.text, modifier = Modifier.size(16.dp))
                        Spacer(Modifier.width(6.dp))
                        Text(label, color = c.text, fontSize = 13.sp, fontWeight = FontWeight.Medium)
                    }
                }
            }
        },
    ) {
        SessionRow(session, hasDraft, background, onOpen, onPin, onArchive, onRestart, onApprove, onRename, onEnd, onContinue)
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun SessionRow(
    session: Session,
    hasDraft: Boolean,
    background: androidx.compose.ui.graphics.Color,
    onOpen: () -> Unit,
    onPin: () -> Unit,
    onArchive: () -> Unit,
    onRestart: () -> Unit,
    onApprove: (Boolean) -> Unit,
    onRename: () -> Unit,
    onEnd: () -> Unit,
    onContinue: (() -> Unit)?,
) {
    val c = Clan.colors
    var menu by remember { mutableStateOf(false) }
    val attention = session.needsAttention
    Box {
        Column(
            Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(ClanRadius.row))
                .background(background)
                .combinedClickable(onClick = onOpen, onLongClick = { menu = true })
                .heightIn(min = 52.dp)
                .padding(horizontal = 8.dp, vertical = 8.dp),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                StatusDot(session.status)
                Spacer(Modifier.width(8.dp))
                Text(
                    session.name,
                    color = c.text,
                    fontSize = 15.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                if (hasDraft) {
                    Badge("Draft", BadgeTone.Accent)
                    Spacer(Modifier.width(6.dp))
                }
                if (session.pinned && attention == null) {
                    Icon(Icons.Outlined.PushPin, "Pinned", tint = c.textFaint, modifier = Modifier.size(12.dp))
                    Spacer(Modifier.width(6.dp))
                }
                Text(relativeTime(session.lastActivityAt), color = c.textFaint, fontSize = 12.sp)
            }
            val meta = listOfNotNull(Harness.shortName(session.harness), session.branch, session.modelOverride).joinToString(" · ")
            Text(
                meta,
                color = c.textFaint,
                style = ClanType.monoStyle(11),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.padding(start = 21.dp, top = 2.dp),
            )
            if (session.status is SessionStatus.Exited && attention == null) {
                Row(Modifier.padding(start = 21.dp, top = 8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    ClanButton("Restart", onRestart, kind = ButtonKind.Secondary, icon = Icons.Outlined.Refresh, height = 30.dp)
                }
            }
            if (attention != null) {
                val snippet = attention.promptSnippet.ifBlank { attention.reason }
                if (snippet.isNotBlank()) {
                    Text(
                        snippet,
                        color = c.yellow.copy(alpha = 0.85f),
                        fontSize = 12.sp,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.padding(start = 21.dp, top = 4.dp),
                    )
                }
                Row(Modifier.padding(start = 21.dp, top = 8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    if (attention.isYesNo && attention.input == null) {
                        ClanButton("Approve", { onApprove(true) }, kind = ButtonKind.Success, height = 32.dp)
                        ClanButton("Deny", { onApprove(false) }, kind = ButtonKind.Danger, height = 32.dp)
                    } else {
                        ClanButton("Respond", onOpen, kind = ButtonKind.Primary, height = 32.dp)
                    }
                }
            }
        }
        DropdownMenu(expanded = menu, onDismissRequest = { menu = false }, containerColor = c.surface) {
            DropdownMenuItem(text = { Text("Restart", color = c.text) }, onClick = { menu = false; onRestart() })
            DropdownMenuItem(text = { Text(if (session.pinned) "Unpin" else "Pin", color = c.text) }, onClick = { menu = false; onPin() })
            DropdownMenuItem(text = { Text(if (session.archived) "Unarchive" else "Archive", color = c.text) }, onClick = { menu = false; onArchive() })
            DropdownMenuItem(text = { Text("Rename", color = c.text) }, onClick = { menu = false; onRename() })
            if (onContinue != null) {
                DropdownMenuItem(text = { Text("Continue on…", color = c.text) }, onClick = { menu = false; onContinue() })
            }
            DropdownMenuItem(text = { Text("End session…", color = c.red) }, onClick = { menu = false; onEnd() })
        }
    }
}

@Composable
fun RenameDialog(initial: String, onDismiss: () -> Unit, onSave: (String) -> Unit) {
    val c = Clan.colors
    var name by remember { mutableStateOf(initial) }
    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = c.surface,
        title = { Text("Rename session", color = c.text) },
        text = { ClanTextField(value = name, onValueChange = { name = it }, placeholder = "Session name") },
        confirmButton = {
            TextButton(onClick = { onSave(name) }, enabled = name.isNotBlank()) { Text("Save", color = c.accent) }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel", color = c.textMuted) } },
    )
}
