package dev.clanman.android.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.DataUsage
import androidx.compose.material.icons.outlined.Hub
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material.icons.outlined.ViewAgenda
import androidx.compose.material3.Badge
import androidx.compose.material3.BadgedBox
import androidx.compose.material3.Icon
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.NavigationBarItemDefaults
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.navigation.NavDestination.Companion.hasRoute
import androidx.navigation.NavGraph.Companion.findStartDestination
import androidx.navigation.compose.NavHost
import androidx.navigation.compose.composable
import androidx.navigation.compose.currentBackStackEntryAsState
import androidx.navigation.compose.rememberNavController
import androidx.navigation.toRoute
import androidx.window.core.layout.WindowSizeClass
import androidx.window.core.layout.computeWindowSizeClass
import dev.clanman.android.data.repo.ClanmanRepository
import dev.clanman.android.data.update.AppUpdater
import dev.clanman.android.ui.components.UpdateBanner
import dev.clanman.android.ui.screens.detail.LocalTerminalFullscreen
import dev.clanman.android.ui.screens.detail.SessionDetailScreen
import dev.clanman.android.ui.screens.detail.SubagentTranscriptScreen
import dev.clanman.android.ui.screens.hosts.HostsScreen
import dev.clanman.android.ui.screens.hosts.OnboardingScreen
import dev.clanman.android.ui.screens.sessions.SessionsScreen
import dev.clanman.android.ui.screens.settings.SettingsScreen
import dev.clanman.android.ui.screens.akort.AkortScreen
import dev.clanman.android.ui.screens.usage.UsageScreen
import dev.clanman.android.ui.theme.Clan
import dev.clanman.android.ui.theme.ClanRadius
import kotlinx.coroutines.launch
import kotlinx.serialization.Serializable

@Serializable object SessionsRoute
@Serializable object UsageRoute
@Serializable object AkortRoute
@Serializable object SettingsRoute
@Serializable object HostsRoute
@Serializable data class SessionRoute(val id: String, val hostId: String = "")
@Serializable data class SubagentRoute(val sessionId: String, val agentId: String, val title: String)

private data class TopLevel(val route: Any, val label: String, val icon: ImageVector)

private val topLevel = listOf(
    TopLevel(SessionsRoute, "Sessions", Icons.Outlined.ViewAgenda),
    TopLevel(AkortRoute, "Akort", Icons.Outlined.Hub),
    TopLevel(UsageRoute, "Usage", Icons.Outlined.DataUsage),
    TopLevel(SettingsRoute, "Settings", Icons.Outlined.Settings),
)

/**
 * Picks the layout from the window size class: Expanded width (≥ 840 dp), or Medium in
 * landscape, gets the desktop-style tablet layout, as long as the window isn't compact in
 * height (a phone in landscape); phones keep list → detail navigation. Re-evaluated on every
 * size change (rotation, split screen, unfolding); the open session carries over.
 */
@Composable
fun ClanmanRoot(repo: ClanmanRepository, updater: AppUpdater) {
    val c = Clan.colors
    val loaded by repo.loaded.collectAsState()
    val hosts by repo.hosts.collectAsState()

    if (!loaded) {
        Box(Modifier.fillMaxSize().background(c.canvas))
        return
    }
    if (hosts.isEmpty()) {
        OnboardingScreen(repo)
        return
    }

    val fullscreen = rememberSaveable { mutableStateOf(false) }
    val pageState = rememberSaveable(stateSaver = TabletPage.saver) { mutableStateOf<TabletPage>(TabletPage.Home) }
    val nav = remember { TabletNav(pageState) }
    val snackbar = remember { SnackbarHostState() }

    LaunchedEffect(Unit) {
        launch { repo.messages.collect { snackbar.showSnackbar(it, withDismissAction = true) } }
        launch {
            repo.attention.collect { ev ->
                val where = repo.host(ev.hostId)?.takeIf { repo.multiHost.value }?.let { " on ${it.name}" }.orEmpty()
                val res = snackbar.showSnackbar(
                    message = "${ev.session.name}$where needs attention",
                    actionLabel = "Open",
                    withDismissAction = true,
                    duration = SnackbarDuration.Long,
                )
                if (res == SnackbarResult.ActionPerformed) {
                    repo.selectHost(ev.hostId)
                    nav.page = TabletPage.Session(ev.hostId, ev.session.id)
                }
            }
        }
    }

    CompositionLocalProvider(LocalTerminalFullscreen provides fullscreen) {
        BoxWithConstraints(Modifier.fillMaxSize().background(c.canvas)) {
            val widthDp = maxWidth
            val size = WindowSizeClass.BREAKPOINTS_V1.computeWindowSizeClass(maxWidth.value, maxHeight.value)
            // A phone held sideways is wide but short (compact height): it keeps the phone layout.
            val tablet = size.isHeightAtLeastBreakpoint(WindowSizeClass.HEIGHT_DP_MEDIUM_LOWER_BOUND) &&
                (
                    size.isWidthAtLeastBreakpoint(WindowSizeClass.WIDTH_DP_EXPANDED_LOWER_BOUND) ||
                        (size.isWidthAtLeastBreakpoint(WindowSizeClass.WIDTH_DP_MEDIUM_LOWER_BOUND) && maxWidth > maxHeight)
                    )
            val toasts: @Composable () -> Unit = {
                SnackbarHost(snackbar) { data ->
                    ClanToast(
                        data.visuals.message,
                        data.visuals.actionLabel,
                        onAction = { data.performAction() },
                        onClose = { data.dismiss() },
                        modifier = if (tablet) Modifier.widthIn(max = 420.dp) else Modifier,
                    )
                }
            }
            if (tablet) {
                Scaffold(
                    containerColor = c.canvas,
                    contentWindowInsets = WindowInsets(0, 0, 0, 0),
                    snackbarHost = { Box(Modifier.fillMaxWidth().navigationBarsPadding(), contentAlignment = Alignment.BottomEnd) { toasts() } },
                ) { padding ->
                    Box(Modifier.padding(padding)) { TabletRoot(repo, updater, nav, widthDp) }
                }
            } else {
                PhoneRoot(repo, updater, nav, toasts)
            }
        }
    }
}

/** Phones: bottom navigation (Sessions / Usage / Settings) and list → detail navigation. */
@Composable
private fun PhoneRoot(repo: ClanmanRepository, updater: AppUpdater, tabletNav: TabletNav, toasts: @Composable () -> Unit) {
    val c = Clan.colors
    val nav = rememberNavController()
    val backStack by nav.currentBackStackEntryAsState()
    val dest = backStack?.destination
    val byHost by repo.sessionsByHost.collectAsState()
    val attentionCount = byHost.values.sumOf { list -> list.count { !it.archived && it.needsAttention != null } }
    val showBar = dest != null && topLevel.any { t ->
        when (t.route) {
            SessionsRoute -> dest.hasRoute<SessionsRoute>()
            AkortRoute -> dest.hasRoute<AkortRoute>()
            UsageRoute -> dest.hasRoute<UsageRoute>()
            else -> dest.hasRoute<SettingsRoute>()
        }
    }
    fun openSession(hostId: String, id: String) {
        repo.selectHost(hostId)
        tabletNav.page = TabletPage.Session(hostId, id)
    }

    // The shared "open session" (also used by the tablet layout) drives navigation, so a session
    // stays open across a switch between the phone and tablet layouts.
    val page = tabletNav.page
    LaunchedEffect(page, nav) {
        if (page is TabletPage.Session) {
            val current = nav.currentBackStackEntry
            val showing = current?.destination?.hasRoute<SessionRoute>() == true && current.toRoute<SessionRoute>().id == page.id
            if (!showing) {
                if (nav.currentBackStackEntry?.destination?.hasRoute<SessionRoute>() == true) nav.popBackStack()
                nav.navigate(SessionRoute(page.id, page.hostId))
            }
        }
    }
    LaunchedEffect(backStack) {
        val d = backStack?.destination ?: return@LaunchedEffect
        if (!d.hasRoute<SessionRoute>() && !d.hasRoute<SubagentRoute>() && tabletNav.page is TabletPage.Session) {
            tabletNav.page = TabletPage.Home
        }
    }

    Scaffold(
        containerColor = c.canvas,
        contentWindowInsets = WindowInsets(0, 0, 0, 0),
        snackbarHost = toasts,
        bottomBar = {
            if (showBar) {
                Column {
                    Box(Modifier.fillMaxWidth().height(1.dp).background(c.hairline))
                    NavigationBar(containerColor = c.panel, tonalElevation = 0.dp) {
                        topLevel.forEach { t ->
                            val selected = when (t.route) {
                                SessionsRoute -> dest.hasRoute<SessionsRoute>()
                                AkortRoute -> dest.hasRoute<AkortRoute>()
                                UsageRoute -> dest.hasRoute<UsageRoute>()
                                else -> dest.hasRoute<SettingsRoute>()
                            }
                            NavigationBarItem(
                                selected = selected,
                                onClick = {
                                    nav.navigate(t.route) {
                                        popUpTo(nav.graph.findStartDestination().id) { saveState = true }
                                        launchSingleTop = true
                                        restoreState = true
                                    }
                                },
                                icon = {
                                    if (t.route == SessionsRoute && attentionCount > 0) {
                                        BadgedBox(
                                            badge = {
                                                Badge(containerColor = c.yellow, contentColor = c.canvas) {
                                                    Text(if (attentionCount > 9) "9+" else "$attentionCount", fontSize = 10.sp)
                                                }
                                            },
                                        ) { Icon(t.icon, null) }
                                    } else {
                                        Icon(t.icon, null)
                                    }
                                },
                                label = { Text(t.label, fontSize = 11.sp) },
                                colors = NavigationBarItemDefaults.colors(
                                    selectedIconColor = c.text,
                                    selectedTextColor = c.text,
                                    indicatorColor = c.elevated,
                                    unselectedIconColor = c.textFaint,
                                    unselectedTextColor = c.textFaint,
                                ),
                            )
                        }
                    }
                }
            }
        },
    ) { padding ->
        NavHost(
            navController = nav,
            startDestination = SessionsRoute,
            modifier = Modifier.fillMaxSize().padding(padding).background(c.canvas),
        ) {
            composable<SessionsRoute> {
                Box(Modifier.statusBarsPadding()) {
                    SessionsScreen(
                        repo = repo,
                        // Open the session on its own machine's client.
                        onOpenSession = ::openSession,
                        onManageHosts = { nav.navigate(HostsRoute) },
                        banner = {
                            UpdateBanner(updater, onOpenDetails = {
                                nav.navigate(SettingsRoute) {
                                    popUpTo(nav.graph.findStartDestination().id) { saveState = true }
                                    launchSingleTop = true
                                }
                            })
                        },
                    )
                }
            }
            composable<AkortRoute> { Box(Modifier.statusBarsPadding()) { AkortScreen(repo) } }
            composable<UsageRoute> { Box(Modifier.statusBarsPadding()) { UsageScreen(repo) } }
            composable<SettingsRoute> {
                Box(Modifier.statusBarsPadding()) {
                    SettingsScreen(repo, onManageHosts = { nav.navigate(HostsRoute) }, updater = updater)
                }
            }
            composable<HostsRoute> {
                Box(Modifier.navigationBarsPadding()) { HostsScreen(repo, onBack = { nav.popBackStack() }) }
            }
            composable<SessionRoute> { entry ->
                val route = entry.toRoute<SessionRoute>()
                Box(Modifier.navigationBarsPadding()) {
                    SessionDetailScreen(
                        repo = repo,
                        sessionId = route.id,
                        hostId = route.hostId.ifBlank { null },
                        onBack = { nav.popBackStack() },
                        onOpenSubagent = { agentId, title -> nav.navigate(SubagentRoute(route.id, agentId, title)) },
                        onOpenSession = ::openSession,
                    )
                }
            }
            composable<SubagentRoute> { entry ->
                val r = entry.toRoute<SubagentRoute>()
                SubagentTranscriptScreen(repo, r.sessionId, r.agentId, r.title, onBack = { nav.popBackStack() })
            }
        }
    }
}

/** Toast: floating card, radius 10, surface bg + 3dp accent stripe, message, action, close. */
@Composable
private fun ClanToast(message: String, action: String?, onAction: () -> Unit, onClose: () -> Unit, modifier: Modifier = Modifier) {
    val c = Clan.colors
    val shape = RoundedCornerShape(ClanRadius.panelBox)
    Row(
        modifier
            .padding(horizontal = 12.dp, vertical = 8.dp)
            .fillMaxWidth()
            .shadow(16.dp, shape)
            .clip(shape)
            .background(c.surface)
            .border(1.dp, c.cardOutline, shape)
            .height(androidx.compose.foundation.layout.IntrinsicSize.Min),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.width(3.dp).fillMaxHeight().background(c.accent))
        Spacer(Modifier.width(12.dp))
        Text(message, color = c.text, fontSize = 13.sp, modifier = Modifier.weight(1f).padding(vertical = 12.dp))
        if (action != null) TextButton(onClick = onAction) { Text(action, color = c.accent, fontSize = 13.sp) }
        TextButton(onClick = onClose) {
            Icon(Icons.Outlined.Close, "Dismiss", tint = c.textFaint, modifier = Modifier.size(16.dp))
        }
    }
}
