package dev.clanman.android.ui.screens.detail

import android.os.Handler
import android.os.Looper
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Keyboard
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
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
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import dev.clanman.android.data.api.PtyConnection
import dev.clanman.android.data.model.Session
import dev.clanman.android.data.repo.ClanmanRepository
import dev.clanman.android.ui.components.ButtonKind
import dev.clanman.android.ui.components.ClanButton
import dev.clanman.android.ui.components.EmptyState
import dev.clanman.android.ui.terminal.SpecialKey
import dev.clanman.android.ui.terminal.TerminalSurfaceView
import dev.clanman.android.ui.theme.Clan
import dev.clanman.android.ui.theme.ClanColors
import dev.clanman.android.ui.theme.ClanRadius
import dev.clanman.android.ui.theme.ClanType

/** ANSI 0–15 → theme tokens: surface, red, green, yellow, accent, purple, cyan, textMuted, then bright. */
private fun ansiPalette(c: ClanColors): IntArray = listOf(
    c.surface, c.red, c.green, c.yellow, c.accent, c.purple, c.cyan, c.textMuted,
    c.textFaint, c.red, c.green, c.yellow, c.accent, c.purple, c.cyan, c.text,
).map { it.toArgb() }.toIntArray()

@Composable
fun TerminalTab(repo: ClanmanRepository, session: Session) {
    val c = Clan.colors
    val context = LocalContext.current
    val currentHost by repo.currentHost.collectAsState()
    val host = currentHost
    if (host == null) {
        EmptyState(Icons.Outlined.Keyboard, "No host", "Pick a computer first.")
        return
    }
    val scope = rememberCoroutineScope()
    val view = remember { TerminalSurfaceView(context) }
    val main = remember { Handler(Looper.getMainLooper()) }
    // Connect machines keep one connection while their route changes; it re-probes on reconnect.
    val connectionKey = if (host.connectId != null) host.id else host.id + host.baseUrl
    val connection = remember(connectionKey, session.id) {
        PtyConnection({ attempt -> repo.ptyUrl(host, session.id, reprobe = attempt > 0) }, scope) { bytes ->
            main.post { view.feed(bytes) }
        }
    }
    val state by connection.state.collectAsState()
    var ctrl by remember { mutableStateOf(false) }

    LaunchedEffect(c) {
        view.setPalette(ansiPalette(c), c.text.toArgb(), c.canvas.toArgb(), c.accent.toArgb())
    }

    // Connect while visible; drop the socket when the app is backgrounded.
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    DisposableEffect(connection, lifecycle) {
        view.output = connection::send
        view.onResize = connection::resize
        view.onCtrlChanged = { ctrl = it }
        val (cols, rows) = view.currentSize()
        connection.resize(cols, rows)
        connection.start()
        // The socket usually dies while backgrounded; reconnect right away on return
        // instead of waiting out the backoff.
        var wasStopped = false
        val obs = LifecycleEventObserver { _, e ->
            when (e) {
                Lifecycle.Event.ON_STOP -> wasStopped = true
                Lifecycle.Event.ON_START -> if (wasStopped) {
                    wasStopped = false
                    connection.reconnectNow()
                }
                else -> Unit
            }
        }
        lifecycle.addObserver(obs)
        onDispose {
            lifecycle.removeObserver(obs)
            view.output = null
            view.onResize = null
            connection.close()
        }
    }

    Column(Modifier.fillMaxSize().background(c.canvas)) {
        Box(Modifier.weight(1f).fillMaxWidth().padding(horizontal = 4.dp, vertical = 4.dp)) {
            AndroidView(factory = { view }, modifier = Modifier.fillMaxSize())
            if (state !is PtyConnection.State.Connected) {
                ReconnectOverlay(state, onRetry = connection::reconnectNow, modifier = Modifier.align(Alignment.Center))
            }
        }
        AccessoryRow(
            ctrl = ctrl,
            onCtrl = { view.ctrlArmed = !view.ctrlArmed },
            onKey = view::sendKey,
            onText = { view.sendTyped(it) },
            onKeyboard = view::showKeyboard,
        )
    }
}

@Composable
private fun ReconnectOverlay(state: PtyConnection.State, onRetry: () -> Unit, modifier: Modifier = Modifier) {
    val c = Clan.colors
    val shape = RoundedCornerShape(ClanRadius.card)
    Column(
        modifier
            .clip(shape)
            .background(c.surface.copy(alpha = 0.96f))
            .border(1.dp, c.cardOutline, shape)
            .padding(horizontal = 20.dp, vertical = 16.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            CircularProgressIndicator(color = c.accent, strokeWidth = 2.dp, modifier = Modifier.size(14.dp))
            Spacer(Modifier.size(10.dp))
            Text(
                if (state is PtyConnection.State.Connecting) "Connecting…" else "Reconnecting…",
                color = c.text,
                fontSize = 14.sp,
                fontWeight = FontWeight.Medium,
            )
        }
        if (state is PtyConnection.State.Reconnecting) {
            state.error?.let {
                Text(it, color = c.textFaint, fontSize = 11.sp, maxLines = 4, textAlign = androidx.compose.ui.text.style.TextAlign.Center)
            }
            if (state.attempt > 1) ClanButton("Retry now", onRetry, kind = ButtonKind.Secondary, height = 30.dp)
        }
    }
}

/** Soft-keyboard accessory row: Esc, Tab, Ctrl, arrows, and y / n quick keys. */
@Composable
private fun AccessoryRow(
    ctrl: Boolean,
    onCtrl: () -> Unit,
    onKey: (SpecialKey) -> Unit,
    onText: (String) -> Unit,
    onKeyboard: () -> Unit,
) {
    val c = Clan.colors
    Column(Modifier.fillMaxWidth().background(c.panel)) {
        Box(Modifier.fillMaxWidth().height(1.dp).background(c.hairline))
        Row(
            Modifier
                .fillMaxWidth()
                .horizontalScroll(rememberScrollState())
                .padding(horizontal = 6.dp, vertical = 6.dp),
            horizontalArrangement = Arrangement.spacedBy(5.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            KeyCap("Esc") { onKey(SpecialKey.Esc) }
            KeyCap("Tab") { onKey(SpecialKey.Tab) }
            KeyCap("Ctrl", active = ctrl, onClick = onCtrl)
            KeyCap("↑") { onKey(SpecialKey.Up) }
            KeyCap("↓") { onKey(SpecialKey.Down) }
            KeyCap("←") { onKey(SpecialKey.Left) }
            KeyCap("→") { onKey(SpecialKey.Right) }
            KeyCap("y", accent = true) { onText("y") }
            KeyCap("n", accent = true) { onText("n") }
            KeyCap("⏎") { onKey(SpecialKey.Enter) }
            KeyCap("^C") { onText("\u0003") }
            Box(
                Modifier
                    .heightIn(min = 36.dp)
                    .clip(RoundedCornerShape(ClanRadius.control))
                    .clickable(onClick = onKeyboard)
                    .padding(horizontal = 10.dp, vertical = 8.dp),
                contentAlignment = Alignment.Center,
            ) { Icon(Icons.Outlined.Keyboard, "Show keyboard", tint = c.textMuted, modifier = Modifier.size(18.dp)) }
        }
    }
}

@Composable
private fun KeyCap(label: String, active: Boolean = false, accent: Boolean = false, onClick: () -> Unit) {
    val c = Clan.colors
    val shape = RoundedCornerShape(ClanRadius.control)
    Box(
        Modifier
            .heightIn(min = 36.dp)
            .widthIn(min = 40.dp)
            .clip(shape)
            .background(if (active) c.elevated else c.surface)
            .border(1.dp, if (active) c.borderStrong else c.border, shape)
            .clickable(onClick = onClick)
            .padding(horizontal = 10.dp, vertical = 8.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            label,
            color = when {
                active -> c.text
                accent -> c.accent
                else -> c.textMuted
            },
            style = ClanType.monoStyle(13).copy(fontWeight = FontWeight.Medium),
        )
    }
}
