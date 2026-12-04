package dev.clanman.android.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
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
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Computer
import androidx.compose.material.icons.outlined.DataUsage
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material.icons.outlined.Terminal
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.foundation.layout.widthIn
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.ViewModelStore
import androidx.lifecycle.ViewModelStoreOwner
import androidx.lifecycle.viewmodel.compose.LocalViewModelStoreOwner
import dev.clanman.android.data.repo.ClanmanRepository
import dev.clanman.android.data.update.AppUpdater
import dev.clanman.android.ui.components.EmptyState
import dev.clanman.android.ui.components.UpdateBanner
import dev.clanman.android.ui.screens.detail.Inspector
import dev.clanman.android.ui.screens.detail.LocalTerminalFullscreen
import dev.clanman.android.ui.screens.detail.SessionDetailScreen
import dev.clanman.android.ui.screens.detail.SubagentTranscriptScreen
import dev.clanman.android.ui.screens.hosts.HostsScreen
import dev.clanman.android.ui.screens.sessions.SessionsScreen
import dev.clanman.android.ui.screens.settings.SettingsScreen
import dev.clanman.android.ui.screens.usage.UsageScreen
import dev.clanman.android.ui.theme.Clan
import dev.clanman.android.ui.theme.ClanRadius

/** What the tablet main area shows. */
sealed interface TabletPage {
    data object Home : TabletPage
    data class Session(val hostId: String, val id: String) : TabletPage
    data class Subagent(val hostId: String, val sessionId: String, val agentId: String, val title: String) : TabletPage
    data object Usage : TabletPage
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
                    Settings -> listOf("settings")
                    Hosts -> listOf("hosts")
                }
            },
            restore = { l ->
                when (l.firstOrNull()) {
                    "session" -> Session(l[1], l[2])
                    "subagent" -> Subagent(l[1], l[2], l[3], l[4])
                    "usage" -> Usage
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
                TabletPage.Home -> Box(Modifier.fillMaxSize().statusBarsPadding(), contentAlignment = Alignment.Center) {
                    EmptyState(
                        icon = Icons.Outlined.Terminal,
                        title = "No session open",
                        description = "Pick a session on the left, or start a new one with +.",
                    )
                }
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
