package dev.clanman.android.ui.screens.detail

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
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
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.outlined.CheckCircleOutline
import androidx.compose.material.icons.outlined.Refresh
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.clanman.android.data.model.GitFileChange
import dev.clanman.android.ui.components.ClanIconButton
import dev.clanman.android.ui.components.EmptyState
import dev.clanman.android.ui.theme.Clan
import dev.clanman.android.ui.theme.ClanColors
import dev.clanman.android.ui.theme.ClanType

@OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
@Composable
fun ChangesTab(vm: SessionDetailViewModel) {
    val c = Clan.colors
    val diff by vm.diff.collectAsState()
    val error by vm.diffError.collectAsState()
    val loading by vm.diffLoading.collectAsState()
    val patch by vm.patch.collectAsState()

    patch?.let { p ->
        BackHandler { vm.openPatch(null) }
        PatchView(p.path, p.patch, onBack = { vm.openPatch(null) })
        return
    }

    PullToRefreshBox(isRefreshing = loading, onRefresh = vm::loadDiff, modifier = Modifier.fillMaxSize()) {
        val d = diff
        LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(vertical = 8.dp)) {
            when {
                d == null && error != null -> item("err") {
                    EmptyState(Icons.Outlined.Refresh, "Couldn't load changes", error ?: "")
                }
                d == null -> item("loading") {
                    Box(Modifier.fillMaxWidth().padding(40.dp), contentAlignment = Alignment.Center) {
                        CircularProgressIndicator(color = c.accent, strokeWidth = 2.dp, modifier = Modifier.size(22.dp))
                    }
                }
                !d.isGitRepo -> item("nogit") {
                    EmptyState(Icons.Outlined.CheckCircleOutline, "Not a git repository", "This workspace isn't tracked by git.")
                }
                d.files.isEmpty() -> item("clean") {
                    EmptyState(Icons.Outlined.CheckCircleOutline, "Working tree clean", "No uncommitted changes on ${d.branch ?: "this branch"}.")
                }
                else -> {
                    item("summary") {
                        val ins = d.files.sumOf { it.insertions }
                        val del = d.files.sumOf { it.deletions }
                        Row(Modifier.padding(horizontal = 16.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                            Text("${d.files.size} files", color = c.textMuted, fontSize = 13.sp, fontWeight = FontWeight.Medium)
                            Spacer(Modifier.width(8.dp))
                            Text("+$ins", color = c.green.copy(alpha = 0.85f), style = ClanType.monoStyle(12))
                            Spacer(Modifier.width(6.dp))
                            Text("−$del", color = c.red.copy(alpha = 0.85f), style = ClanType.monoStyle(12))
                            Spacer(Modifier.weight(1f))
                            val branchInfo = listOfNotNull(
                                d.branch,
                                d.ahead.takeIf { it > 0 }?.let { "↑$it" },
                                d.behind.takeIf { it > 0 }?.let { "↓$it" },
                            ).joinToString(" ")
                            Text(branchInfo, color = c.textFaint, style = ClanType.monoStyle(11), maxLines = 1)
                        }
                    }
                    itemsIndexed(d.files, key = { i, _ -> "file-$i" }) { _, f -> FileRow(f) { vm.openPatch(f.path) } }
                }
            }
        }
    }
}

private fun statusColor(status: String, c: ClanColors) = when (status.trim().take(1).uppercase()) {
    "A", "?" -> c.green
    "D" -> c.red
    "R", "C" -> c.cyan
    "M" -> c.yellow
    else -> c.textMuted
}

@Composable
private fun FileRow(f: GitFileChange, onClick: () -> Unit) {
    val c = Clan.colors
    val letter = if (f.untracked) "?" else f.status.trim().take(1).ifEmpty { "M" }
    Row(
        Modifier.fillMaxWidth().clickable(onClick = onClick).padding(horizontal = 16.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            letter,
            color = statusColor(letter, c),
            style = ClanType.monoStyle(12).copy(fontWeight = FontWeight.SemiBold),
            modifier = Modifier.widthIn(min = 16.dp),
        )
        Spacer(Modifier.width(8.dp))
        Column(Modifier.weight(1f)) {
            Text(f.path.substringAfterLast('/'), color = c.text, fontSize = 14.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            val dir = f.path.substringBeforeLast('/', "")
            if (dir.isNotEmpty()) {
                Text(dir, color = c.textFaint, style = ClanType.monoStyle(11), maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        Spacer(Modifier.width(8.dp))
        if (f.insertions > 0) Text("+${f.insertions}", color = c.green.copy(alpha = 0.85f), style = ClanType.monoStyle(11))
        Spacer(Modifier.width(6.dp))
        if (f.deletions > 0) Text("−${f.deletions}", color = c.red.copy(alpha = 0.85f), style = ClanType.monoStyle(11))
    }
}

@Composable
private fun PatchView(path: String, patch: String, onBack: () -> Unit) {
    val c = Clan.colors
    val lines = remember(patch) { patch.split('\n') }
    Column(Modifier.fillMaxSize()) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            ClanIconButton(Icons.AutoMirrored.Outlined.ArrowBack, "Back to files", onBack)
            Text(path, color = c.text, style = ClanType.monoStyle(12), maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        Box(Modifier.fillMaxWidth().height(1.dp).background(c.hairline))
        if (patch.isEmpty()) {
            Box(Modifier.fillMaxWidth().padding(40.dp), contentAlignment = Alignment.Center) {
                CircularProgressIndicator(color = c.accent, strokeWidth = 2.dp, modifier = Modifier.size(22.dp))
            }
            return
        }
        LazyColumn(Modifier.fillMaxSize().background(c.panel), contentPadding = PaddingValues(vertical = 6.dp)) {
            itemsIndexed(lines, key = { i, _ -> i }) { _, line ->
                val (bg, fg) = when {
                    line.startsWith("+++") || line.startsWith("---") -> c.panel to c.textFaint
                    line.startsWith("+") -> c.greenSoft to c.text
                    line.startsWith("-") -> c.redSoft to c.text
                    line.startsWith("@@") -> c.cyanSoft to c.cyan
                    line.startsWith("diff ") || line.startsWith("index ") -> c.panel to c.textFaint
                    else -> c.panel to c.textMuted
                }
                Text(
                    line.ifEmpty { " " },
                    color = fg,
                    style = ClanType.monoStyle(11).copy(lineHeight = 15.sp),
                    modifier = Modifier.fillMaxWidth().background(bg).padding(horizontal = 10.dp, vertical = 1.dp),
                )
            }
        }
    }
}
