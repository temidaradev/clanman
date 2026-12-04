package dev.clanman.android.ui.screens.usage

import androidx.compose.animation.animateContentSize
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ChevronRight
import androidx.compose.material.icons.outlined.DataUsage
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import dev.clanman.android.data.model.ProviderUsage
import dev.clanman.android.data.model.UsageLimitWindow
import dev.clanman.android.data.model.UsageOverview
import dev.clanman.android.data.repo.ClanmanRepository
import dev.clanman.android.ui.components.Badge
import dev.clanman.android.ui.components.BadgeTone
import dev.clanman.android.ui.components.ClanCard
import dev.clanman.android.ui.components.EmptyState
import dev.clanman.android.ui.components.SectionLabel
import dev.clanman.android.ui.components.formatCost
import dev.clanman.android.ui.components.formatTokens
import dev.clanman.android.ui.components.harnessIcon
import dev.clanman.android.ui.components.relativeAgo
import dev.clanman.android.ui.theme.Clan
import dev.clanman.android.ui.theme.ClanType
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.runtime.mutableIntStateOf
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun UsageScreen(repo: ClanmanRepository, embedded: Boolean = false) {
    val c = Clan.colors
    val host by repo.currentHost.collectAsState()
    var usage by remember { mutableStateOf<UsageOverview?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var refreshing by remember { mutableStateOf(false) }
    var showInactive by rememberSaveable { mutableStateOf(false) }
    var ageTick by remember { mutableIntStateOf(0) }
    val scope = rememberCoroutineScope()

    suspend fun load(refresh: Boolean) {
        val api = repo.api() ?: return
        runCatching { api.usage(refresh) }
            .onSuccess { usage = it; error = null }
            .onFailure { error = it.message }
    }
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(host?.id, lifecycle) {
        usage = null
        error = null
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            load(true)
            while (true) {
                delay(30_000)
                load(false)
            }
        }
    }
    LaunchedEffect(usage?.generatedAt) {
        while (usage?.generatedAt != null) {
            delay(5_000)
            ageTick++
        }
    }

    Column(Modifier.fillMaxSize().background(if (embedded) c.panel else c.canvas)) {
        if (!embedded) {
            Row(Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 14.dp), verticalAlignment = Alignment.CenterVertically) {
                Text("Usage", style = ClanType.pageTitle, color = c.text)
                Spacer(Modifier.weight(1f))
                host?.let { Text(it.name, color = c.textFaint, fontSize = 12.sp) }
            }
        }
        PullToRefreshBox(
            isRefreshing = refreshing,
            onRefresh = {
                scope.launch {
                    refreshing = true
                    load(true)
                    refreshing = false
                }
            },
            modifier = Modifier.fillMaxSize(),
        ) {
            val u = usage
            LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(horizontal = 16.dp, vertical = 4.dp)) {
                when {
                    u == null && error != null -> item("err") { EmptyState(Icons.Outlined.DataUsage, "Couldn't load usage", error ?: "") }
                    u == null -> item("loading") {
                        Box(Modifier.fillMaxWidth().padding(40.dp), contentAlignment = Alignment.Center) {
                            CircularProgressIndicator(color = c.accent, strokeWidth = 2.dp, modifier = Modifier.size(22.dp))
                        }
                    }
                    else -> {
                        val active = u.providers.filter { it.hasActivity }
                        val inactive = u.providers.filterNot { it.hasActivity }
                        item("providers-h") { SectionLabel("Limits & activity", Modifier.padding(start = 4.dp, top = 6.dp, bottom = 8.dp)) }
                        itemsIndexed(active, key = { i, _ -> "p-$i" }) { _, p -> ProviderRow(p) }
                        item("totals") {
                            Spacer(Modifier.height(14.dp))
                            Totals(u)
                        }
                        if (inactive.isNotEmpty()) {
                            item("inactive-h") {
                                Row(
                                    Modifier
                                        .fillMaxWidth()
                                        .clip(RoundedCornerShape(7.dp))
                                        .clickable { showInactive = !showInactive }
                                        .padding(horizontal = 4.dp, vertical = 12.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                ) {
                                    Text("No activity", color = c.textFaint, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
                                    Icon(
                                        Icons.Outlined.ChevronRight,
                                        null,
                                        tint = c.textFaint,
                                        modifier = Modifier.size(14.dp).rotate(if (showInactive) 90f else 0f),
                                    )
                                    Spacer(Modifier.weight(1f))
                                    Text("${inactive.size}", color = c.textFaint, fontSize = 11.sp)
                                }
                            }
                            if (showInactive) itemsIndexed(inactive, key = { i, _ -> "i-$i" }) { _, p -> ProviderRow(p) }
                        }
                        u.generatedAt?.let { t ->
                            item("generated") {
                                val ago = remember(t, ageTick) { relativeAgo(t).ifBlank { "just now" } }
                                Text(
                                    "Updated $ago · pull to refresh",
                                    color = c.textFaint,
                                    fontSize = 11.sp,
                                    modifier = Modifier.padding(start = 4.dp, top = 16.dp, bottom = 24.dp),
                                )
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun Totals(u: UsageOverview) {
    val c = Clan.colors
    val totalTurns = u.providers.filter { it.provider != "cliproxy" }.sumOf { it.turnsCount }
    ClanCard {
        Row(horizontalArrangement = Arrangement.SpaceBetween, modifier = Modifier.fillMaxWidth()) {
            Stat("Input", formatTokens(u.totalInputTokens))
            Stat("Output", formatTokens(u.totalOutputTokens))
            Stat("Turns", formatTokens(totalTurns), highlight = true)
        }
        Spacer(Modifier.height(4.dp))
        Text("Last 24h · ${u.providers.count { it.hasActivity }} active providers", color = c.textFaint, fontSize = 11.sp)
    }
}

@Composable
private fun Stat(label: String, value: String, highlight: Boolean = false) {
    val c = Clan.colors
    Column {
        Text(label, color = c.textFaint, fontSize = 11.sp, fontWeight = FontWeight.Medium)
        Text(value, color = if (highlight) c.text else c.textMuted, fontSize = 20.sp, fontWeight = FontWeight.SemiBold)
    }
}

private fun providerHarness(provider: String): String? = when {
    provider.contains("claude", true) || provider.contains("anthropic", true) -> "claude"
    provider.contains("codex", true) || provider.contains("openai", true) -> "codex"
    provider.contains("agy", true) || provider.contains("gemini", true) || provider.contains("antigravity", true) -> "agy"
    else -> provider
}

@Composable
private fun ProviderRow(p: ProviderUsage) {
    val c = Clan.colors
    var expanded by rememberSaveable(p.provider) { mutableStateOf(false) }
    val chevronAngle by animateFloatAsState(if (expanded) 90f else 0f, label = "providerChevron")
    Column(
        Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(7.dp))
            .clickable { expanded = !expanded }
            .animateContentSize()
            .padding(horizontal = 4.dp, vertical = 10.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Icon(harnessIcon(providerHarness(p.provider)), null, tint = c.textMuted, modifier = Modifier.size(16.dp))
            Spacer(Modifier.width(10.dp))
            Text(p.label.ifBlank { p.provider }, color = c.text, fontSize = 14.sp)
            p.plan?.takeIf { it.isNotBlank() }?.let { plan ->
                Spacer(Modifier.width(6.dp))
                Badge(plan, BadgeTone.Neutral)
            }
            Spacer(Modifier.weight(1f))
            val pct = p.usedPercent
            val totalToks = p.inputTokens + p.outputTokens
            if (p.limits.isNotEmpty()) {
                val left = (100.0 - (pct ?: p.limits.first().usedPercent)).coerceIn(0.0, 100.0).toInt()
                Text("$left% left", color = c.textMuted, style = ClanType.monoStyle(12))
            } else if (pct != null) {
                ProgressBar(pct, Modifier.width(80.dp))
                Spacer(Modifier.width(8.dp))
                Text("${(100.0 - pct).coerceIn(0.0, 100.0).toInt()}% left", color = c.textMuted, style = ClanType.monoStyle(12))
            } else {
                val summary = when {
                    totalToks > 0 -> formatTokens(totalToks)
                    p.sessionsCount > 0 -> "${p.sessionsCount} session" + if (p.sessionsCount == 1L) "" else "s"
                    else -> "—"
                }
                Text(
                    summary,
                    color = c.textMuted,
                    style = ClanType.monoStyle(12),
                )
            }
            Icon(
                Icons.Outlined.ChevronRight,
                null,
                tint = c.textFaint,
                modifier = Modifier.size(16.dp).rotate(chevronAngle),
            )
        }
        if (p.limits.isNotEmpty()) {
            Column(
                Modifier.padding(start = 26.dp, end = 4.dp, top = 8.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                p.limits.forEach { win -> LimitBarRow(win) }
            }
        }
        if (expanded) {
            Column(Modifier.padding(start = 26.dp, top = 8.dp), verticalArrangement = Arrangement.spacedBy(3.dp)) {
                Detail("Sessions", "${p.sessionsCount}")
                Detail("Turns", "${p.turnsCount}")
                Detail("Tokens", "${formatTokens(p.inputTokens)} in · ${formatTokens(p.outputTokens)} out")
                if (p.costUsd > 0 && p.plan == null) Detail("Cost", formatCost(p.costUsd))
                if (p.limits.isEmpty()) {
                    p.resetsIn?.let { Detail("Resets", it) }
                    if (p.limitNote.isNotBlank()) Text(p.limitNote, color = c.textFaint, fontSize = 12.sp)
                }
            }
        }
    }
}

@Composable
private fun LimitBarRow(w: UsageLimitWindow) {
    val c = Clan.colors
    val left = (100.0 - w.usedPercent).coerceIn(0.0, 100.0).toInt()
    Column(verticalArrangement = Arrangement.spacedBy(3.dp)) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Text(w.label, color = c.textMuted, fontSize = 12.sp, modifier = Modifier.weight(1f))
            w.resetsIn?.takeIf { it.isNotBlank() }?.let { r ->
                Text("resets in $r", color = c.textFaint, fontSize = 11.sp)
                Spacer(Modifier.width(8.dp))
            }
            Text("$left% left", color = c.text, style = ClanType.monoStyle(11))
        }
        ProgressBar(w.usedPercent, Modifier.fillMaxWidth())
    }
}

@Composable
private fun Detail(label: String, value: String) {
    val c = Clan.colors
    Row {
        Text(label, color = c.textFaint, fontSize = 12.sp, modifier = Modifier.width(72.dp))
        Text(value, color = c.textMuted, fontSize = 12.sp)
    }
}

/** 4dp progress bar; colour shifts green → yellow → red as the limit nears. */
@Composable
fun ProgressBar(percent: Double, modifier: Modifier = Modifier) {
    val c = Clan.colors
    val frac = (percent / 100.0).coerceIn(0.0, 1.0).toFloat()
    val color = when {
        percent >= 85 -> c.red
        percent >= 60 -> c.yellow
        else -> c.green
    }
    Box(modifier.height(4.dp).clip(RoundedCornerShape(50)).background(c.elevated)) {
        Box(Modifier.fillMaxWidth(frac).height(4.dp).clip(RoundedCornerShape(50)).background(color))
    }
}
