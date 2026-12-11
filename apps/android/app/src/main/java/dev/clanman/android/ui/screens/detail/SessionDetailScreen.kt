package dev.clanman.android.ui.screens.detail

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.automirrored.outlined.ViewSidebar
import androidx.compose.material.icons.outlined.MoreVert
import androidx.compose.material.icons.outlined.Refresh
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material.icons.outlined.Terminal
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.viewmodel.compose.viewModel
import dev.clanman.android.data.model.Harness
import dev.clanman.android.data.model.SessionStatus
import dev.clanman.android.data.model.UpdateSessionRequest
import dev.clanman.android.data.repo.ClanmanRepository
import dev.clanman.android.ui.components.ButtonKind
import dev.clanman.android.ui.components.ClanButton
import dev.clanman.android.ui.components.ClanIconButton
import dev.clanman.android.ui.components.EmptyState
import dev.clanman.android.ui.components.StatusDot
import dev.clanman.android.ui.screens.sessions.ContinueOnDialog
import dev.clanman.android.ui.screens.sessions.RenameDialog
import dev.clanman.android.ui.theme.Clan
import dev.clanman.android.ui.theme.ClanRadius
import dev.clanman.android.ui.theme.ClanType

/** Tabs shown in the tablet main area; Changes / Agents live in the inspector and Shell in its panel. */
private val TabletTabs = listOf(DetailTab.Chat, DetailTab.Terminal)

/**
 * A session. Phones: toolbar + Chat / Terminal / Shell / Changes / Agents tabs. Tablets
 * ([tablet]): toolbar with Chat / Terminal, the integrated shell docked as a panel, and
 * toggles for the shell panel and the inspector (rendered by the caller via [inspector]).
 */
@Composable
fun SessionDetailScreen(
    repo: ClanmanRepository,
    sessionId: String,
    onBack: (() -> Unit)?,
    onOpenSubagent: (agentId: String, title: String) -> Unit,
    hostId: String? = null,
    onEnded: (() -> Unit)? = onBack,
    onOpenSession: (hostId: String, sessionId: String) -> Unit = { _, _ -> },
    tablet: Boolean = false,
    inspectorOpen: Boolean = false,
    onToggleInspector: (() -> Unit)? = null,
    inspector: (@Composable (SessionDetailViewModel) -> Unit)? = null,
) {
    val c = Clan.colors
    val vm: SessionDetailViewModel = viewModel(key = "session-$hostId-$sessionId") { SessionDetailViewModel(repo, sessionId, hostId) }
    val byHost by repo.sessionsByHost.collectAsState()
    val session = vm.hostId?.let { byHost[it] }?.firstOrNull { it.id == sessionId }
    val rawTab by vm.tab.collectAsState()
    val tab = if (tablet && rawTab !in TabletTabs) DetailTab.Chat else rawTab
    val findOpen by vm.findOpen.collectAsState()
    val diff by vm.diff.collectAsState()
    val subagents by vm.subagents.collectAsState()
    val diffFileCount = if (diff?.isGitRepo == true) diff?.files?.size ?: 0 else 0
    val runningAgents = subagents?.count { it.status == "running" } ?: 0
    val outputs by vm.outputs.collectAsState()
    val shellOpen by vm.shellOpen.collectAsState()
    val settings by repo.settings.collectAsState()
    var menu by remember { mutableStateOf(false) }
    var renaming by remember { mutableStateOf(false) }
    var ending by remember { mutableStateOf(false) }
    var moving by remember { mutableStateOf(false) }
    var killingShell by remember { mutableStateOf(false) }
    val hostCount by repo.hosts.collectAsState()
    val sourceHostId = vm.hostId
    val fullscreen = LocalTerminalFullscreen.current.value &&
        (tab == DetailTab.Terminal || tab == DetailTab.Shell)

    // Poll only while this screen is resumed.
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    DisposableEffect(lifecycle, vm) {
        val obs = LifecycleEventObserver { _, e ->
            when (e) {
                Lifecycle.Event.ON_RESUME -> vm.setActive(true)
                Lifecycle.Event.ON_PAUSE -> vm.setActive(false)
                else -> Unit
            }
        }
        lifecycle.addObserver(obs) // replays ON_RESUME when already resumed
        onDispose {
            lifecycle.removeObserver(obs)
            vm.setActive(false)
        }
    }
    DisposableEffect(vm, inspectorOpen, tablet) {
        vm.onInspectorShown(tablet && inspectorOpen)
        onDispose { vm.onInspectorShown(false) }
    }

    Row(Modifier.fillMaxSize().background(c.canvas)) {
        Column(Modifier.weight(1f).fillMaxSize().statusBarsPadding().imePadding()) {
            if (!fullscreen) {
                // ---- Toolbar
                Row(Modifier.fillMaxWidth().padding(horizontal = 4.dp, vertical = 2.dp), verticalAlignment = Alignment.CenterVertically) {
                    if (onBack != null) ClanIconButton(Icons.AutoMirrored.Outlined.ArrowBack, "Back", onBack) else Spacer(Modifier.width(8.dp))
                    Column(Modifier.weight(1f).padding(horizontal = 4.dp)) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            if (session != null) StatusDot(session.status, size = 6.dp)
                            Spacer(Modifier.width(4.dp))
                            Text(
                                session?.name ?: "Session",
                                color = c.text,
                                fontSize = 15.sp,
                                fontWeight = FontWeight.Medium,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                        if (session != null) {
                            Text(
                                listOfNotNull(Harness.shortName(session.harness), session.branch, session.project).joinToString(" · "),
                                color = c.textFaint,
                                style = ClanType.monoStyle(11),
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                                modifier = Modifier.padding(start = 17.dp),
                            )
                        }
                    }
                    if (session?.status is SessionStatus.Exited) {
                        ClanButton(
                            "Restart",
                            { repo.restartSession(sessionId, hostId = vm.hostId) },
                            kind = ButtonKind.Primary,
                            icon = Icons.Outlined.Refresh,
                            height = 30.dp,
                            modifier = Modifier.padding(end = 4.dp),
                        )
                    }
                    if (tab == DetailTab.Chat) {
                        ClanIconButton(Icons.Outlined.Search, "Find in conversation", vm::toggleFind, active = findOpen)
                    }
                    if (tablet) {
                        SegmentedTabs(TabletTabs, tab, onSelect = vm::selectTab, modifier = Modifier.width(220.dp).padding(horizontal = 6.dp))
                        ClanIconButton(Icons.Outlined.Terminal, if (shellOpen) "Hide shell" else "Show shell", { vm.setShellOpen(!shellOpen) }, active = shellOpen)
                        if (onToggleInspector != null) {
                            ClanIconButton(
                                Icons.AutoMirrored.Outlined.ViewSidebar,
                                if (inspectorOpen) "Hide inspector" else "Show inspector",
                                onToggleInspector,
                                active = inspectorOpen,
                            )
                        }
                    }
                    Box {
                        ClanIconButton(Icons.Outlined.MoreVert, "More", { menu = true })
                        DropdownMenu(expanded = menu, onDismissRequest = { menu = false }, containerColor = c.surface) {
                            if (session != null) {
                                DropdownMenuItem(
                                    text = { Text("Restart session", color = c.text) },
                                    onClick = { menu = false; repo.restartSession(sessionId, hostId = vm.hostId) },
                                )
                                DropdownMenuItem(
                                    text = { Text(if (session.pinned) "Unpin" else "Pin", color = c.text) },
                                    onClick = { menu = false; repo.updateSession(sessionId, UpdateSessionRequest(pinned = !session.pinned), hostId = vm.hostId) },
                                )
                                DropdownMenuItem(
                                    text = { Text(if (session.archived) "Unarchive" else "Archive", color = c.text) },
                                    onClick = { menu = false; repo.updateSession(sessionId, UpdateSessionRequest(archived = !session.archived), hostId = vm.hostId) },
                                )
                                DropdownMenuItem(text = { Text("Rename", color = c.text) }, onClick = { menu = false; renaming = true })
                                if (hostCount.size > 1 && sourceHostId != null) {
                                    DropdownMenuItem(text = { Text("Continue on…", color = c.text) }, onClick = { menu = false; moving = true })
                                }
                                if (tab == DetailTab.Shell || (tablet && shellOpen)) {
                                    DropdownMenuItem(text = { Text("Close shell…", color = c.text) }, onClick = { menu = false; killingShell = true })
                                }
                                DropdownMenuItem(text = { Text("End session…", color = c.red) }, onClick = { menu = false; ending = true })
                            }
                        }
                    }
                }

                if (!tablet) SegmentedTabs(
                    items = DetailTab.entries,
                    selected = tab,
                    onSelect = vm::selectTab,
                    modifier = Modifier.padding(horizontal = 12.dp, vertical = 6.dp),
                    label = { t ->
                        when (t) {
                            DetailTab.Changes -> if (diffFileCount > 0) "${t.label}·$diffFileCount" else t.label
                            DetailTab.Agents -> if (runningAgents > 0) "${t.label}·$runningAgents" else t.label
                            DetailTab.Files -> filesLabel(t.label, outputs)
                            else -> t.label
                        }
                    },
                )
                Box(Modifier.fillMaxWidth().height(1.dp).background(c.hairline))
            }

            if (session == null) {
                EmptyState(
                    icon = Icons.AutoMirrored.Outlined.ArrowBack,
                    title = "Session not found",
                    description = "It may have ended, or it lives on another computer.",
                )
                return@Column
            }

            val content: @Composable () -> Unit = {
                when (tab) {
                    DetailTab.Chat -> ChatTab(
                        vm = vm,
                        session = session,
                        onReviewChanges = {
                            if (tablet) {
                                vm.selectInspector(InspectorTab.Changes)
                                if (!inspectorOpen) onToggleInspector?.invoke()
                            } else {
                                vm.selectTab(DetailTab.Changes)
                            }
                        },
                    )
                    DetailTab.Terminal -> TerminalTab(vm, TerminalKind.Agent)
                    DetailTab.Shell -> TerminalTab(vm, TerminalKind.Shell)
                    DetailTab.Changes -> ChangesTab(vm)
                    DetailTab.Files -> FilesTab(vm)
                    DetailTab.Agents -> AgentsTab(vm, onOpenSubagent)
                }
            }
            Box(Modifier.weight(1f).fillMaxWidth()) {
                if (tablet) {
                    ShellPanelHost(
                        vm = vm,
                        dock = settings.shellPanel,
                        workspace = session.workspacePath,
                        onDock = { d -> repo.updateSettings { setShellPanel(d) } },
                        onKill = { killingShell = true },
                        hidden = fullscreen,
                        content = content,
                    )
                } else {
                    content()
                }
            }
        }
        if (tablet && inspectorOpen && !fullscreen && session != null && inspector != null) {
            inspector(vm)
        }
    }

    if (renaming && session != null) {
        RenameDialog(session.name, onDismiss = { renaming = false }) { name ->
            repo.updateSession(sessionId, UpdateSessionRequest(name = name), "Couldn't rename", hostId = vm.hostId)
            renaming = false
        }
    }
    if (moving && session != null && sourceHostId != null) {
        ContinueOnDialog(
            repo = repo,
            sourceHostId = sourceHostId,
            session = session,
            onDismiss = { moving = false },
            onDone = { target, id -> moving = false; onOpenSession(target, id) },
        )
    }
    if (killingShell) {
        AlertDialog(
            onDismissRequest = { killingShell = false },
            containerColor = c.surface,
            title = { Text("Close the shell?", color = c.text) },
            text = { Text("This ends the shell and anything still running in it. Opening it again starts a fresh one.", color = c.textMuted) },
            confirmButton = {
                TextButton(onClick = { killingShell = false; vm.killShell(close = tablet) }) { Text("Close shell", color = c.red) }
            },
            dismissButton = { TextButton(onClick = { killingShell = false }) { Text("Cancel", color = c.textMuted) } },
        )
    }
    if (ending && session != null) {
        AlertDialog(
            onDismissRequest = { ending = false },
            containerColor = c.surface,
            title = { Text("End ${session.name}?", color = c.text) },
            text = { Text("This kills the tmux session and the agent running in it.", color = c.textMuted) },
            confirmButton = {
                TextButton(onClick = {
                    ending = false
                    repo.deleteSession(sessionId, hostId = vm.hostId)
                    onEnded?.invoke()
                }) { Text("End session", color = c.red) }
            },
            dismissButton = { TextButton(onClick = { ending = false }) { Text("Cancel", color = c.textMuted) } },
        )
    }
}

/** Segmented control: panel track, 60% border, elevated thumb for the selected segment. */
@Composable
fun <T> SegmentedTabs(
    items: List<T>,
    selected: T,
    onSelect: (T) -> Unit,
    modifier: Modifier = Modifier,
    label: (T) -> String = { (it as? DetailTab)?.label ?: (it as? InspectorTab)?.label ?: it.toString() },
) {
    val c = Clan.colors
    val shape = RoundedCornerShape(ClanRadius.segmented)
    Row(
        modifier
            .fillMaxWidth()
            .clip(shape)
            .background(c.panel)
            .border(1.dp, c.cardOutline, shape)
            .padding(2.dp),
    ) {
        items.forEach { t ->
            val isSel = t == selected
            Box(
                Modifier
                    .weight(1f)
                    .clip(RoundedCornerShape(ClanRadius.control))
                    .background(if (isSel) c.elevated else c.panel)
                    .clickable { onSelect(t) }
                    .padding(vertical = 7.dp),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    label(t),
                    color = if (isSel) c.text else c.textMuted,
                    fontSize = 13.sp,
                    fontWeight = if (isSel) FontWeight.Medium else FontWeight.Normal,
                    maxLines = 1,
                )
            }
        }
    }
}
