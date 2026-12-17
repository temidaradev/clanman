package dev.clanman.android.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Computer
import androidx.compose.material.icons.outlined.DataUsage
import androidx.compose.material.icons.outlined.Hub
import androidx.compose.material.icons.outlined.NotificationsActive
import androidx.compose.material.icons.outlined.Refresh
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material.icons.outlined.Terminal
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.ViewModelStore
import androidx.lifecycle.ViewModelStoreOwner
import androidx.lifecycle.viewmodel.compose.LocalViewModelStoreOwner
import dev.clanman.android.data.model.Harness
import dev.clanman.android.data.model.SessionStatus
import dev.clanman.android.data.repo.ClanmanRepository
import dev.clanman.android.data.update.AppUpdater
import dev.clanman.android.ui.components.Badge
import dev.clanman.android.ui.components.BadgeTone
import dev.clanman.android.ui.components.ButtonKind
import dev.clanman.android.ui.components.ClanButton
import dev.clanman.android.ui.components.ClanCard
import dev.clanman.android.ui.components.EmptyState
import dev.clanman.android.ui.components.StatusDot
import dev.clanman.android.ui.components.UpdateBanner
import dev.clanman.android.ui.components.relativeTime
import dev.clanman.android.ui.screens.detail.Inspector
import dev.clanman.android.ui.screens.detail.LocalTerminalFullscreen
import dev.clanman.android.ui.screens.detail.SessionDetailScreen
import dev.clanman.android.ui.screens.detail.SubagentTranscriptScreen
import dev.clanman.android.ui.screens.hosts.HostsScreen
import dev.clanman.android.ui.screens.sessions.SessionsScreen
import dev.clanman.android.ui.screens.settings.SettingsScreen
import dev.clanman.android.ui.screens.akort.AkortScreen
import dev.clanman.android.ui.screens.usage.UsageScreen
import dev.clanman.android.ui.theme.Clan
import dev.clanman.android.ui.theme.ClanRadius
import dev.clanman.android.ui.theme.ClanType

/** What the tablet main area shows. */
sealed interface TabletPage {
    data object Home : TabletPage
    data class Session(val hostId: String, val id: String) : TabletPage
    data class Subagent(val hostId: String, val sessionId: String, val agentId: String, val title: String) : TabletPage
    data object Usage : TabletPage
    data object Akort : TabletPage
    data object Settings : TabletPage
    data object Hosts : TabletPage

    companion object {
        val saver: Saver<TabletPage, List<String>> = Saver(
            save = { p ->
                when (p) {
                    Home -> listOf("home")
                    is Session -> listOf("session", p.hostId, p.id)
                    is Subagent -> listOf("subagent", p.hostId, p.sessionId, p.agentId, p.title)
                    Usage -> listOf("usage")
                    Akort -> listOf("akort")
                    Settings -> listOf("settings")
                    Hosts -> listOf("hosts")
                }
            },
            restore = { l ->
                when (l.firstOrNull()) {
                    "session" -> Session(l[1], l[2])
                    "subagent" -> Subagent(l[1], l[2], l[3], l[4])
                    "usage" -> Usage
                    "akort" -> Akort
                    "settings" -> Settings
                    "hosts" -> Hosts
                    else -> Home
                }
            },
        )
    }
}

/** The tablet main area's page, hoisted so the phone layout can hand over the open session. */
class TabletNav(state: MutableState<TabletPage>) {
    var page: TabletPage by state
}

/**
 * Desktop-style layout for tablets and wide windows: a permanent sidebar with every
 * machine's sessions (grouped, with search), the session in the main area (Chat / Terminal
 * plus the shell panel) and an optional inspector (Changes / Agents / Usage) on the right.
 */
@Composable
fun TabletRoot(
    repo: ClanmanRepository,
    updater: AppUpdater,
    nav: TabletNav,
    widthDp: Dp,
) {
    val c = Clan.colors
    val fullscreenState = LocalTerminalFullscreen.current
    var inspectorOpen by rememberSaveable { mutableStateOf(widthDp >= 1000.dp) }
    val sidebarWidth = if (widthDp >= 1000.dp) 300.dp else 264.dp
    val inspectorWidth = if (widthDp >= 1200.dp) 380.dp else 340.dp
    val page = nav.page
    val fullscreen = fullscreenState.value && page is TabletPage.Session
    var previous by remember { mutableStateOf<TabletPage>(TabletPage.Home) }
    fun go(p: TabletPage) {
        if (p != nav.page) {
            previous = nav.page
            if (p !is TabletPage.Session) fullscreenState.value = false
        }
        nav.page = p
    }

    BackHandler(enabled = page !is TabletPage.Home) {
        go(
            when (page) {
                is TabletPage.Subagent -> TabletPage.Session(page.hostId, page.sessionId)
                is TabletPage.Session -> TabletPage.Home
                else -> previous.takeIf { it != page } ?: TabletPage.Home
            },
        )
    }

    Row(Modifier.fillMaxSize().background(c.canvas)) {
        if (!fullscreen) {
            Row(Modifier.width(sidebarWidth).fillMaxHeight()) {
                Column(Modifier.weight(1f).fillMaxHeight().background(c.panel).statusBarsPadding().navigationBarsPadding()) {
                    Box(Modifier.weight(1f).fillMaxWidth()) {
                        SessionsScreen(
                            repo = repo,
                            onOpenSession = { hostId, id ->
                                repo.selectHost(hostId)
                                go(TabletPage.Session(hostId, id))
                            },
                            onManageHosts = { go(TabletPage.Hosts) },
                            selected = (page as? TabletPage.Session)?.let { it.hostId to it.id },
                            sidebar = true,
                            banner = { UpdateBanner(updater, onOpenDetails = { go(TabletPage.Settings) }) },
                        )
                    }
                    Box(Modifier.fillMaxWidth().height(1.dp).background(c.hairline))
                    Column(Modifier.padding(horizontal = 8.dp, vertical = 6.dp)) {
                        NavRow(Icons.Outlined.Hub, "Akort", page == TabletPage.Akort) { go(TabletPage.Akort) }
                        NavRow(Icons.Outlined.DataUsage, "Usage", page == TabletPage.Usage) { go(TabletPage.Usage) }
                        NavRow(Icons.Outlined.Computer, "Computers", page == TabletPage.Hosts) { go(TabletPage.Hosts) }
                        NavRow(Icons.Outlined.Settings, "Settings", page == TabletPage.Settings) { go(TabletPage.Settings) }
                    }
                }
                Box(Modifier.width(1.dp).fillMaxHeight().background(c.hairline))
            }
        }
        Box(Modifier.weight(1f).fillMaxHeight()) {
            when (page) {
                TabletPage.Home -> TabletResumeWorkHome(
                    repo = repo,
                    onOpenSession = { hostId, id ->
                        repo.selectHost(hostId)
                        go(TabletPage.Session(hostId, id))
                    },
                )
                is TabletPage.Session -> ScopedViewModels(page.hostId to page.id) {
                    Box(Modifier.navigationBarsPadding()) {
                        SessionDetailScreen(
                            repo = repo,
                            sessionId = page.id,
                            hostId = page.hostId,
                            onBack = null,
                            onEnded = { go(TabletPage.Home) },
                            onOpenSubagent = { agentId, title -> go(TabletPage.Subagent(page.hostId, page.id, agentId, title)) },
                            onOpenSession = { hostId, id ->
                                repo.selectHost(hostId)
                                go(TabletPage.Session(hostId, id))
                            },
                            tablet = true,
                            inspectorOpen = inspectorOpen,
                            onToggleInspector = { inspectorOpen = !inspectorOpen },
                            inspector = { vm ->
                                Inspector(vm, onOpenSubagent = { agentId, title -> go(TabletPage.Subagent(page.hostId, page.id, agentId, title)) }, width = inspectorWidth)
                            },
                        )
                    }
                }
                is TabletPage.Subagent -> SubagentTranscriptScreen(
                    repo,
                    page.sessionId,
                    page.agentId,
                    page.title,
                    onBack = { go(TabletPage.Session(page.hostId, page.sessionId)) },
                )
                TabletPage.Usage -> Box(Modifier.statusBarsPadding().navigationBarsPadding()) { UsageScreen(repo) }
                TabletPage.Akort -> Box(Modifier.statusBarsPadding().navigationBarsPadding()) { AkortScreen(repo) }
                TabletPage.Settings -> Box(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding(), contentAlignment = Alignment.TopCenter) {
                    Box(Modifier.fillMaxHeight().widthIn(max = 620.dp)) {
                        SettingsScreen(repo, onManageHosts = { go(TabletPage.Hosts) }, updater = updater)
                    }
                }
                TabletPage.Hosts -> Box(Modifier.navigationBarsPadding()) {
                    HostsScreen(repo, onBack = { go(previous.takeIf { it != TabletPage.Hosts } ?: TabletPage.Home) })
                }
            }
        }
    }
}

@Composable
private fun TabletResumeWorkHome(
    repo: ClanmanRepository,
    onOpenSession: (hostId: String, sessionId: String) -> Unit,
) {
    val c = Clan.colors
    val hosts by repo.hosts.collectAsState()
    val byHost by repo.sessionsByHost.collectAsState()
    val drafts by repo.drafts.collectAsState()
    val allActive = remember(hosts, byHost) {
        hosts.flatMap { h -> byHost[h.id].orEmpty().filterNot { it.archived }.map { h to it } }
            .sortedByDescending { it.second.lastActivityAt }
    }
    val waiting = remember(allActive) {
        allActive.filter { (_, s) ->
            s.needsAttention != null || (s.status as? SessionStatus.Exited)?.code?.let { it != 0 } == true
        }
    }
    if (allActive.isEmpty()) {
        Box(Modifier.fillMaxSize().statusBarsPadding(), contentAlignment = Alignment.Center) {
            EmptyState(
                icon = Icons.Outlined.Terminal,
                title = "No session open",
                description = "Pick a session on the left, or start a new one with +.",
            )
        }
        return
    }
    Box(
        Modifier
            .fillMaxSize()
            .statusBarsPadding()
            .navigationBarsPadding()
            .verticalScroll(rememberScrollState())
            .padding(24.dp),
        contentAlignment = Alignment.TopCenter,
    ) {
        Column(Modifier.widthIn(max = 680.dp).fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(18.dp)) {
            Text("Resume Work", style = ClanType.pageTitle, color = c.text)
            if (waiting.isNotEmpty()) {
                ClanCard(padding = PaddingValues(16.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Icon(Icons.Outlined.NotificationsActive, null, tint = c.yellow, modifier = Modifier.size(16.dp))
                        Spacer(Modifier.width(8.dp))
                        Text("Attention Inbox", style = ClanType.cardTitle, color = c.text, modifier = Modifier.weight(1f))
                        Badge("${waiting.size} waiting", BadgeTone.Yellow)
                    }
                    Spacer(Modifier.height(10.dp))
                    waiting.forEach { (h, s) ->
                        val attention = s.needsAttention
                        Row(
                            Modifier
                                .fillMaxWidth()
                                .padding(vertical = 4.dp)
                                .clip(RoundedCornerShape(ClanRadius.row))
                                .background(c.panel)
                                .clickable { onOpenSession(h.id, s.id) }
                                .padding(10.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            StatusDot(s.status)
                            Spacer(Modifier.width(10.dp))
                            Column(Modifier.weight(1f)) {
                                Text(s.name, color = c.text, fontSize = 14.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                Text(
                                    "${h.name} · ${s.project} · ${attention?.reason ?: "Exited"}",
                                    color = c.textMuted,
                                    fontSize = 12.sp,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                            if (s.status is SessionStatus.Exited) {
                                ClanButton("Restart", { repo.restartSession(s.id, hostId = h.id) }, kind = ButtonKind.Secondary, icon = Icons.Outlined.Refresh, height = 30.dp)
                                Spacer(Modifier.width(6.dp))
                            }
                            ClanButton(if (attention != null) "Open prompt" else "Inspect", { onOpenSession(h.id, s.id) }, kind = ButtonKind.Primary, height = 30.dp)
                        }
                    }
                }
            }
            ClanCard(padding = PaddingValues(16.dp)) {
                Text("Recent sessions", style = ClanType.cardTitle, color = c.text)
                Spacer(Modifier.height(10.dp))
                allActive.take(6).forEach { (h, s) ->
                    val hasDraft = drafts[repo.draftKey(h.id, s.id)]?.isNotBlank() == true
                    Row(
                        Modifier
                            .fillMaxWidth()
                            .padding(vertical = 4.dp)
                            .clip(RoundedCornerShape(ClanRadius.row))
                            .background(c.panel)
                            .clickable { onOpenSession(h.id, s.id) }
                            .padding(10.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        StatusDot(s.status)
                        Spacer(Modifier.width(10.dp))
                        Column(Modifier.weight(1f)) {
                            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                                Text(s.name, color = c.text, fontSize = 14.sp, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                if (hasDraft) Badge("Draft", BadgeTone.Accent)
                            }
                            Text(
                                "${h.name} · ${Harness.shortName(s.harness)} · ${s.project} · ${relativeTime(s.lastActivityAt)}",
                                color = c.textFaint,
                                style = ClanType.monoStyle(11),
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                        ClanButton("Resume", { onOpenSession(h.id, s.id) }, kind = ButtonKind.Secondary, height = 30.dp)
                    }
                }
            }
        }
    }
}

@Composable
private fun NavRow(icon: ImageVector, label: String, selected: Boolean, onClick: () -> Unit) {
    val c = Clan.colors
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 38.dp)
            .clip(RoundedCornerShape(ClanRadius.row))
            .background(if (selected) c.elevated else c.panel)
            .clickable(onClick = onClick)
            .padding(horizontal = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(icon, null, tint = if (selected) c.text else c.textMuted, modifier = Modifier.size(17.dp))
        Spacer(Modifier.width(10.dp))
        Text(label, color = if (selected) c.text else c.textMuted, fontSize = 13.sp, fontWeight = FontWeight.Medium)
    }
}

/** Gives [key]'s screen its own ViewModels, cleared when it leaves the main area. */
@Composable
private fun ScopedViewModels(key: Any, content: @Composable () -> Unit) {
    val owner = remember(key) {
        object : ViewModelStoreOwner {
            override val viewModelStore = ViewModelStore()
        }
    }
    DisposableEffect(owner) { onDispose { owner.viewModelStore.clear() } }
    CompositionLocalProvider(LocalViewModelStoreOwner provides owner) { content() }
}
