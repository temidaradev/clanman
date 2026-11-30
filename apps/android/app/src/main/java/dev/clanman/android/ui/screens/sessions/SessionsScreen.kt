package dev.clanman.android.ui.screens.sessions

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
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
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.Archive
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.ExpandMore
import androidx.compose.material.icons.outlined.PushPin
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
import androidx.compose.material3.SwipeToDismissBox
import androidx.compose.material3.SwipeToDismissBoxValue
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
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
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.clanman.android.data.model.Harness
import dev.clanman.android.data.model.Session
import dev.clanman.android.data.model.UpdateSessionRequest
import dev.clanman.android.data.repo.ClanmanRepository
import dev.clanman.android.ui.components.ButtonKind
import dev.clanman.android.ui.components.ClanButton
import dev.clanman.android.ui.components.ClanIconButton
import dev.clanman.android.ui.components.ClanTextField
import dev.clanman.android.ui.components.Dot
import dev.clanman.android.ui.components.EmptyState
import dev.clanman.android.ui.components.SectionLabel
import dev.clanman.android.ui.components.StatusDot
import dev.clanman.android.ui.components.reachabilityColor
import dev.clanman.android.ui.components.relativeTime
import dev.clanman.android.ui.screens.hosts.HostSwitcherSheet
import dev.clanman.android.ui.theme.Clan
import dev.clanman.android.ui.theme.ClanRadius
import dev.clanman.android.ui.theme.ClanType

private data class SessionGroups(
    val attention: List<Session>,
    val pinned: List<Session>,
    val projects: List<Pair<String, List<Session>>>,
    val archived: List<Session>,
)

private fun group(sessions: List<Session>): SessionGroups {
    val byRecent = sessions.sortedByDescending { it.lastActivityAt }
    val live = byRecent.filterNot { it.archived }
    val attention = live.filter { it.needsAttention != null }.sortedByDescending { it.pinned }
    val rest = live.filter { it.needsAttention == null }
    val pinned = rest.filter { it.pinned }
    val projects = rest.filterNot { it.pinned }.groupBy { it.project }.toList()
    return SessionGroups(attention, pinned, projects, byRecent.filter { it.archived })
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SessionsScreen(
    repo: ClanmanRepository,
    onOpenSession: (String) -> Unit,
    onManageHosts: () -> Unit,
) {
    val c = Clan.colors
    val sessions by repo.sessions.collectAsState()
    val host by repo.currentHost.collectAsState()
    val hostStatus by repo.hostStatus.collectAsState()
    val error by repo.sessionsError.collectAsState()
    val refreshing by repo.refreshing.collectAsState()
    var searching by rememberSaveable { mutableStateOf(false) }
    var query by rememberSaveable { mutableStateOf("") }
    var showArchived by rememberSaveable { mutableStateOf(false) }
    var showSwitcher by remember { mutableStateOf(false) }
    var showNew by remember { mutableStateOf(false) }
    var renaming by remember { mutableStateOf<Session?>(null) }
    var ending by remember { mutableStateOf<Session?>(null) }
    val focus = remember { FocusRequester() }

    val groups = remember(sessions) { group(sessions) }
    val results = remember(sessions, query) {
        val q = query.trim().lowercase()
        if (q.isEmpty()) emptyList() else sessions.filter {
            it.name.lowercase().contains(q) || it.project.lowercase().contains(q) ||
                (it.branch?.lowercase()?.contains(q) == true) || it.harness.contains(q)
        }
    }

    Box(Modifier.fillMaxSize().background(c.canvas)) {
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
                    Dot(reachabilityColor(host?.let { hostStatus[it.id]?.reachability }))
                    Spacer(Modifier.width(6.dp))
                    Text(host?.name ?: "No host", color = c.textMuted, fontSize = 13.sp, fontWeight = FontWeight.Medium, maxLines = 1)
                    Icon(Icons.Outlined.UnfoldMore, "Switch host", tint = c.textFaint, modifier = Modifier.size(16.dp))
                }
                Spacer(Modifier.weight(1f))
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
                    placeholder = "Search sessions",
                    leading = { Icon(Icons.Outlined.Search, null, tint = c.textFaint, modifier = Modifier.size(16.dp)) },
                    modifier = Modifier.padding(horizontal = 16.dp, vertical = 6.dp).focusRequester(focus),
                )
                androidx.compose.runtime.LaunchedEffect(Unit) { runCatching { focus.requestFocus() } }
            }
            if (error != null && host != null) ReconnectBanner(host!!.name, error!!) { repo.refreshSessions() }

            PullToRefreshBox(
                isRefreshing = refreshing,
                onRefresh = { repo.refreshSessions() },
                modifier = Modifier.fillMaxSize(),
            ) {
                LazyColumn(
                    Modifier.fillMaxSize(),
                    contentPadding = PaddingValues(start = 8.dp, end = 8.dp, top = 4.dp, bottom = 96.dp),
                ) {
                    val row: @Composable (Session) -> Unit = { s ->
                        SwipeableSessionRow(
                            session = s,
                            onOpen = { onOpenSession(s.id) },
                            onPin = { repo.updateSession(s.id, UpdateSessionRequest(pinned = !s.pinned)) },
                            onArchive = { repo.updateSession(s.id, UpdateSessionRequest(archived = !s.archived)) },
                            onApprove = { yes -> repo.approve(s, yes) },
                            onRename = { renaming = s },
                            onEnd = { ending = s },
                        )
                    }
                    if (query.isNotBlank()) {
                        section("results", "Results", results, row)
                        if (results.isEmpty()) item("no-results") {
                            Text("No sessions match \"$query\".", color = c.textFaint, style = ClanType.body, modifier = Modifier.padding(16.dp))
                        }
                    } else {
                        if (sessions.isEmpty() && error == null) {
                            item("empty") {
                                EmptyState(
                                    icon = Icons.Outlined.Terminal,
                                    title = "No sessions yet",
                                    description = "Start an agent in a workspace on ${host?.name ?: "this computer"}.",
                                    action = { ClanButton("New session", { showNew = true }, kind = ButtonKind.Primary, icon = Icons.Outlined.Add) },
                                )
                            }
                        }
                        section("attention", "Needs attention", groups.attention, row)
                        section("pinned", "Pinned", groups.pinned, row)
                        groups.projects.forEach { (project, list) -> section("p-$project", project, list, row) }
                        if (groups.archived.isNotEmpty()) {
                            item("archived-header") {
                                Row(
                                    Modifier
                                        .fillMaxWidth()
                                        .clip(RoundedCornerShape(ClanRadius.row))
                                        .clickable { showArchived = !showArchived }
                                        .padding(start = 12.dp, end = 12.dp, top = 18.dp, bottom = 6.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                ) {
                                    Text("Archived", style = ClanType.label.copy(fontWeight = FontWeight.SemiBold), color = c.textFaint)
                                    Spacer(Modifier.width(4.dp))
                                    Icon(
                                        Icons.Outlined.ExpandMore,
                                        null,
                                        tint = c.textFaint,
                                        modifier = Modifier.size(14.dp).rotate(if (showArchived) 0f else -90f),
                                    )
                                    Spacer(Modifier.weight(1f))
                                    if (!showArchived) Text("${groups.archived.size}", color = c.textFaint, fontSize = 11.sp)
                                }
                            }
                            if (showArchived) {
                                items(groups.archived, key = { "archived-${it.id}" }) { s ->
                                    Box(Modifier.alpha(0.7f)) { row(s) }
                                }
                            }
                        }
                    }
                }
            }
        }

        if (host != null) {
            FloatingActionButton(
                onClick = { showNew = true },
                containerColor = c.accent,
                contentColor = c.onAccent,
                shape = RoundedCornerShape(16.dp),
                modifier = Modifier.align(Alignment.BottomEnd).padding(20.dp),
            ) { Icon(Icons.Outlined.Add, "New session") }
        }
    }

    if (showSwitcher) HostSwitcherSheet(repo, onManage = onManageHosts, onDismiss = { showSwitcher = false })
    if (showNew) {
        NewSessionSheet(
            repo = repo,
            onDismiss = { showNew = false },
            onCreated = { s -> showNew = false; onOpenSession(s.id) },
        )
    }
    renaming?.let { s ->
        RenameDialog(s.name, onDismiss = { renaming = null }) { name ->
            repo.updateSession(s.id, UpdateSessionRequest(name = name), "Couldn't rename")
            renaming = null
        }
    }
    ending?.let { s ->
        AlertDialog(
            onDismissRequest = { ending = null },
            containerColor = c.surface,
            title = { Text("End ${s.name}?", color = c.text) },
            text = { Text("This kills the tmux session and the agent running in it.", color = c.textMuted) },
            confirmButton = {
                TextButton(onClick = { repo.deleteSession(s.id); ending = null }) { Text("End session", color = c.red) }
            },
            dismissButton = { TextButton(onClick = { ending = null }) { Text("Cancel", color = c.textMuted) } },
        )
    }
}

private fun LazyListScope.section(
    key: String,
    title: String,
    list: List<Session>,
    row: @Composable (Session) -> Unit,
) {
    if (list.isEmpty()) return
    item("h-$key") {
        SectionLabel(title, Modifier.padding(start = 12.dp, end = 12.dp, top = 18.dp, bottom = 6.dp))
    }
    items(list, key = { "$key-${it.id}" }) { row(it) }
}

@Composable
private fun ReconnectBanner(host: String, error: String, onRetry: () -> Unit) {
    val c = Clan.colors
    Column(Modifier.fillMaxWidth().background(c.yellowSoft)) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            Icon(Icons.Outlined.WifiOff, null, tint = c.yellow, modifier = Modifier.size(16.dp))
            Spacer(Modifier.width(10.dp))
            Column(Modifier.weight(1f)) {
                Text("Can't reach $host.", color = c.text, fontSize = 13.sp, fontWeight = FontWeight.Medium)
                Text("Retrying… $error", color = c.textFaint, fontSize = 11.sp, maxLines = 2, overflow = TextOverflow.Ellipsis)
            }
            ClanButton("Reconnect", onRetry, height = 30.dp)
        }
        Box(Modifier.fillMaxWidth().height(1.dp).background(c.yellow.copy(alpha = 0.3f)))
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun SwipeableSessionRow(
    session: Session,
    onOpen: () -> Unit,
    onPin: () -> Unit,
    onArchive: () -> Unit,
    onApprove: (Boolean) -> Unit,
    onRename: () -> Unit,
    onEnd: () -> Unit,
) {
    val c = Clan.colors
    val state = rememberSwipeToDismissBoxState()
    // Trigger the action and snap back instead of dismissing the row.
    androidx.compose.runtime.LaunchedEffect(state.currentValue) {
        when (state.currentValue) {
            SwipeToDismissBoxValue.StartToEnd -> { onPin(); state.reset() }
            SwipeToDismissBoxValue.EndToStart -> { onArchive(); state.reset() }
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
        SessionRow(session, onOpen, onPin, onArchive, onApprove, onRename, onEnd)
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun SessionRow(
    session: Session,
    onOpen: () -> Unit,
    onPin: () -> Unit,
    onArchive: () -> Unit,
    onApprove: (Boolean) -> Unit,
    onRename: () -> Unit,
    onEnd: () -> Unit,
) {
    val c = Clan.colors
    var menu by remember { mutableStateOf(false) }
    val attention = session.needsAttention
    Box {
        Column(
            Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(ClanRadius.row))
                .background(c.canvas)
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
                    ClanButton("Approve", { onApprove(true) }, kind = ButtonKind.Success, height = 32.dp)
                    ClanButton("Deny", { onApprove(false) }, kind = ButtonKind.Danger, height = 32.dp)
                }
            }
        }
        DropdownMenu(expanded = menu, onDismissRequest = { menu = false }, containerColor = c.surface) {
            DropdownMenuItem(text = { Text(if (session.pinned) "Unpin" else "Pin", color = c.text) }, onClick = { menu = false; onPin() })
            DropdownMenuItem(text = { Text(if (session.archived) "Unarchive" else "Archive", color = c.text) }, onClick = { menu = false; onArchive() })
            DropdownMenuItem(text = { Text("Rename", color = c.text) }, onClick = { menu = false; onRename() })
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
