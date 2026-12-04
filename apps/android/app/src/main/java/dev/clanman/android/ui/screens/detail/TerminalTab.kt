package dev.clanman.android.ui.screens.detail

import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import android.os.Handler
import android.os.Looper
import android.view.HapticFeedbackConstants
import android.view.KeyEvent
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.waitForUpOrCancellation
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
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ContentCopy
import androidx.compose.material.icons.outlined.ContentPaste
import androidx.compose.material.icons.outlined.Fullscreen
import androidx.compose.material.icons.outlined.FullscreenExit
import androidx.compose.material.icons.outlined.Keyboard
import androidx.compose.material.icons.outlined.SelectAll
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import dev.clanman.android.data.api.PtyConnection
import dev.clanman.android.data.model.Host
import dev.clanman.android.data.repo.ClanmanRepository
import dev.clanman.android.ui.components.ButtonKind
import dev.clanman.android.ui.components.ClanButton
import dev.clanman.android.ui.components.EmptyState
import dev.clanman.android.ui.terminal.ModState
import dev.clanman.android.ui.terminal.TerminalSurfaceView
import dev.clanman.android.ui.theme.Clan
import dev.clanman.android.ui.theme.ClanColors
import dev.clanman.android.ui.theme.ClanRadius
import dev.clanman.android.ui.theme.ClanType
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** Terminal full-screen mode (hides the app bars and system bars); provided by the root. */
val LocalTerminalFullscreen = compositionLocalOf<MutableState<Boolean>> { mutableStateOf(false) }

/** What a terminal pane is attached to: the agent's tmux pane or the session's integrated shell. */
enum class TerminalKind { Agent, Shell }

/** ANSI 0–15 → theme tokens: surface, red, green, yellow, accent, purple, cyan, textMuted, then bright. */
private fun ansiPalette(c: ClanColors): IntArray = listOf(
    c.surface, c.red, c.green, c.yellow, c.accent, c.purple, c.cyan, c.textMuted,
    c.textFaint, c.red, c.green, c.yellow, c.accent, c.purple, c.cyan, c.text,
).map { it.toArgb() }.toIntArray()

/** The Terminal (agent pane) or Shell tab of a session, on the session's own machine. */
@Composable
fun TerminalTab(vm: SessionDetailViewModel, kind: TerminalKind = TerminalKind.Agent, allowFullscreen: Boolean = true) {
    val hosts by vm.repo.hosts.collectAsState()
    val host = vm.hostId?.let { id -> hosts.firstOrNull { it.id == id } }
    if (host == null) {
        EmptyState(Icons.Outlined.Keyboard, "No host", "Pick a computer first.")
        return
    }
    val generation by vm.shellGeneration.collectAsState()
    TerminalPane(
        vm.repo,
        host,
        vm.sessionId,
        kind,
        generation = if (kind == TerminalKind.Shell) generation else 0,
        allowFullscreen = allowFullscreen,
    )
}

/**
 * A live terminal: the daemon's PTY (or shell) WebSocket drawn by [TerminalSurfaceView], with
 * a connection chip, selection actions and the soft-keyboard key row.
 */
@Composable
fun TerminalPane(
    repo: ClanmanRepository,
    host: Host,
    sessionId: String,
    kind: TerminalKind,
    modifier: Modifier = Modifier,
    generation: Int = 0,
    allowFullscreen: Boolean = true,
) {
    val c = Clan.colors
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val settings by repo.settings.collectAsState()
    val routes by repo.connect.routes.collectAsState()
    val view = remember(sessionId, kind, generation) { TerminalSurfaceView(context) }
    val main = remember { Handler(Looper.getMainLooper()) }
    // Connect machines keep one connection while their route changes; it re-probes on reconnect.
    val connectionKey = if (host.connectId != null) host.id else host.id + host.baseUrl
    val connection = remember(connectionKey, sessionId, kind, generation) {
        PtyConnection(
            { attempt ->
                when (kind) {
                    TerminalKind.Agent -> repo.ptyUrl(host, sessionId, reprobe = attempt > 0)
                    TerminalKind.Shell -> repo.shellUrl(host, sessionId, reprobe = attempt > 0)
                }
            },
            scope,
        ) { bytes -> main.post { view.feed(bytes) } }
    }
    val state by connection.state.collectAsState()
    var ctrl by remember { mutableStateOf(ModState.Off) }
    var alt by remember { mutableStateOf(ModState.Off) }
    var hasSelection by remember { mutableStateOf(false) }
    var zoomLabel by remember { mutableStateOf<Int?>(null) }
    var zoomTick by remember { mutableIntStateOf(0) }
    val fullscreenState = LocalTerminalFullscreen.current
    val fullscreen = allowFullscreen && fullscreenState.value
    val currentRepo by rememberUpdatedState(repo)

    LaunchedEffect(c, view) {
        view.setPalette(ansiPalette(c), c.text.toArgb(), c.canvas.toArgb(), c.accent.toArgb())
    }
    LaunchedEffect(settings.terminalFontSize, view) {
        view.setFontSize(settings.terminalFontSize)
    }
    // Hide the "14 sp" bubble shortly after a pinch.
    LaunchedEffect(zoomTick) {
        if (zoomLabel != null) {
            delay(900)
            zoomLabel = null
        }
    }

    // Connect while visible; drop the socket when the app is backgrounded.
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    DisposableEffect(connection, view, lifecycle) {
        view.output = connection::send
        view.onResize = connection::resize
        view.onModifiersChanged = { cs, a -> ctrl = cs; alt = a }
        view.onSelectionChanged = { hasSelection = it }
        view.onFontSizeChanged = { sp, commit ->
            zoomLabel = sp
            zoomTick++
            if (commit) currentRepo.updateSettings { setTerminalFontSize(sp) }
        }
        val (cols, rows) = view.currentSize()
        connection.resize(cols, rows)
        connection.start()
        // Drop the socket when backgrounded and reconnect right away on return.
        var wasStopped = false
        val obs = LifecycleEventObserver { _, e ->
            when (e) {
                Lifecycle.Event.ON_STOP -> {
                    wasStopped = true
                    connection.pause()
                }
                Lifecycle.Event.ON_START -> if (wasStopped) {
                    wasStopped = false
                    connection.resume()
                }
                else -> Unit
            }
        }
        lifecycle.addObserver(obs)
        onDispose {
            lifecycle.removeObserver(obs)
            main.removeCallbacksAndMessages(null)
            view.output = null
            view.onResize = null
            view.onModifiersChanged = null
            view.onSelectionChanged = null
            view.onFontSizeChanged = null
            connection.close()
        }
    }

    FullscreenEffect(fullscreen)
    BackHandler(enabled = fullscreen) { fullscreenState.value = false }
    if (allowFullscreen) {
        DisposableEffect(Unit) { onDispose { fullscreenState.value = false } }
    }

    Column(modifier.fillMaxSize().background(c.canvas)) {
        Box(Modifier.weight(1f).fillMaxWidth().padding(horizontal = 4.dp, vertical = 4.dp)) {
            AndroidView(factory = { view }, modifier = Modifier.fillMaxSize().clipToBounds())
            ConnectionChip(
                state = state,
                route = remember(routes, host) { repo.routeLabel(host) },
                onRetry = connection::reconnectNow,
                modifier = Modifier.align(Alignment.TopEnd).padding(6.dp),
            )
            val s = state
            if (s is PtyConnection.State.Reconnecting) {
                // A 404 on the shell means that computer's daemon predates the integrated shell.
                val tooOld = kind == TerminalKind.Shell && s.error == "HTTP 404"
                if (tooOld || s.attempt > 1) {
                    val shown = if (tooOld) {
                        s.copy(error = "This computer's Clanman is too old for the shell. Update it to 0.1.3 or newer (clanman update) and restart the daemon.")
                    } else {
                        s
                    }
                    ReconnectOverlay(shown, onRetry = connection::reconnectNow, modifier = Modifier.align(Alignment.Center))
                }
            }
            if (hasSelection) {
                SelectionBar(
                    onCopy = { view.copySelection() },
                    onPaste = { view.clearSelection(); view.pasteClipboard() },
                    onSelectAll = view::selectAll,
                    onClose = view::clearSelection,
                    modifier = Modifier.align(Alignment.TopCenter).padding(top = 6.dp),
                )
            }
            zoomLabel?.let { sp ->
                Text(
                    "$sp sp",
                    color = c.text,
                    style = ClanType.monoStyle(13),
                    modifier = Modifier
                        .align(Alignment.Center)
                        .clip(RoundedCornerShape(ClanRadius.panelBox))
                        .background(c.surface.copy(alpha = 0.92f))
                        .border(1.dp, c.cardOutline, RoundedCornerShape(ClanRadius.panelBox))
                        .padding(horizontal = 14.dp, vertical = 8.dp),
                )
            }
        }
        KeyRow(
            ctrl = ctrl,
            alt = alt,
            onModifier = view::tapModifier,
            onKeyCode = { view.sendKeyCode(it) },
            onText = { view.sendTyped(it) },
            onPaste = { view.pasteClipboard() },
            onKeyboard = view::showKeyboard,
            fullscreen = if (allowFullscreen) fullscreen else null,
            onFullscreen = { fullscreenState.value = !fullscreenState.value },
        )
    }
}

/** Hides the status and navigation bars while [enabled] (swipe from an edge shows them briefly). */
@Composable
private fun FullscreenEffect(enabled: Boolean) {
    val view = LocalView.current
    DisposableEffect(enabled) {
        val window = view.context.findActivity()?.window
        val controller = window?.let { WindowCompat.getInsetsController(it, view) }
        if (enabled && controller != null) {
            controller.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            controller.hide(WindowInsetsCompat.Type.systemBars())
        }
        onDispose {
            if (enabled) controller?.show(WindowInsetsCompat.Type.systemBars())
        }
    }
}

private tailrec fun Context.findActivity(): Activity? = when (this) {
    is Activity -> this
    is ContextWrapper -> baseContext.findActivity()
    else -> null
}

/**
 * "Connected · Relay" / "Reconnecting…": a small chip in the corner. Once connected it shrinks
 * to a dot after a few seconds; tap it to see the route again (or to retry while reconnecting).
 */
@Composable
private fun ConnectionChip(state: PtyConnection.State, route: String, onRetry: () -> Unit, modifier: Modifier = Modifier) {
    val c = Clan.colors
    val connected = state is PtyConnection.State.Connected
    var expanded by remember(state) { mutableStateOf(true) }
    LaunchedEffect(state, expanded) {
        if (connected && expanded) {
            delay(3_000)
            expanded = false
        }
    }
    val (dot, label) = when (state) {
        PtyConnection.State.Connected -> c.green to "Connected · $route"
        PtyConnection.State.Connecting -> c.accent to "Connecting…"
        is PtyConnection.State.Reconnecting -> c.yellow to "Reconnecting…"
        PtyConnection.State.Closed -> c.textFaint to "Disconnected"
    }
    val shape = RoundedCornerShape(50)
    Row(
        modifier
            .clip(shape)
            .background(c.surface.copy(alpha = 0.9f))
            .border(1.dp, c.cardOutline, shape)
            .clickable { if (connected) expanded = !expanded else onRetry() }
            .padding(horizontal = if (expanded) 10.dp else 7.dp, vertical = 5.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (!connected && state !is PtyConnection.State.Closed) {
            CircularProgressIndicator(color = dot, strokeWidth = 1.5.dp, modifier = Modifier.size(9.dp))
        } else {
            Box(Modifier.size(7.dp).clip(CircleShape).background(dot))
        }
        if (expanded || !connected) {
            Spacer(Modifier.width(6.dp))
            Text(label, color = c.textMuted, fontSize = 11.sp, fontWeight = FontWeight.Medium, maxLines = 1)
        }
    }
}

@Composable
private fun ReconnectOverlay(state: PtyConnection.State.Reconnecting, onRetry: () -> Unit, modifier: Modifier = Modifier) {
    val c = Clan.colors
    val shape = RoundedCornerShape(ClanRadius.card)
    Column(
        modifier
            .widthIn(max = 320.dp)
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
            Text("Reconnecting…", color = c.text, fontSize = 14.sp, fontWeight = FontWeight.Medium)
        }
        state.error?.let {
            Text(it, color = c.textFaint, fontSize = 11.sp, maxLines = 4, textAlign = TextAlign.Center)
        }
        ClanButton("Retry now", onRetry, kind = ButtonKind.Secondary, height = 30.dp)
    }
}

@Composable
private fun SelectionBar(onCopy: () -> Unit, onPaste: () -> Unit, onSelectAll: () -> Unit, onClose: () -> Unit, modifier: Modifier = Modifier) {
    val c = Clan.colors
    val shape = RoundedCornerShape(ClanRadius.panelBox)
    Row(
        modifier
            .clip(shape)
            .background(c.surface)
            .border(1.dp, c.borderStrong, shape)
            .padding(horizontal = 4.dp, vertical = 2.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        BarAction(Icons.Outlined.ContentCopy, "Copy", onCopy)
        BarAction(Icons.Outlined.ContentPaste, "Paste", onPaste)
        BarAction(Icons.Outlined.SelectAll, "All", onSelectAll)
        BarAction(Icons.Outlined.Close, null, onClose)
    }
}

@Composable
private fun BarAction(icon: ImageVector, label: String?, onClick: () -> Unit) {
    val c = Clan.colors
    Row(
        Modifier
            .clip(RoundedCornerShape(ClanRadius.control))
            .clickable(onClick = onClick)
            .padding(horizontal = 10.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(icon, label ?: "Clear selection", tint = c.text, modifier = Modifier.size(16.dp))
        if (label != null) {
            Spacer(Modifier.width(6.dp))
            Text(label, color = c.text, fontSize = 13.sp, fontWeight = FontWeight.Medium)
        }
    }
}

/**
 * Soft-keyboard key row: Esc, Tab, sticky Ctrl / Alt (tap = next key, double-tap = lock),
 * arrows, Home / End / PgUp / PgDn (held arrows repeat), symbols that are awkward on phone
 * keyboards, Paste, keyboard and full-screen toggles. Scrolls sideways when it doesn't fit.
 */
@Composable
private fun KeyRow(
    ctrl: ModState,
    alt: ModState,
    onModifier: (isCtrl: Boolean) -> Unit,
    onKeyCode: (Int) -> Unit,
    onText: (String) -> Unit,
    onPaste: () -> Unit,
    onKeyboard: () -> Unit,
    fullscreen: Boolean?,
    onFullscreen: () -> Unit,
) {
    val c = Clan.colors
    val haptic = LocalView.current
    fun tick() = haptic.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
    Column(Modifier.fillMaxWidth().background(c.panel)) {
        Box(Modifier.fillMaxWidth().height(1.dp).background(c.hairline))
        Row(
            Modifier.fillMaxWidth().padding(horizontal = 6.dp, vertical = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Row(
                Modifier
                    .weight(1f)
                    .horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(5.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                KeyCap("Esc", onTick = ::tick) { onKeyCode(KeyEvent.KEYCODE_ESCAPE) }
                KeyCap("Tab", onTick = ::tick) { onKeyCode(KeyEvent.KEYCODE_TAB) }
                KeyCap("⇧Tab", onTick = ::tick) { onText("\u001b[Z") }
                KeyCap("Ctrl", mod = ctrl, onTick = ::tick) { onModifier(true) }
                KeyCap("Alt", mod = alt, onTick = ::tick) { onModifier(false) }
                KeyCap("^C", onTick = ::tick) { onText("\u0003") }
                KeyCap("↑", repeat = true, onTick = ::tick) { onKeyCode(KeyEvent.KEYCODE_DPAD_UP) }
                KeyCap("↓", repeat = true, onTick = ::tick) { onKeyCode(KeyEvent.KEYCODE_DPAD_DOWN) }
                KeyCap("←", repeat = true, onTick = ::tick) { onKeyCode(KeyEvent.KEYCODE_DPAD_LEFT) }
                KeyCap("→", repeat = true, onTick = ::tick) { onKeyCode(KeyEvent.KEYCODE_DPAD_RIGHT) }
                KeyCap("Home", onTick = ::tick) { onKeyCode(KeyEvent.KEYCODE_MOVE_HOME) }
                KeyCap("End", onTick = ::tick) { onKeyCode(KeyEvent.KEYCODE_MOVE_END) }
                KeyCap("PgUp", repeat = true, onTick = ::tick) { onKeyCode(KeyEvent.KEYCODE_PAGE_UP) }
                KeyCap("PgDn", repeat = true, onTick = ::tick) { onKeyCode(KeyEvent.KEYCODE_PAGE_DOWN) }
                listOf("|", "~", "/", "-", "_").forEach { s -> KeyCap(s, accent = true, onTick = ::tick) { onText(s) } }
                IconKey(Icons.Outlined.ContentPaste, "Paste") { tick(); onPaste() }
            }
            Spacer(Modifier.width(4.dp))
            Box(Modifier.width(1.dp).height(24.dp).background(c.hairline))
            Spacer(Modifier.width(4.dp))
            IconKey(Icons.Outlined.Keyboard, "Show keyboard") { tick(); onKeyboard() }
            if (fullscreen != null) {
                IconKey(
                    if (fullscreen) Icons.Outlined.FullscreenExit else Icons.Outlined.Fullscreen,
                    if (fullscreen) "Exit full screen" else "Full screen",
                ) { tick(); onFullscreen() }
            }
        }
    }
}

@Composable
private fun IconKey(icon: ImageVector, description: String, onClick: () -> Unit) {
    val c = Clan.colors
    Box(
        Modifier
            .heightIn(min = 36.dp)
            .clip(RoundedCornerShape(ClanRadius.control))
            .clickable(onClick = onClick)
            .padding(horizontal = 10.dp, vertical = 8.dp),
        contentAlignment = Alignment.Center,
    ) { Icon(icon, description, tint = c.textMuted, modifier = Modifier.size(18.dp)) }
}

@Composable
private fun KeyCap(
    label: String,
    mod: ModState? = null,
    accent: Boolean = false,
    repeat: Boolean = false,
    onTick: () -> Unit,
    onPress: () -> Unit,
) {
    val c = Clan.colors
    val shape = RoundedCornerShape(ClanRadius.control)
    val scope = rememberCoroutineScope()
    val press by rememberUpdatedState(onPress)
    val (bg, outline, fg) = when (mod) {
        ModState.Locked -> Triple(c.accent, c.accent, c.onAccent)
        ModState.Once -> Triple(c.accentSoft, c.accentLine, c.accent)
        else -> Triple(c.surface, c.border, if (accent) c.accent else c.textMuted)
    }
    val base = Modifier
        .heightIn(min = 36.dp)
        .widthIn(min = 40.dp)
        .clip(shape)
        .background(bg)
        .border(1.dp, outline, shape)
    val input = if (repeat) {
        // Fires on release, or repeatedly while held; a sideways drag scrolls the row instead.
        base.pointerInput(Unit) {
            awaitEachGesture {
                awaitFirstDown()
                var repeated = false
                val job = scope.launch {
                    delay(REPEAT_DELAY_MS)
                    while (true) {
                        repeated = true
                        onTick()
                        press()
                        delay(REPEAT_INTERVAL_MS)
                    }
                }
                val up = waitForUpOrCancellation()
                job.cancel()
                if (up != null && !repeated) {
                    onTick()
                    press()
                }
            }
        }
    } else {
        base.clickable { onTick(); press() }
    }
    Box(input.padding(horizontal = 10.dp, vertical = 8.dp), contentAlignment = Alignment.Center) {
        Text(
            label,
            color = fg,
            style = ClanType.monoStyle(13).copy(fontWeight = if (mod != null && mod != ModState.Off) FontWeight.SemiBold else FontWeight.Medium),
        )
    }
}

private const val REPEAT_DELAY_MS = 400L
private const val REPEAT_INTERVAL_MS = 55L
