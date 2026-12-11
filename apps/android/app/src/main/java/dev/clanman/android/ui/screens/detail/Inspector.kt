package dev.clanman.android.ui.screens.detail

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.clanman.android.ui.screens.usage.UsageScreen
import dev.clanman.android.ui.theme.Clan

/** Tablet inspector (right column): Changes / Agents / Usage for the open session. */
@Composable
fun Inspector(
    vm: SessionDetailViewModel,
    onOpenSubagent: (agentId: String, title: String) -> Unit,
    width: Dp = 360.dp,
) {
    val c = Clan.colors
    val tab by vm.inspector.collectAsState()
    val diff by vm.diff.collectAsState()
    val subagents by vm.subagents.collectAsState()
    val outputs by vm.outputs.collectAsState()
    val diffCount = if (diff?.isGitRepo == true) diff?.files?.size ?: 0 else 0
    val runningAgents = subagents?.count { it.status == "running" } ?: 0
    Row(Modifier.width(width).fillMaxHeight()) {
        Box(Modifier.width(1.dp).fillMaxHeight().background(c.hairline))
        Column(Modifier.fillMaxHeight().fillMaxWidth().background(c.panel).statusBarsPadding().navigationBarsPadding()) {
            SegmentedTabs(
                items = InspectorTab.entries,
                selected = tab,
                onSelect = vm::selectInspector,
                modifier = Modifier.padding(horizontal = 12.dp, vertical = 8.dp),
                label = { t ->
                    when (t) {
                        InspectorTab.Changes -> if (diffCount > 0) "${t.label}·$diffCount" else t.label
                        InspectorTab.Agents -> if (runningAgents > 0) "${t.label}·$runningAgents" else t.label
                        InspectorTab.Files -> filesLabel(t.label, outputs)
                        InspectorTab.Usage -> t.label
                    }
                },
            )
            Box(Modifier.fillMaxWidth().height(1.dp).background(c.hairline))
            Box(Modifier.weight(1f).fillMaxWidth()) {
                when (tab) {
                    InspectorTab.Changes -> ChangesTab(vm)
                    InspectorTab.Files -> FilesTab(vm)
                    InspectorTab.Agents -> AgentsTab(vm, onOpenSubagent)
                    InspectorTab.Usage -> UsageScreen(vm.repo, embedded = true)
                }
            }
        }
    }
}
