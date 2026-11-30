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
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.outlined.MoreVert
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
import dev.clanman.android.data.model.UpdateSessionRequest
import dev.clanman.android.data.repo.ClanmanRepository
import dev.clanman.android.ui.screens.sessions.ContinueOnDialog
import dev.clanman.android.ui.components.ClanIconButton
import dev.clanman.android.ui.components.EmptyState
import dev.clanman.android.ui.components.StatusDot
import dev.clanman.android.ui.screens.sessions.RenameDialog
import dev.clanman.android.ui.theme.Clan
import dev.clanman.android.ui.theme.ClanRadius
import dev.clanman.android.ui.theme.ClanType

@Composable
fun SessionDetailScreen(
    repo: ClanmanRepository,
    sessionId: String,
    onBack: () -> Unit,
    onOpenSubagent: (agentId: String, title: String) -> Unit,
    onOpenSession: (hostId: String, sessionId: String) -> Unit = { _, _ -> },
) {
    val c = Clan.colors
    val vm: SessionDetailViewModel = viewModel(key = "session-$sessionId") { SessionDetailViewModel(repo, sessionId) }
    val sessions by repo.sessions.collectAsState()
    val session = sessions.firstOrNull { it.id == sessionId }
    val tab by vm.tab.collectAsState()
    var menu by remember { mutableStateOf(false) }
    var renaming by remember { mutableStateOf(false) }
    var ending by remember { mutableStateOf(false) }
    var moving by remember { mutableStateOf(false) }
    val hostCount by repo.hosts.collectAsState()
    val sourceHostId = remember { repo.openHost()?.id }

    // Poll only while this screen is resumed.
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    DisposableEffect(lifecycle) {
        val obs = LifecycleEventObserver { _, e ->
            when (e) {
                Lifecycle.Event.ON_RESUME -> vm.setActive(true)
                Lifecycle.Event.ON_PAUSE -> vm.setActive(false)
                else -> Unit
            }
        }
        lifecycle.addObserver(obs)
        onDispose {
            lifecycle.removeObserver(obs)
            vm.setActive(false)
        }
    }

    Column(Modifier.fillMaxSize().background(c.canvas).statusBarsPadding().imePadding()) {
        // ---- Toolbar
        Row(Modifier.fillMaxWidth().padding(horizontal = 4.dp, vertical = 2.dp), verticalAlignment = Alignment.CenterVertically) {
            ClanIconButton(Icons.AutoMirrored.Outlined.ArrowBack, "Back", onBack)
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
            Box {
                ClanIconButton(Icons.Outlined.MoreVert, "More", { menu = true })
                DropdownMenu(expanded = menu, onDismissRequest = { menu = false }, containerColor = c.surface) {
                    if (session != null) {
                        DropdownMenuItem(
                            text = { Text(if (session.pinned) "Unpin" else "Pin", color = c.text) },
                            onClick = { menu = false; repo.updateSession(sessionId, UpdateSessionRequest(pinned = !session.pinned)) },
                        )
                        DropdownMenuItem(
                            text = { Text(if (session.archived) "Unarchive" else "Archive", color = c.text) },
                            onClick = { menu = false; repo.updateSession(sessionId, UpdateSessionRequest(archived = !session.archived)) },
                        )
                        DropdownMenuItem(text = { Text("Rename", color = c.text) }, onClick = { menu = false; renaming = true })
                        if (hostCount.size > 1 && sourceHostId != null) {
                            DropdownMenuItem(text = { Text("Continue on…", color = c.text) }, onClick = { menu = false; moving = true })
                        }
                        DropdownMenuItem(text = { Text("End session…", color = c.red) }, onClick = { menu = false; ending = true })
                    }
                }
            }
        }

        SegmentedTabs(tab, onSelect = vm::selectTab, modifier = Modifier.padding(horizontal = 12.dp, vertical = 6.dp))
        Box(Modifier.fillMaxWidth().height(1.dp).background(c.hairline))

        if (session == null) {
            EmptyState(
                icon = Icons.AutoMirrored.Outlined.ArrowBack,
                title = "Session not found",
                description = "It may have ended, or it lives on another computer.",
            )
            return@Column
        }

        Box(Modifier.weight(1f).fillMaxWidth()) {
            when (tab) {
                DetailTab.Chat -> ChatTab(vm, session)
                DetailTab.Terminal -> TerminalTab(repo, session)
                DetailTab.Changes -> ChangesTab(vm)
                DetailTab.Agents -> AgentsTab(vm, onOpenSubagent)
            }
        }
    }

    if (renaming && session != null) {
        RenameDialog(session.name, onDismiss = { renaming = false }) { name ->
            repo.updateSession(sessionId, UpdateSessionRequest(name = name), "Couldn't rename")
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
    if (ending && session != null) {
        AlertDialog(
            onDismissRequest = { ending = false },
            containerColor = c.surface,
            title = { Text("End ${session.name}?", color = c.text) },
            text = { Text("This kills the tmux session and the agent running in it.", color = c.textMuted) },
            confirmButton = {
                TextButton(onClick = { ending = false; repo.deleteSession(sessionId); onBack() }) { Text("End session", color = c.red) }
            },
            dismissButton = { TextButton(onClick = { ending = false }) { Text("Cancel", color = c.textMuted) } },
        )
    }
}

/** Segmented control: panel track, 60% border, elevated thumb for the selected segment. */
@Composable
fun SegmentedTabs(selected: DetailTab, onSelect: (DetailTab) -> Unit, modifier: Modifier = Modifier) {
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
        DetailTab.entries.forEach { t ->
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
                    t.label,
                    color = if (isSel) c.text else c.textMuted,
                    fontSize = 13.sp,
                    fontWeight = if (isSel) FontWeight.Medium else FontWeight.Normal,
                )
            }
        }
    }
}
