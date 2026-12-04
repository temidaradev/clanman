package dev.clanman.android.ui.screens.hosts

import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.Logout
import androidx.compose.material.icons.automirrored.outlined.OpenInNew
import androidx.compose.material.icons.outlined.Check
import androidx.compose.material.icons.outlined.Cloud
import androidx.compose.material.icons.outlined.Computer
import androidx.compose.material.icons.outlined.ContentCopy
import androidx.compose.material.icons.outlined.DesktopWindows
import androidx.compose.material.icons.outlined.LaptopMac
import androidx.compose.material.icons.outlined.Terminal
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.net.toUri
import dev.clanman.android.data.api.ConnectApi
import dev.clanman.android.data.api.ConnectRoute
import dev.clanman.android.data.api.RouteKind
import dev.clanman.android.data.model.Host
import dev.clanman.android.data.model.SyncDevice
import dev.clanman.android.data.repo.ClanmanRepository
import dev.clanman.android.data.repo.HostReachability
import dev.clanman.android.data.repo.SignInState
import dev.clanman.android.ui.components.Badge
import dev.clanman.android.ui.components.BadgeTone
import dev.clanman.android.ui.components.ButtonKind
import dev.clanman.android.ui.components.ClanButton
import dev.clanman.android.ui.components.ClanCard
import dev.clanman.android.ui.components.ClanTextField
import dev.clanman.android.ui.components.Dot
import dev.clanman.android.ui.components.relativeAgo
import dev.clanman.android.ui.theme.Clan
import dev.clanman.android.ui.theme.ClanRadius
import dev.clanman.android.ui.theme.ClanType
import kotlinx.coroutines.delay
import java.time.Duration
import java.time.Instant

fun openUrl(context: Context, url: String) {
    try {
        context.startActivity(Intent(Intent.ACTION_VIEW, url.toUri()).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    } catch (_: ActivityNotFoundException) {
        // No browser: the code and URL stay on screen to open elsewhere.
    }
}

fun platformIcon(platform: String): ImageVector = when (platform.lowercase()) {
    "macos", "darwin", "mac" -> Icons.Outlined.LaptopMac
    "windows" -> Icons.Outlined.DesktopWindows
    "linux" -> Icons.Outlined.Terminal
    else -> Icons.Outlined.Computer
}

fun platformLabel(platform: String): String = when (platform.lowercase()) {
    "macos", "darwin", "mac" -> "macOS"
    "windows" -> "Windows"
    "linux" -> "Linux"
    else -> platform
}

/** Badge tone for a route: direct routes green, relay accent. */
fun routeTone(kind: RouteKind): BadgeTone = if (kind == RouteKind.Relay) BadgeTone.Accent else BadgeTone.Green

/**
 * Clanman Connect: sign in to the user's own sync server with a device code, then every
 * computer on the account shows up, reachable directly or through the server's relay.
 */
@Composable
fun ConnectCard(repo: ClanmanRepository, modifier: Modifier = Modifier) {
    val c = Clan.colors
    val context = LocalContext.current
    val connect = repo.connect
    val signedIn by connect.signedIn.collectAsState()
    val account by connect.account.collectAsState()
    val server by connect.server.collectAsState()
    val signIn by connect.signIn.collectAsState()
    val devices by connect.devices.collectAsState()
    val error by connect.error.collectAsState()
    val refreshing by connect.refreshing.collectAsState()
    var url by remember(server) { mutableStateOf(server ?: "") }
    var confirmSignOut by remember { mutableStateOf(false) }

    ClanCard(modifier) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Box(
                Modifier.size(32.dp).clip(RoundedCornerShape(8.dp)).background(c.elevated),
                contentAlignment = Alignment.Center,
            ) { Icon(Icons.Outlined.Cloud, null, tint = c.accent, modifier = Modifier.size(18.dp)) }
            Spacer(Modifier.width(12.dp))
            Column(Modifier.weight(1f)) {
                Text("Clanman Connect", style = ClanType.cardTitle, color = c.text)
                Text(
                    "Sign in to your own Clanman server to reach all your computers from anywhere",
                    style = ClanType.meta,
                    color = c.textMuted,
                )
            }
        }
        Spacer(Modifier.size(14.dp))

        if (signedIn) {
            val who = account?.let { a -> a.name.ifBlank { a.email } + if (a.name.isNotBlank() && a.email.isNotBlank() && a.email != a.name) " (${a.email})" else "" }
            Row(verticalAlignment = Alignment.CenterVertically) {
                Icon(Icons.Outlined.Check, null, tint = c.green, modifier = Modifier.size(16.dp))
                Spacer(Modifier.width(8.dp))
                Text("Signed in" + (who?.let { " as $it" } ?: ""), style = ClanType.body, color = c.text)
            }
            server?.let { Text(it, style = ClanType.monoStyle(11), color = c.textFaint, maxLines = 1, overflow = TextOverflow.Ellipsis) }
            Spacer(Modifier.size(6.dp))
            val online = devices.count { ConnectApi.isOnline(it.lastSeen) }
            Text(
                when {
                    devices.isEmpty() -> "No computers on this account yet. Run clanmand on a computer and sign it in to this server."
                    else -> "${devices.size} computer${if (devices.size == 1) "" else "s"} on the account, $online online. They're listed with your machines."
                },
                style = ClanType.meta,
                color = c.textFaint,
            )
            error?.let {
                Spacer(Modifier.size(6.dp))
                Text(it, style = ClanType.meta, color = c.yellow)
            }
            Spacer(Modifier.size(12.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                ClanButton(
                    if (refreshing) "Refreshing…" else "Refresh",
                    onClick = { repo.refreshConnect() },
                    enabled = !refreshing,
                )
                ClanButton("Sign out", onClick = { confirmSignOut = true }, kind = ButtonKind.Danger, icon = Icons.AutoMirrored.Outlined.Logout)
            }
        } else {
            when (val st = signIn) {
                is SignInState.Waiting -> WaitingForBrowser(st, onOpen = { openUrl(context, st.verificationUrl) }, onCancel = connect::cancelSignIn)
                else -> {
                    ClanTextField(
                        value = url,
                        onValueChange = { url = it; if (st is SignInState.Failed) connect.cancelSignIn() },
                        label = "Server URL",
                        placeholder = "https://clanman.example.com",
                        mono = true,
                        keyboardOptions = KeyboardOptions(
                            keyboardType = KeyboardType.Uri,
                            autoCorrectEnabled = false,
                            imeAction = ImeAction.Go,
                        ),
                    )
                    Spacer(Modifier.size(6.dp))
                    Text(
                        "Your clanman-sync server: https://… behind a proxy, or http://…:7430. The first sign-in creates your account.",
                        style = ClanType.label,
                        color = c.textFaint,
                    )
                    if (st is SignInState.Failed) {
                        Spacer(Modifier.size(8.dp))
                        Text(st.message, style = ClanType.meta, color = c.red)
                    }
                    Spacer(Modifier.size(12.dp))
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        val starting = st is SignInState.Starting
                        ClanButton(
                            when {
                                starting -> "Contacting server…"
                                st is SignInState.Failed -> "Try again"
                                else -> "Sign in"
                            },
                            onClick = { connect.startSignIn(url) },
                            kind = ButtonKind.Primary,
                            enabled = !starting && url.isNotBlank(),
                        )
                        if (starting) CircularProgressIndicator(color = c.accent, strokeWidth = 2.dp, modifier = Modifier.size(16.dp))
                    }
                }
            }
        }
    }

    if (confirmSignOut) {
        AlertDialog(
            onDismissRequest = { confirmSignOut = false },
            containerColor = c.surface,
            title = { Text("Sign out of Clanman Connect?", color = c.text) },
            text = {
                Text(
                    "This phone's token is revoked on your server and the account's computers disappear from the list. " +
                        "Computers you added by hand stay.",
                    color = c.textMuted,
                )
            },
            confirmButton = {
                TextButton(onClick = { connect.signOut(); confirmSignOut = false }) { Text("Sign out", color = c.red) }
            },
            dismissButton = { TextButton(onClick = { confirmSignOut = false }) { Text("Cancel", color = c.textMuted) } },
        )
    }
}

@Composable
private fun WaitingForBrowser(st: SignInState.Waiting, onOpen: () -> Unit, onCancel: () -> Unit) {
    val c = Clan.colors
    var now by remember { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(st) {
        while (true) {
            now = System.currentTimeMillis()
            delay(1_000)
        }
    }
    val ctx = LocalContext.current
    var copied by remember(st.userCode) { mutableStateOf(false) }
    val left = st.expiresAt?.let { Duration.between(Instant.ofEpochMilli(now), it).seconds.coerceAtLeast(0) }
    val shape = RoundedCornerShape(ClanRadius.panelBox)
    Text("Your code", style = ClanType.meta, color = c.textMuted)
    Spacer(Modifier.size(6.dp))
    Row(
        Modifier
            .fillMaxWidth()
            .clip(shape)
            .background(c.panel)
            .border(1.dp, c.borderStrong, shape)
            .clickable {
                ctx.getSystemService(ClipboardManager::class.java)
                    ?.setPrimaryClip(ClipData.newPlainText("Clanman code", st.userCode))
                copied = true
            }
            .padding(horizontal = 14.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            st.userCode,
            style = ClanType.monoStyle(30).copy(fontWeight = FontWeight.SemiBold, letterSpacing = 4.sp),
            color = c.accent,
            textAlign = TextAlign.Center,
            modifier = Modifier.weight(1f),
        )
        Icon(
            if (copied) Icons.Outlined.Check else Icons.Outlined.ContentCopy,
            if (copied) "Copied" else "Copy code",
            tint = if (copied) c.green else c.textMuted,
            modifier = Modifier.size(18.dp),
        )
    }
    Spacer(Modifier.size(10.dp))
    Text(
        "Open the sign-in page, check it shows this code, and enter your username and password.",
        style = ClanType.meta,
        color = c.textFaint,
    )
    Spacer(Modifier.size(12.dp))
    ClanButton(
        "Open sign-in page",
        onClick = onOpen,
        kind = ButtonKind.Primary,
        icon = Icons.AutoMirrored.Outlined.OpenInNew,
        modifier = Modifier.fillMaxWidth(),
        height = 42.dp,
    )
    Spacer(Modifier.size(10.dp))
    Row(verticalAlignment = Alignment.CenterVertically) {
        CircularProgressIndicator(color = c.accent, strokeWidth = 2.dp, modifier = Modifier.size(14.dp))
        Spacer(Modifier.width(10.dp))
        Text(
            "Waiting for you to sign in" + (left?.let { " · expires in %d:%02d".format(it / 60, it % 60) } ?: ""),
            style = ClanType.meta,
            color = c.textMuted,
            modifier = Modifier.weight(1f),
        )
        ClanButton("Cancel", onClick = onCancel, kind = ButtonKind.Ghost, height = 30.dp)
    }
    Text(st.verificationUrl, style = ClanType.monoStyle(10), color = c.textFaint, maxLines = 2, overflow = TextOverflow.Ellipsis)
}

/** A computer from the Connect account, shown among the manually added hosts. */
@Composable
fun ConnectHostRow(
    host: Host,
    device: SyncDevice?,
    route: ConnectRoute?,
    selected: Boolean,
    reachability: HostReachability?,
    detail: String?,
    onSelect: () -> Unit,
) {
    val c = Clan.colors
    val online = ConnectApi.isOnline(device?.lastSeen)
    Row(
        Modifier.fillMaxWidth().clickable(onClick = onSelect).padding(start = 12.dp, end = 12.dp, top = 8.dp, bottom = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(32.dp).clip(RoundedCornerShape(8.dp)).background(c.elevated), contentAlignment = Alignment.Center) {
            Icon(platformIcon(device?.platform.orEmpty()), null, tint = c.textMuted, modifier = Modifier.size(17.dp))
        }
        Spacer(Modifier.width(12.dp))
        Column(Modifier.weight(1f)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Dot(if (online) c.green else c.textFaint)
                Spacer(Modifier.width(7.dp))
                Text(
                    host.name,
                    style = ClanType.body.copy(fontWeight = FontWeight.Medium),
                    color = c.text,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f, fill = false),
                )
                Spacer(Modifier.width(8.dp))
                Badge("via Connect", BadgeTone.Neutral, pill = true)
            }
            val seen = device?.lastSeen?.let { relativeAgo(it) }.orEmpty()
            val meta = listOfNotNull(
                device?.platform?.takeIf { it.isNotBlank() }?.let(::platformLabel),
                if (online) "online" else if (seen.isNotEmpty()) "last seen $seen" else "offline",
            ).joinToString(" · ")
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(meta, style = ClanType.meta, color = c.textFaint, maxLines = 1)
                if (route != null) {
                    Spacer(Modifier.width(8.dp))
                    Badge(route.kind.label, routeTone(route.kind))
                }
            }
            if (reachability == HostReachability.Offline && detail != null) {
                Text(detail, style = ClanType.label, color = c.textFaint, maxLines = 3, overflow = TextOverflow.Ellipsis)
            }
        }
        if (selected) Icon(Icons.Outlined.Check, "Current host", tint = c.accent, modifier = Modifier.size(18.dp))
    }
}
