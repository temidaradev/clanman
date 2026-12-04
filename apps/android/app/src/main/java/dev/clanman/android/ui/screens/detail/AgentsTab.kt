package dev.clanman.android.ui.screens.detail

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Hub
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Text
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.clanman.android.data.model.SubagentInfo
import dev.clanman.android.ui.components.Badge
import dev.clanman.android.ui.components.BadgeTone
import dev.clanman.android.ui.components.Dot
import dev.clanman.android.ui.components.EmptyState
import dev.clanman.android.ui.components.SectionLabel
import dev.clanman.android.ui.components.relativeAgo
import dev.clanman.android.ui.theme.Clan
import dev.clanman.android.ui.theme.ClanType

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun AgentsTab(vm: SessionDetailViewModel, onOpen: (agentId: String, title: String) -> Unit) {
    val c = Clan.colors
    val agents by vm.subagents.collectAsState()
    val error by vm.subagentsError.collectAsState()
    var refreshing by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    PullToRefreshBox(
        isRefreshing = refreshing,
        onRefresh = {
            scope.launch {
                refreshing = true
                vm.loadSubagents()
                delay(350)
                refreshing = false
            }
        },
        modifier = Modifier.fillMaxSize(),
    ) {
        val list = agents
        LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(horizontal = 8.dp, vertical = 8.dp)) {
            when {
                list == null && error != null -> item("err") { EmptyState(Icons.Outlined.Hub, "Couldn't load subagents", error ?: "") }
                list == null -> item("loading") {
                    Box(Modifier.fillMaxWidth().padding(40.dp), contentAlignment = Alignment.Center) {
                        CircularProgressIndicator(color = c.accent, strokeWidth = 2.dp, modifier = Modifier.size(22.dp))
                    }
                }
                list.isEmpty() -> item("empty") {
                    EmptyState(
                        Icons.Outlined.Hub,
                        "No subagents",
                        "Agents spawned by this session (Claude Code's Task tool) show up here.",
                    )
                }
                else -> {
                    agentSection("running", "Running", list.filter { it.isRunning }, onOpen)
                    agentSection("done", "Done", list.filterNot { it.isRunning }, onOpen)
                }
            }
        }
    }
}

private fun LazyListScope.agentSection(
    key: String,
    title: String,
    list: List<SubagentInfo>,
    onOpen: (String, String) -> Unit,
) {
    if (list.isEmpty()) return
    item("h-$key") { SectionLabel(title, Modifier.padding(start = 8.dp, top = 12.dp, bottom = 6.dp)) }
    itemsIndexed(list, key = { i, _ -> "$key-$i" }) { _, a -> AgentRow(a) { onOpen(a.id, a.description.ifBlank { a.agentType }) } }
}

@Composable
private fun AgentRow(a: SubagentInfo, onClick: () -> Unit) {
    val c = Clan.colors
    Column(Modifier.fillMaxWidth().clickable(onClick = onClick).padding(horizontal = 8.dp, vertical = 10.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Dot(if (a.isRunning) c.green else c.textFaint)
            Spacer(Modifier.width(8.dp))
            Badge(a.agentType.ifBlank { "agent" }, tone = BadgeTone.Cyan)
            Spacer(Modifier.width(8.dp))
            Text(
                a.description.ifBlank { a.id },
                color = c.text,
                fontSize = 14.sp,
                fontWeight = FontWeight.Medium,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
        }
        val meta = listOfNotNull(
            "${a.toolCalls} tools",
            relativeAgo(a.updatedAt ?: a.startedAt).ifBlank { null },
            a.model,
        ).joinToString(" · ")
        Text(meta, color = c.textFaint, style = ClanType.monoStyle(11), modifier = Modifier.padding(start = 14.dp, top = 3.dp))
        a.lastText?.takeIf { it.isNotBlank() }?.let {
            Text(
                it,
                color = c.textMuted,
                fontSize = 13.sp,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.padding(start = 14.dp, top = 4.dp),
            )
        }
    }
}
