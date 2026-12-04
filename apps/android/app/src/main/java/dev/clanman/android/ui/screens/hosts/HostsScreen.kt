package dev.clanman.android.ui.screens.hosts

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.Check
import androidx.compose.material.icons.outlined.Computer
import androidx.compose.material.icons.outlined.Delete
import androidx.compose.material.icons.outlined.Edit
import androidx.compose.material.icons.outlined.Refresh
import androidx.compose.material.icons.outlined.Shield
import androidx.compose.material.icons.outlined.TravelExplore
import androidx.compose.material.icons.outlined.Visibility
import androidx.compose.material.icons.outlined.VisibilityOff
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.net.toUri
import dev.clanman.android.data.model.Host
import dev.clanman.android.data.model.RemoteHost
import dev.clanman.android.data.repo.ClanmanRepository
import dev.clanman.android.data.repo.HostReachability
import dev.clanman.android.ui.components.Badge
import dev.clanman.android.ui.components.BadgeTone
import dev.clanman.android.ui.components.ButtonKind
import dev.clanman.android.ui.components.ClanButton
import dev.clanman.android.ui.components.ClanCard
import dev.clanman.android.ui.components.ClanIconButton
import dev.clanman.android.ui.components.ClanTextField
import dev.clanman.android.ui.components.Dot
import dev.clanman.android.ui.components.SectionLabel
import dev.clanman.android.ui.components.reachabilityColor
import dev.clanman.android.ui.theme.Clan
import dev.clanman.android.ui.theme.ClanRadius
import dev.clanman.android.ui.theme.ClanType
import kotlinx.coroutines.launch

private const val TAILSCALE_PACKAGE = "com.tailscale.ipn"

fun openTailscale(context: Context) {
    val launch = context.packageManager.getLaunchIntentForPackage(TAILSCALE_PACKAGE)
    if (launch != null) {
        context.startActivity(launch)
        return
    }
    try {
        context.startActivity(Intent(Intent.ACTION_VIEW, "market://details?id=$TAILSCALE_PACKAGE".toUri()))
    } catch (_: ActivityNotFoundException) {
        context.startActivity(
            Intent(Intent.ACTION_VIEW, "https://play.google.com/store/apps/details?id=$TAILSCALE_PACKAGE".toUri()),
        )
    }
}

fun isTailscaleInstalled(context: Context): Boolean =
    context.packageManager.getLaunchIntentForPackage(TAILSCALE_PACKAGE) != null

/** The Tailscale-first explainer, shared by onboarding and the hosts page. */
@Composable
fun TailscaleExplainer(modifier: Modifier = Modifier) {
    val c = Clan.colors
    val context = LocalContext.current
    val installed = remember { isTailscaleInstalled(context) }
    ClanCard(modifier) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Box(
                Modifier.size(32.dp).clip(RoundedCornerShape(8.dp)).background(c.elevated),
                contentAlignment = Alignment.Center,
            ) { Icon(Icons.Outlined.Shield, null, tint = c.green, modifier = Modifier.size(18.dp)) }
            Spacer(Modifier.width(12.dp))
            Column(Modifier.weight(1f)) {
                Text("Connect with Tailscale", style = ClanType.cardTitle, color = c.text)
                Text("No server, no sign-in, no token.", style = ClanType.meta, color = c.textMuted)
            }
        }
        Spacer(Modifier.size(14.dp))
        Step(1, "Install Tailscale on your computer and on this phone, signed in to the same account.")
        Step(2, "Run clanmand (or the Clanman desktop app) on the computer.")
        Step(3, "Add the computer below by its tailnet name or 100.x address, port 7420.")
        Spacer(Modifier.size(10.dp))
        Text(
            "Daemons accept requests from devices logged in as the same Tailscale user without a token. " +
                "Without Tailscale, paste the computer's auth.token (or an account token) when adding it.",
            style = ClanType.meta,
            color = c.textFaint,
        )
        Spacer(Modifier.size(14.dp))
        ClanButton(
            if (installed) "Open Tailscale" else "Get Tailscale on Google Play",
            onClick = { openTailscale(context) },
            kind = ButtonKind.Secondary,
        )
    }
}

@Composable
private fun Step(n: Int, text: String) {
    val c = Clan.colors
    Row(Modifier.padding(vertical = 4.dp)) {
        Box(Modifier.size(20.dp).clip(CircleShape).background(c.elevated), contentAlignment = Alignment.Center) {
            Text("$n", color = c.textMuted, fontSize = 11.sp, fontWeight = FontWeight.SemiBold)
        }
        Spacer(Modifier.width(10.dp))
        Text(text, style = ClanType.body, color = c.textMuted)
    }
}

/** First-run screen: brand, explainer, add the first host. */
@Composable
fun OnboardingScreen(repo: ClanmanRepository) {
    val c = Clan.colors
    var showEditor by remember { mutableStateOf(false) }
    Column(
        Modifier
            .fillMaxSize()
            .background(c.canvas)
            .statusBarsPadding()
            .navigationBarsPadding()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 20.dp, vertical = 28.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Box(
                Modifier.size(36.dp).clip(RoundedCornerShape(9.dp)).background(c.elevated),
                contentAlignment = Alignment.Center,
            ) { Text("◆", color = c.accent, fontSize = 18.sp) }
            Spacer(Modifier.width(12.dp))
            Text("Clanman", style = ClanType.pageTitle.copy(fontSize = 24.sp), color = c.text)
        }
        Spacer(Modifier.size(12.dp))
        Text(
            "Watch and drive the Claude Code, Codex and agy sessions running in tmux on your computers.",
            style = ClanType.body.copy(fontSize = 15.sp),
            color = c.textMuted,
        )
        Spacer(Modifier.size(24.dp))
        TailscaleExplainer()
        Spacer(Modifier.size(20.dp))
        ClanButton(
            "Add a computer",
            onClick = { showEditor = true },
            kind = ButtonKind.Primary,
            icon = Icons.Outlined.Add,
            modifier = Modifier.fillMaxWidth(),
            height = 44.dp,
        )
        Spacer(Modifier.size(20.dp))
        Text("No Tailscale on this phone?", style = ClanType.meta, color = c.textFaint, modifier = Modifier.padding(start = 4.dp, bottom = 8.dp))
        ConnectCard(repo)
    }
    if (showEditor) HostEditorSheet(repo, existing = null, onDismiss = { showEditor = false })
}

/**
 * Host list (manual hosts and Clanman Connect machines) with online status, add / edit /
 * remove, select, the Connect card, and best-effort discovery. Pull down to refresh.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun HostsScreen(repo: ClanmanRepository, onBack: () -> Unit) {
    val c = Clan.colors
    val hosts by repo.hosts.collectAsState()
    val current by repo.currentHost.collectAsState()
    val status by repo.hostStatus.collectAsState()
    val devices by repo.connect.devices.collectAsState()
    val routes by repo.connect.routes.collectAsState()
    val connectRefreshing by repo.connect.refreshing.collectAsState()
    var editing by remember { mutableStateOf<Host?>(null) }
    var deleting by remember { mutableStateOf<Host?>(null) }
    var adding by remember { mutableStateOf(false) }
    var discovering by remember { mutableStateOf(false) }
    var discovered by remember { mutableStateOf<List<RemoteHost>?>(null) }
    var discoverError by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()

    // Re-check whenever the account's machine list changes (and on open).
    val deviceIds = devices.map { it.hostId }
    LaunchedEffect(deviceIds) { repo.checkHosts() }

    Column(Modifier.fillMaxSize().background(c.canvas).statusBarsPadding()) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 4.dp, vertical = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            ClanIconButton(Icons.AutoMirrored.Outlined.ArrowBack, "Back", onBack)
            Text("Computers", style = ClanType.pageTitle, color = c.text, modifier = Modifier.weight(1f))
            ClanIconButton(Icons.Outlined.Refresh, "Check hosts", { repo.checkHosts() })
            ClanIconButton(Icons.Outlined.Add, "Add host", { adding = true })
        }
        PullToRefreshBox(
            isRefreshing = connectRefreshing,
            onRefresh = {
                repo.refreshConnect()
                repo.checkHosts()
            },
            modifier = Modifier.fillMaxSize(),
        ) {
        Column(
            Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = 16.dp, vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            if (hosts.isNotEmpty()) {
                Column {
                    SectionLabel("Your machines", Modifier.padding(start = 4.dp, bottom = 8.dp))
                    ClanCard(padding = androidx.compose.foundation.layout.PaddingValues(vertical = 4.dp)) {
                        hosts.forEach { host ->
                            val cid = host.connectId
                            if (cid != null) {
                                ConnectHostRow(
                                    host = host,
                                    device = devices.firstOrNull { it.hostId == cid },
                                    route = routes[cid],
                                    selected = host.id == current?.id,
                                    reachability = status[host.id]?.reachability,
                                    detail = status[host.id]?.message,
                                    onSelect = { repo.selectHost(host.id) },
                                )
                                return@forEach
                            }
                            HostRow(
                                host = host,
                                selected = host.id == current?.id,
                                reachability = status[host.id]?.reachability,
                                detail = status[host.id]?.message,
                                onSelect = { repo.selectHost(host.id) },
                                onEdit = { editing = host },
                                onRemove = { deleting = host },
                            )
                        }
                    }
                }
            }

            ClanCard {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Icon(Icons.Outlined.TravelExplore, null, tint = c.textMuted, modifier = Modifier.size(18.dp))
                    Spacer(Modifier.width(10.dp))
                    Column(Modifier.weight(1f)) {
                        Text("Find more machines", style = ClanType.body.copy(fontWeight = FontWeight.Medium), color = c.text)
                        Text(
                            "Asks your hosts for the other machines on your account. Only works for a host added with its local auth.token.",
                            style = ClanType.meta,
                            color = c.textFaint,
                        )
                    }
                }
                Spacer(Modifier.size(10.dp))
                ClanButton(
                    if (discovering) "Searching…" else "Discover",
                    enabled = !discovering && hosts.isNotEmpty(),
                    onClick = {
                        discovering = true
                        discoverError = null
                        scope.launch {
                            repo.discoverHosts()
                                .onSuccess { discovered = it }
                                .onFailure { discoverError = it.message ?: "Discovery failed" }
                            discovering = false
                        }
                    },
                )
                discoverError?.let {
                    Spacer(Modifier.size(8.dp))
                    Text(it, color = c.textFaint, style = ClanType.meta)
                }
                discovered?.let { list ->
                    Spacer(Modifier.size(8.dp))
                    if (list.isEmpty()) Text("No other machines found.", color = c.textFaint, style = ClanType.meta)
                    list.forEach { r -> DiscoveredRow(repo, r) }
                }
            }

            ConnectCard(repo)
            TailscaleExplainer()
            Spacer(Modifier.size(24.dp))
        }
        }
    }

    if (adding) HostEditorSheet(repo, existing = null, onDismiss = { adding = false })
    editing?.let { h -> HostEditorSheet(repo, existing = h, onDismiss = { editing = null }) }
    deleting?.let { h ->
        AlertDialog(
            onDismissRequest = { deleting = null },
            containerColor = c.surface,
            titleContentColor = c.text,
            textContentColor = c.textMuted,
            title = { Text("Remove ${h.name}?") },
            text = { Text("Removes ${h.baseUrl.trimEnd('/')} and its saved token from this device.") },
            confirmButton = {
                TextButton(onClick = {
                    repo.removeHost(h.id)
                    deleting = null
                }) { Text("Remove", color = c.red) }
            },
            dismissButton = {
                TextButton(onClick = { deleting = null }) { Text("Cancel", color = c.textMuted) }
            },
        )
    }
}

@Composable
private fun HostRow(
    host: Host,
    selected: Boolean,
    reachability: HostReachability?,
    detail: String?,
    onSelect: () -> Unit,
    onEdit: () -> Unit,
    onRemove: () -> Unit,
) {
    val c = Clan.colors
    Row(
        Modifier.fillMaxWidth().clickable(onClick = onSelect).padding(start = 12.dp, end = 4.dp, top = 8.dp, bottom = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(32.dp).clip(RoundedCornerShape(8.dp)).background(c.elevated), contentAlignment = Alignment.Center) {
            Icon(Icons.Outlined.Computer, null, tint = c.textMuted, modifier = Modifier.size(17.dp))
        }
        Spacer(Modifier.width(12.dp))
        Column(Modifier.weight(1f)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Dot(reachabilityColor(reachability))
                Spacer(Modifier.width(7.dp))
                Text(host.name, style = ClanType.body.copy(fontWeight = FontWeight.Medium), color = c.text, maxLines = 1)
            }
            Text(host.baseUrl.trimEnd('/'), style = ClanType.monoStyle(11), color = c.textFaint, maxLines = 1, overflow = TextOverflow.Ellipsis)
            val sub = when (reachability) {
                HostReachability.Unauthorized -> "Needs a token (or Tailscale from the same account)"
                HostReachability.Offline -> "Unreachable" + (detail?.let { ": $it" } ?: "")
                else -> null
            }
            if (sub != null) Text(sub, style = ClanType.label, color = c.textFaint, maxLines = 2, overflow = TextOverflow.Ellipsis)
        }
        if (selected) Icon(Icons.Outlined.Check, "Current host", tint = c.accent, modifier = Modifier.size(18.dp))
        ClanIconButton(Icons.Outlined.Edit, "Edit ${host.name}", onEdit)
        Spacer(Modifier.width(4.dp))
        ClanIconButton(Icons.Outlined.Delete, "Remove ${host.name}", onRemove)
    }
}

@Composable
private fun DiscoveredRow(repo: ClanmanRepository, r: RemoteHost) {
    val c = Clan.colors
    val scope = rememberCoroutineScope()
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    Column(Modifier.padding(vertical = 6.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Dot(if (r.online) c.green else c.textFaint)
            Spacer(Modifier.width(8.dp))
            Column(Modifier.weight(1f)) {
                Text(r.hostname, color = c.text, style = ClanType.body)
                Text(
                    listOf(r.platform, if (r.via == "tailscale") "Tailscale" else "Sync").filter { it.isNotBlank() }.joinToString(" · "),
                    color = c.textFaint,
                    style = ClanType.label,
                )
            }
            ClanButton(
                if (busy) "Adding…" else "Add",
                enabled = !busy,
                kind = if (r.online) ButtonKind.Primary else ButtonKind.Secondary,
                onClick = {
                    busy = true
                    scope.launch {
                        error = repo.addDiscovered(r)
                        busy = false
                    }
                },
            )
        }
        error?.let { Text(it, color = c.red, style = ClanType.meta) }
    }
}

/** Add / edit a host: name, endpoint, optional token; validated against the daemon on save. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun HostEditorSheet(repo: ClanmanRepository, existing: Host?, onDismiss: () -> Unit) {
    val c = Clan.colors
    val scope = rememberCoroutineScope()
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    var name by remember { mutableStateOf(existing?.name ?: "") }
    var url by remember { mutableStateOf(existing?.baseUrl?.trimEnd('/') ?: "") }
    var token by remember { mutableStateOf(existing?.let { repo.token(it) } ?: "") }
    var showToken by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }

    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = sheetState, containerColor = c.surface, scrimColor = c.scrim) {
        Column(
            Modifier
                .fillMaxWidth()
                .imePadding()
                .navigationBarsPadding()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 20.dp, vertical = 4.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            Text(if (existing == null) "Add a computer" else "Edit ${existing.name}", style = ClanType.cardTitle, color = c.text)
            ClanTextField(
                value = url,
                onValueChange = { url = it; error = null },
                label = "Endpoint",
                placeholder = "http://my-mac.tailnet.ts.net:7420",
                mono = true,
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, autoCorrectEnabled = false),
            )
            Text(
                "Tailnet name or 100.x.y.z address. http:// and port 7420 are added if you leave them out.",
                style = ClanType.label,
                color = c.textFaint,
            )
            ClanTextField(value = name, onValueChange = { name = it }, label = "Name (optional)", placeholder = "my-mac")
            ClanTextField(
                value = token,
                onValueChange = { token = it; error = null },
                label = "Token (optional)",
                placeholder = "Not needed over Tailscale",
                mono = true,
                visualTransformation = if (showToken) VisualTransformation.None else PasswordVisualTransformation(),
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password, autoCorrectEnabled = false),
                trailing = {
                    Box(
                        Modifier.size(40.dp).clip(CircleShape).clickable { showToken = !showToken },
                        contentAlignment = Alignment.Center,
                    ) {
                        Icon(
                            if (showToken) Icons.Outlined.VisibilityOff else Icons.Outlined.Visibility,
                            if (showToken) "Hide token" else "Show token",
                            tint = c.textFaint,
                            modifier = Modifier.size(18.dp),
                        )
                    }
                },
            )
            Text(
                "The computer's ~/Library/Application Support/clanman/auth.token, or an account token. " +
                    "Stored encrypted with the Android Keystore.",
                style = ClanType.label,
                color = c.textFaint,
            )
            error?.let { Text(it, color = c.red, style = ClanType.meta) }
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End), verticalAlignment = Alignment.CenterVertically) {
                if (busy) CircularProgressIndicator(color = c.accent, strokeWidth = 2.dp, modifier = Modifier.size(18.dp))
                ClanButton("Cancel", onDismiss, kind = ButtonKind.Ghost)
                ClanButton(
                    if (busy) "Checking…" else "Save",
                    kind = ButtonKind.Primary,
                    enabled = !busy && url.isNotBlank(),
                    onClick = {
                        busy = true
                        error = null
                        scope.launch {
                            val err = repo.saveHost(existing?.id, name, url, token)
                            busy = false
                            if (err == null) onDismiss() else error = err
                        }
                    },
                )
            }
            Spacer(Modifier.size(12.dp))
        }
    }
}

/** Quick host switcher opened from the sessions top bar. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun HostSwitcherSheet(repo: ClanmanRepository, onManage: () -> Unit, onDismiss: () -> Unit) {
    val c = Clan.colors
    val hosts by repo.hosts.collectAsState()
    val current by repo.currentHost.collectAsState()
    val status by repo.hostStatus.collectAsState()
    val devices by repo.connect.devices.collectAsState()
    val routes by repo.connect.routes.collectAsState()
    var adding by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) { repo.checkHosts() }
    ModalBottomSheet(onDismissRequest = onDismiss, containerColor = c.surface, scrimColor = c.scrim) {
        Column(Modifier.fillMaxWidth().navigationBarsPadding().padding(bottom = 12.dp)) {
            Text("Switch computer", style = ClanType.cardTitle, color = c.text, modifier = Modifier.padding(horizontal = 20.dp, vertical = 4.dp))
            Spacer(Modifier.size(6.dp))
            hosts.forEach { host ->
                Row(
                    Modifier
                        .fillMaxWidth()
                        .clickable { repo.selectHost(host.id); onDismiss() }
                        .padding(horizontal = 20.dp, vertical = 12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    val device = host.connectId?.let { cid -> devices.firstOrNull { it.hostId == cid } }
                    Icon(
                        if (device != null) platformIcon(device.platform) else Icons.Outlined.Computer,
                        null,
                        tint = c.textMuted,
                        modifier = Modifier.size(18.dp),
                    )
                    Spacer(Modifier.width(12.dp))
                    Text(host.name, color = c.text, style = ClanType.body, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                    host.connectId?.let { cid ->
                        val route = routes[cid]
                        if (route != null) Badge(route.kind.label, routeTone(route.kind)) else Badge("via Connect", BadgeTone.Neutral, pill = true)
                        Spacer(Modifier.width(10.dp))
                    }
                    Dot(reachabilityColor(status[host.id]?.reachability))
                    Spacer(Modifier.width(12.dp))
                    Box(Modifier.size(18.dp)) {
                        if (host.id == current?.id) Icon(Icons.Outlined.Check, "Current", tint = c.accent, modifier = Modifier.size(18.dp))
                    }
                }
            }
            Row(
                Modifier.fillMaxWidth().clickable { adding = true }.padding(horizontal = 20.dp, vertical = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(Icons.Outlined.Add, null, tint = c.textMuted, modifier = Modifier.size(18.dp))
                Spacer(Modifier.width(12.dp))
                Text("Add host manually…", color = c.textMuted, style = ClanType.body)
            }
            Row(
                Modifier.fillMaxWidth().clickable { onDismiss(); onManage() }.padding(horizontal = 20.dp, vertical = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(Icons.Outlined.Edit, null, tint = c.textMuted, modifier = Modifier.size(18.dp))
                Spacer(Modifier.width(12.dp))
                Text("Manage computers…", color = c.textMuted, style = ClanType.body)
            }
        }
    }
    if (adding) HostEditorSheet(repo, existing = null, onDismiss = { adding = false })
}
