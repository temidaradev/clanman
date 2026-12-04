package dev.clanman.android.ui.screens.settings

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Computer
import androidx.compose.material.icons.outlined.Lightbulb
import androidx.compose.runtime.LaunchedEffect
import dev.clanman.android.data.update.AppUpdater
import dev.clanman.android.ui.components.UpdatesSection
import androidx.compose.material.icons.outlined.Refresh
import androidx.compose.material.icons.outlined.SwapHoriz
import androidx.compose.material.icons.outlined.Timer
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.clanman.android.data.repo.AppSettings
import dev.clanman.android.data.repo.ClanmanRepository
import dev.clanman.android.data.repo.SpinnerStyle
import dev.clanman.android.ui.components.ButtonKind
import dev.clanman.android.ui.components.ClanButton
import dev.clanman.android.ui.components.ClanSwitch
import dev.clanman.android.ui.components.ClanTextField
import dev.clanman.android.ui.components.SectionLabel
import dev.clanman.android.ui.components.SelectablePill
import dev.clanman.android.ui.components.SettingsGroup
import dev.clanman.android.ui.components.SettingsRow
import dev.clanman.android.ui.components.WorkingIndicator
import dev.clanman.android.ui.theme.Clan
import dev.clanman.android.ui.theme.ClanColors
import dev.clanman.android.ui.theme.ClanRadius
import dev.clanman.android.ui.theme.ClanType
import dev.clanman.android.ui.theme.ThemeId
import kotlin.random.Random

private fun parseLines(text: String) = text.lines().map { it.trim() }.filter { it.isNotEmpty() }

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun SettingsScreen(repo: ClanmanRepository, onManageHosts: () -> Unit, updater: AppUpdater) {
    val c = Clan.colors
    val s by repo.settings.collectAsState()
    val hosts by repo.hosts.collectAsState()
    val current by repo.currentHost.collectAsState()

    Column(
        Modifier
            .fillMaxSize()
            .background(c.canvas)
            .imePadding()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 16.dp),
        verticalArrangement = Arrangement.spacedBy(22.dp),
    ) {
        Text("Settings", style = ClanType.pageTitle, color = c.text, modifier = Modifier.padding(start = 4.dp, top = 14.dp))

        // ---- Sync
        SyncSection(repo)

        // ---- Updates
        UpdatesSection(updater)

        // ---- Theme
        Column {
            SectionLabel("Theme", Modifier.padding(start = 4.dp, bottom = 8.dp))
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                ThemeId.entries.forEach { id ->
                    ThemeSwatch(id, selected = s.theme == id) { repo.updateSettings { setTheme(id) } }
                }
            }
        }

        // ---- Working indicator
        WorkingIndicatorSettings(repo, s)

        // ---- Chat & terminal
        TerminalSettings(repo, s)

        // ---- Sessions
        SettingsGroup("Sessions", footer = "How often the session list and chat refresh while the app is open.") {
            var poll by remember(s.pollSeconds) { mutableFloatStateOf(s.pollSeconds.toFloat()) }
            SettingsRow("Poll interval", subtitle = "${poll.toInt()} s", icon = Icons.Outlined.Timer, showDivider = false) {}
            Slider(
                value = poll,
                onValueChange = { poll = it },
                onValueChangeFinished = { repo.updateSettings { setPollSeconds(poll.toInt()) } },
                valueRange = 1f..15f,
                steps = 13,
                colors = SliderDefaults.colors(
                    thumbColor = c.accent,
                    activeTrackColor = c.accent,
                    inactiveTrackColor = c.elevated,
                    activeTickColor = c.onAccent.copy(alpha = 0.4f),
                    inactiveTickColor = c.borderStrong,
                ),
                modifier = Modifier.padding(horizontal = 14.dp),
            )
        }

        // ---- Hosts
        SettingsGroup("Computers") {
            SettingsRow(
                "Manage computers",
                subtitle = "${hosts.size} saved" + (current?.let { " · using ${it.name}" } ?: ""),
                icon = Icons.Outlined.Computer,
                onClick = onManageHosts,
                showDivider = false,
            )
        }

        // ---- About
        SettingsGroup("About") {
            SettingsRow(
                "Control plane for AI coding agents",
                subtitle = "Sessions run in tmux on your computers; this app talks to each computer's clanmand over HTTP + WebSocket.",
                showDivider = false,
            )
        }
        Spacer(Modifier.size(24.dp))
    }
}

@Composable
private fun ThemeSwatch(id: ThemeId, selected: Boolean, onClick: () -> Unit) {
    val c = Clan.colors
    val t = ClanColors.of(id)
    val shape = RoundedCornerShape(ClanRadius.panelBox)
    Column(
        Modifier
            .width(104.dp)
            .clip(shape)
            .background(t.canvas)
            .border(if (selected) 2.dp else 1.dp, if (selected) c.accent else c.border, shape)
            .clickable(onClick = onClick)
            .padding(10.dp),
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            listOf(t.accent, t.green, t.yellow, t.red, t.purple).forEach {
                Box(Modifier.size(10.dp).clip(CircleShape).background(it))
            }
        }
        Spacer(Modifier.size(8.dp))
        Box(Modifier.fillMaxWidth().height(6.dp).clip(RoundedCornerShape(3.dp)).background(t.surface))
        Spacer(Modifier.size(8.dp))
        Text(id.label, color = t.text, fontSize = 12.sp, fontWeight = FontWeight.Medium)
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun WorkingIndicatorSettings(repo: ClanmanRepository, s: AppSettings) {
    val c = Clan.colors
    var previewStart by remember { mutableLongStateOf(System.currentTimeMillis()) }
    var previewSeed by remember { mutableIntStateOf(Random.nextInt(10_000)) }
    var verbsText by remember { mutableStateOf(s.verbs.joinToString("\n")) }
    var tipsText by remember { mutableStateOf(s.tips.joinToString("\n")) }
    // Lists this screen wrote; anything else arriving (settings sync from another device) replaces the text.
    val ownWrites = remember { ArrayDeque<List<String>>() }
    fun wrote(list: List<String>) {
        ownWrites.addLast(list)
        while (ownWrites.size > 40) ownWrites.removeFirst()
    }
    LaunchedEffect(s.verbs) {
        if (parseLines(verbsText) != s.verbs && s.verbs !in ownWrites) verbsText = s.verbs.joinToString("\n")
    }
    LaunchedEffect(s.tips) {
        if (parseLines(tipsText) != s.tips && s.tips !in ownWrites) tipsText = s.tips.joinToString("\n")
    }

    Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
        Column {
            SectionLabel("Working indicator", Modifier.padding(start = 4.dp, bottom = 8.dp)) {
                Text(
                    "Shuffle",
                    color = c.textMuted,
                    fontSize = 12.sp,
                    modifier = Modifier
                        .clip(RoundedCornerShape(ClanRadius.control))
                        .clickable { previewSeed = Random.nextInt(10_000); previewStart = System.currentTimeMillis() }
                        .padding(horizontal = 8.dp, vertical = 4.dp),
                )
            }
            Box(
                Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(ClanRadius.panelBox))
                    .background(c.surface)
                    .border(1.dp, c.cardOutline, RoundedCornerShape(ClanRadius.panelBox))
                    .padding(14.dp),
            ) {
                WorkingIndicator(
                    startedAtMillis = previewStart,
                    seed = previewSeed,
                    settings = s,
                    activity = if (s.mirrorAgentStatus) "Synthesizing… (12s · ↓ 1.2k tokens)" else null,
                )
            }
        }

        Column {
            SectionLabel("Spinner", Modifier.padding(start = 4.dp, bottom = 8.dp))
            FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                SpinnerStyle.entries.forEach { style ->
                    SelectablePill(
                        "${style.frames[style.frames.size / 2]}  ${style.label}",
                        s.spinner == style,
                        { repo.updateSettings { setSpinner(style) } },
                    )
                }
            }
        }

        SettingsGroup(null) {
            SettingsRow(
                "Mirror the agent's own status",
                subtitle = "Show the agent's real spinner line and tip from its terminal when available.",
                icon = Icons.Outlined.SwapHoriz,
            ) { ClanSwitch(s.mirrorAgentStatus) { v -> repo.updateSettings { setMirror(v) } } }
            SettingsRow("Show elapsed time", icon = Icons.Outlined.Timer) {
                ClanSwitch(s.showElapsed) { v -> repo.updateSettings { setShowElapsed(v) } }
            }
            SettingsRow("Show rotating tips", icon = Icons.Outlined.Lightbulb, showDivider = false) {
                ClanSwitch(s.showTips) { v -> repo.updateSettings { setShowTips(v) } }
            }
        }

        ClanTextField(
            value = verbsText,
            onValueChange = { verbsText = it; val v = parseLines(it); wrote(v); repo.updateSettings { setVerbs(v) } },
            label = "Verbs · ${parseLines(verbsText).size}",
            mono = true,
            singleLine = false,
            minLines = 5,
        )
        Text("One per line. A random one is picked for each turn.", color = c.textFaint, fontSize = 11.sp, modifier = Modifier.padding(start = 4.dp))

        if (s.showTips) {
            ClanTextField(
                value = tipsText,
                onValueChange = { tipsText = it; val v = parseLines(it); wrote(v); repo.updateSettings { setTips(v) } },
                label = "Tips · ${parseLines(tipsText).size}",
                mono = true,
                singleLine = false,
                minLines = 4,
            )
            Text("One per line.", color = c.textFaint, fontSize = 11.sp, modifier = Modifier.padding(start = 4.dp))
            SettingsGroup(null) {
                var interval by remember(s.tipIntervalSecs) { mutableFloatStateOf(s.tipIntervalSecs.toFloat()) }
                SettingsRow("Tip rotation", subtitle = "Every ${interval.toInt()} s", icon = Icons.Outlined.Timer, showDivider = false) {}
                ClanSlider(
                    value = interval,
                    onChange = { interval = it },
                    onDone = { repo.updateSettings { setTipInterval(interval.toInt()) } },
                    range = 2f..60f,
                )
            }
        }

        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End, verticalAlignment = Alignment.CenterVertically) {
            ClanButton(
                "Reset to defaults",
                kind = ButtonKind.Secondary,
                icon = Icons.Outlined.Refresh,
                onClick = {
                    repo.updateSettings { resetIndicator() }
                    verbsText = AppSettings.DEFAULT_VERBS.joinToString("\n")
                    tipsText = AppSettings.DEFAULT_TIPS.joinToString("\n")
                },
            )
        }
    }
}
