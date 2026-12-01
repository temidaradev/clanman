package dev.clanman.android.ui.screens.settings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.CloudDone
import androidx.compose.material.icons.outlined.CloudOff
import androidx.compose.material.icons.outlined.HorizontalSplit
import androidx.compose.material.icons.outlined.Terminal
import androidx.compose.material.icons.outlined.TextFields
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import dev.clanman.android.data.repo.AppSettings
import dev.clanman.android.data.repo.ClanmanRepository
import dev.clanman.android.data.repo.ShellDock
import dev.clanman.android.data.repo.SyncStatus
import dev.clanman.android.ui.components.ClanButton
import dev.clanman.android.ui.components.SelectablePill
import dev.clanman.android.ui.components.SettingsGroup
import dev.clanman.android.ui.components.SettingsRow
import dev.clanman.android.ui.theme.Clan
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import kotlin.math.roundToInt

/** "Synced with your account" / "Local only", with the last sync and a manual sync button. */
@Composable
internal fun SyncSection(repo: ClanmanRepository) {
    val c = Clan.colors
    val signedIn by repo.connect.signedIn.collectAsState()
    val account by repo.connect.account.collectAsState()
    val status by repo.sync.status.collectAsState()
    val time = remember { DateTimeFormatter.ofPattern("HH:mm").withZone(ZoneId.systemDefault()) }
    val who = account?.let { a -> a.name.ifBlank { a.email }.ifBlank { null } }?.let { "$it · " }.orEmpty()
    val (title, subtitle) = when (val st = status) {
        SyncStatus.LocalOnly -> "Local only" to
            "Sign in to Clanman Connect (Computers) to share these settings across your devices."
        SyncStatus.Syncing -> "Synced with your account" to "${who}Syncing…"
        is SyncStatus.Synced -> "Synced with your account" to "${who}last synced ${time.format(st.at)}"
        is SyncStatus.Failed -> (if (signedIn) "Synced with your account" else "Local only") to "Not synced right now: ${st.message}"
    }
    SettingsGroup("Sync", footer = "Theme, working indicator, chat and terminal preferences and New Session defaults follow your account.") {
        SettingsRow(
            title,
            subtitle = subtitle,
            icon = if (status is SyncStatus.LocalOnly) Icons.Outlined.CloudOff else Icons.Outlined.CloudDone,
            showDivider = false,
        ) {
            if (signedIn) {
                if (status is SyncStatus.Syncing) {
                    CircularProgressIndicator(color = c.accent, strokeWidth = 2.dp, modifier = Modifier.size(16.dp))
                } else {
                    ClanButton("Sync now", repo.sync::syncNow, height = 30.dp)
                }
            }
        }
    }
}

/** Chat text size, terminal font size (also pinch-to-zoom) and where the shell panel docks. */
@Composable
internal fun TerminalSettings(repo: ClanmanRepository, s: AppSettings) {
    SettingsGroup("Chat & terminal", footer = "Pinch the terminal to zoom. Tablets dock the shell as a panel; phones show it as the Shell tab.") {
        var chat by remember(s.chatFontSize) { mutableFloatStateOf(s.chatFontSize.toFloat()) }
        SettingsRow("Chat text size", subtitle = "${chat.toInt()} sp", icon = Icons.Outlined.TextFields, showDivider = false) {}
        ClanSlider(
            value = chat,
            onChange = { chat = it },
            onDone = { repo.updateSettings { setChatFontSize(chat.toInt()) } },
            range = AppSettings.CHAT_FONT_RANGE.first.toFloat()..AppSettings.CHAT_FONT_RANGE.last.toFloat(),
        )
        var term by remember(s.terminalFontSize) { mutableFloatStateOf(s.terminalFontSize.toFloat()) }
        SettingsRow("Terminal font size", subtitle = "${term.toInt()} sp", icon = Icons.Outlined.Terminal, showDivider = false) {}
        ClanSlider(
            value = term,
            onChange = { term = it },
            onDone = { repo.updateSettings { setTerminalFontSize(term.toInt()) } },
            range = AppSettings.TERMINAL_FONT_RANGE.first.toFloat()..AppSettings.TERMINAL_FONT_RANGE.last.toFloat(),
        )
        SettingsRow("Shell panel", subtitle = "Where the integrated shell docks", icon = Icons.Outlined.HorizontalSplit, showDivider = false) {
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                ShellDock.entries.forEach { d ->
                    SelectablePill(d.label, s.shellPanel == d, { repo.updateSettings { setShellPanel(d) } })
                }
            }
        }
    }
}

/** Accent slider snapping to whole numbers. */
@Composable
internal fun ClanSlider(value: Float, onChange: (Float) -> Unit, onDone: () -> Unit, range: ClosedFloatingPointRange<Float>) {
    val c = Clan.colors
    Slider(
        value = value,
        onValueChange = { onChange(it.roundToInt().toFloat()) },
        onValueChangeFinished = onDone,
        valueRange = range,
        colors = SliderDefaults.colors(
            thumbColor = c.accent,
            activeTrackColor = c.accent,
            inactiveTrackColor = c.elevated,
        ),
        modifier = Modifier.padding(horizontal = 14.dp),
    )
}
