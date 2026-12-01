package dev.clanman.android.ui.screens.detail

import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ExpandMore
import androidx.compose.material.icons.outlined.HorizontalSplit
import androidx.compose.material.icons.outlined.PowerSettingsNew
import androidx.compose.material.icons.outlined.Terminal
import androidx.compose.material.icons.outlined.VerticalSplit
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.clanman.android.data.repo.ShellDock
import dev.clanman.android.ui.components.ClanIconButton
import dev.clanman.android.ui.theme.Clan
import dev.clanman.android.ui.theme.ClanType

private const val MIN_FRACTION = 0.18f
private const val MAX_FRACTION = 0.8f

/**
 * Tablet layout: [content] with the session's integrated shell docked at the bottom or on the
 * right (like VS Code's terminal panel), resizable by dragging the handle between them.
 */
@Composable
fun ShellPanelHost(
    vm: SessionDetailViewModel,
    dock: ShellDock,
    workspace: String,
    onDock: (ShellDock) -> Unit,
    onKill: () -> Unit,
    hidden: Boolean = false,
    content: @Composable () -> Unit,
) {
    val shellOpen by vm.shellOpen.collectAsState()
    val open = shellOpen && !hidden
    var bottomFraction by rememberSaveable { mutableFloatStateOf(0.38f) }
    var rightFraction by rememberSaveable { mutableFloatStateOf(0.42f) }
    val density = LocalDensity.current
    val panel: @Composable (Modifier) -> Unit = { m ->
        ShellPanel(vm, dock, workspace, onDock = onDock, onKill = onKill, onHide = { vm.setShellOpen(false) }, modifier = m)
    }
    // [content] keeps its slot whether or not the panel is open, so toggling the panel
    // doesn't reset the chat or reconnect the agent terminal.
    BoxWithConstraints(Modifier.fillMaxSize()) {
        if (dock == ShellDock.Bottom) {
            val totalPx = with(density) { maxHeight.toPx() }.coerceAtLeast(1f)
            Column(Modifier.fillMaxSize()) {
                Box(Modifier.weight(if (open) 1f - bottomFraction else 1f).fillMaxWidth()) { content() }
                if (open) {
                    DragHandle(vertical = false) { delta ->
                        bottomFraction = (bottomFraction - delta / totalPx).coerceIn(MIN_FRACTION, MAX_FRACTION)
                    }
                    panel(Modifier.weight(bottomFraction).fillMaxWidth())
                }
            }
        } else {
            val totalPx = with(density) { maxWidth.toPx() }.coerceAtLeast(1f)
            Row(Modifier.fillMaxSize()) {
                Box(Modifier.weight(if (open) 1f - rightFraction else 1f).fillMaxHeight()) { content() }
                if (open) {
                    DragHandle(vertical = true) { delta ->
                        rightFraction = (rightFraction - delta / totalPx).coerceIn(MIN_FRACTION, MAX_FRACTION)
                    }
                    panel(Modifier.weight(rightFraction).fillMaxHeight())
                }
            }
        }
    }
}

/** A hairline with a grab pill; drag along [vertical] = false → up/down, true → left/right. */
@Composable
private fun DragHandle(vertical: Boolean, onDrag: (Float) -> Unit) {
    val c = Clan.colors
    val state = rememberDraggableState(onDrag)
    val orientation = if (vertical) Orientation.Horizontal else Orientation.Vertical
    val m = if (vertical) Modifier.width(14.dp).fillMaxHeight() else Modifier.height(14.dp).fillMaxWidth()
    Box(
        m
            .background(c.panel)
            .draggable(state, orientation),
        contentAlignment = Alignment.Center,
    ) {
        // The 1dp divider plus a small grab pill in its middle.
        Box(if (vertical) Modifier.width(1.dp).fillMaxHeight().background(c.hairline) else Modifier.height(1.dp).fillMaxWidth().background(c.hairline))
        Box(
            (if (vertical) Modifier.width(4.dp).height(36.dp) else Modifier.width(36.dp).height(4.dp))
                .clip(RoundedCornerShape(2.dp))
                .background(c.borderStrong),
        )
    }
}

@Composable
private fun ShellPanel(
    vm: SessionDetailViewModel,
    dock: ShellDock,
    workspace: String,
    onDock: (ShellDock) -> Unit,
    onKill: () -> Unit,
    onHide: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val c = Clan.colors
    Column(modifier.background(c.canvas)) {
        Row(
            Modifier.fillMaxWidth().background(c.panel).padding(start = 12.dp, end = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(Icons.Outlined.Terminal, null, tint = c.textMuted, modifier = Modifier.size(15.dp))
            Spacer(Modifier.width(8.dp))
            Text("Shell", color = c.text, fontSize = 13.sp, fontWeight = FontWeight.Medium)
            Spacer(Modifier.width(8.dp))
            Text(
                workspace,
                color = c.textFaint,
                style = ClanType.monoStyle(11),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
            if (dock == ShellDock.Bottom) {
                ClanIconButton(Icons.Outlined.VerticalSplit, "Dock on the right", { onDock(ShellDock.Right) })
            } else {
                ClanIconButton(Icons.Outlined.HorizontalSplit, "Dock at the bottom", { onDock(ShellDock.Bottom) })
            }
            ClanIconButton(Icons.Outlined.PowerSettingsNew, "Close shell", onKill, tint = c.red)
            ClanIconButton(Icons.Outlined.ExpandMore, "Hide panel", onHide)
        }
        Box(Modifier.fillMaxWidth().height(1.dp).background(c.hairline))
        TerminalTab(vm, TerminalKind.Shell, allowFullscreen = false)
    }
}
