package dev.clanman.android.ui.screens.detail

import android.content.ClipData
import android.content.ClipboardManager
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.border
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
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.automirrored.outlined.Comment
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.Check
import androidx.compose.material.icons.outlined.CheckCircleOutline
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.ContentCopy
import androidx.compose.material.icons.outlined.DeleteOutline
import androidx.compose.material.icons.outlined.KeyboardArrowDown
import androidx.compose.material.icons.outlined.KeyboardArrowUp
import androidx.compose.material.icons.outlined.Refresh
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material.icons.outlined.Visibility
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.clanman.android.data.model.GitFileChange
import dev.clanman.android.data.model.PatchComment
import dev.clanman.android.ui.components.Badge
import dev.clanman.android.ui.components.BadgeTone
import dev.clanman.android.ui.components.ButtonKind
import dev.clanman.android.ui.components.ClanButton
import dev.clanman.android.ui.components.ClanIconButton
import dev.clanman.android.ui.components.ClanTextField
import dev.clanman.android.ui.components.EmptyState
import dev.clanman.android.ui.components.SectionLabel
import dev.clanman.android.ui.theme.Clan
import dev.clanman.android.ui.theme.ClanColors
import dev.clanman.android.ui.theme.ClanRadius
import dev.clanman.android.ui.theme.ClanType

internal data class AnnotatedDiffLine(val lineNumber: Int?, val text: String)

private val HunkHeaderRegex = Regex("""^@@ -\d+(?:,\d+)? \+(\d+)(?:,\d+)? @@""")

internal fun annotateDiffLines(patch: String): List<AnnotatedDiffLine> {
    if (patch.isEmpty()) return emptyList()
    var newLine: Int? = null
    return patch.split('\n').map { line ->
        val hunk = HunkHeaderRegex.find(line)
        when {
            hunk != null -> {
                newLine = hunk.groupValues[1].toIntOrNull()
                AnnotatedDiffLine(null, line)
            }
            line.startsWith("+++") || line.startsWith("---") || line.startsWith("diff ") ||
                line.startsWith("index ") || line.startsWith("\\") -> AnnotatedDiffLine(null, line)
            line.startsWith("+") -> {
                val n = newLine
                if (n != null) newLine = n + 1
                AnnotatedDiffLine(n, line)
            }
            line.startsWith("-") -> AnnotatedDiffLine(null, line)
            else -> {
                val n = newLine
                if (n != null) newLine = n + 1
                AnnotatedDiffLine(n, line)
            }
        }
    }
}

@OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
@Composable
fun ChangesTab(vm: SessionDetailViewModel) {
    val c = Clan.colors
    val diff by vm.diff.collectAsState()
    val error by vm.diffError.collectAsState()
    val loading by vm.diffLoading.collectAsState()
    val patch by vm.patch.collectAsState()
    val gitBusy by vm.gitBusy.collectAsState()
    val patchComments by vm.patchComments.collectAsState()
    val viewedFiles by vm.viewedDiffFiles.collectAsState()
    val context = LocalContext.current
    var commitMsg by remember { mutableStateOf("") }
    var fileFilter by remember { mutableStateOf("") }
    var discardTarget by remember { mutableStateOf<String?>(null) }

    val allFiles = diff?.files.orEmpty()
    val q = fileFilter.trim().lowercase()
    val filteredFiles = remember(allFiles, q) {
        if (q.isEmpty()) allFiles else allFiles.filter { it.path.lowercase().contains(q) }
    }

    patch?.let { p ->
        BackHandler { vm.openPatch(null) }
        val fileMeta = allFiles.firstOrNull { it.path == p.path }
        val viewed = fileMeta != null && viewedFiles[p.path] == (fileMeta.insertions to fileMeta.deletions)
        val navList = filteredFiles.ifEmpty { allFiles }
        val pos = navList.indexOfFirst { it.path == p.path }
        val prevPath = if (navList.size > 1 && pos >= 0) navList[(pos - 1 + navList.size) % navList.size].path else null
        val nextPath = if (navList.size > 1 && pos >= 0) navList[(pos + 1) % navList.size].path else null
        PatchView(
            path = p.path,
            patch = p.patch,
            viewed = viewed,
            comments = patchComments.filter { it.file == p.path },
            onBack = { vm.openPatch(null) },
            onPrevFile = prevPath?.let { prev -> { vm.openPatch(prev) } },
            onNextFile = nextPath?.let { next -> { vm.openPatch(next) } },
            onToggleViewed = {
                if (fileMeta != null) vm.toggleDiffFileViewed(p.path, fileMeta.insertions, fileMeta.deletions)
            },
            onCopy = {
                val cm = context.getSystemService(ClipboardManager::class.java)
                cm?.setPrimaryClip(ClipData.newPlainText("Patch", p.patch))
                vm.repo.post("Patch copied")
            },
            onAddComment = { line, snippet, text ->
                vm.addPatchComment(p.path, line, snippet, text)
                vm.repo.post("Added review comment for ${p.path.substringAfterLast('/')}:$line")
            },
            onRemoveComment = vm::removePatchComment,
        )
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
                    val stagedCount = d.files.count { it.staged }
                    val viewedCount = d.files.count { viewedFiles[it.path] == (it.insertions to it.deletions) }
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
                    item("stage-actions") {
                        Row(
                            Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 4.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Text(
                                if (viewedCount > 0) "$stagedCount staged · $viewedCount/${d.files.size} viewed"
                                else "$stagedCount/${d.files.size} staged",
                                color = if (stagedCount > 0) c.green else c.textFaint,
                                fontSize = 12.sp,
                                fontWeight = FontWeight.Medium,
                            )
                            if (gitBusy) {
                                CircularProgressIndicator(color = c.accent, strokeWidth = 2.dp, modifier = Modifier.size(14.dp))
                            }
                            Spacer(Modifier.weight(1f))
                            if (stagedCount > 0) {
                                ClanButton("Unstage all", { vm.gitUnstage() }, kind = ButtonKind.Ghost, enabled = !gitBusy, height = 30.dp)
                            }
                            if (stagedCount < d.files.size) {
                                ClanButton("Stage all", { vm.gitStage() }, kind = ButtonKind.Secondary, enabled = !gitBusy, height = 30.dp)
                            }
                        }
                    }
                    if (stagedCount > 0) {
                        item("commit-bar") {
                            Row(
                                Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                            ) {
                                ClanTextField(
                                    value = commitMsg,
                                    onValueChange = { commitMsg = it },
                                    placeholder = "Commit message…",
                                    modifier = Modifier.weight(1f),
                                )
                                ClanButton(
                                    "Commit",
                                    { vm.gitCommit(commitMsg) { commitMsg = "" } },
                                    kind = ButtonKind.Primary,
                                    enabled = !gitBusy && commitMsg.isNotBlank(),
                                    height = 42.dp,
                                )
                            }
                        }
                    }
                    if (d.files.size > 2 || fileFilter.isNotEmpty()) {
                        item("file-filter") {
                            ClanTextField(
                                value = fileFilter,
                                onValueChange = { fileFilter = it },
                                placeholder = "Filter changed files…",
                                leading = { Icon(Icons.Outlined.Search, null, tint = c.textFaint, modifier = Modifier.size(16.dp)) },
                                trailing = if (fileFilter.isNotEmpty()) {
                                    {
                                        Box(
                                            Modifier.size(22.dp).clip(CircleShape).clickable { fileFilter = "" },
                                            contentAlignment = Alignment.Center,
                                        ) { Icon(Icons.Outlined.Close, "Clear filter", tint = c.textFaint, modifier = Modifier.size(14.dp)) }
                                    }
                                } else {
                                    null
                                },
                                modifier = Modifier.padding(horizontal = 16.dp, vertical = 6.dp),
                            )
                        }
                    }
                    if (filteredFiles.isEmpty()) {
                        item("no-filter-match") {
                            Text("No files match \"$fileFilter\".", color = c.textFaint, fontSize = 13.sp, modifier = Modifier.padding(16.dp))
                        }
                    } else {
                        val stagedList = filteredFiles.filter { it.staged }
                        val unstagedList = filteredFiles.filterNot { it.staged }
                        val splitSections = stagedList.isNotEmpty() && unstagedList.isNotEmpty()
                        if (splitSections) {
                            item("hdr-staged") {
                                SectionLabel("Staged (${stagedList.size})", Modifier.padding(start = 16.dp, end = 16.dp, top = 8.dp, bottom = 4.dp))
                            }
                            itemsIndexed(stagedList, key = { i, f -> "staged-$i-${f.path}" }) { _, f ->
                                val noteCount = patchComments.count { it.file == f.path }
                                val isViewed = viewedFiles[f.path] == (f.insertions to f.deletions)
                                FileRow(
                                    f = f,
                                    noteCount = noteCount,
                                    viewed = isViewed,
                                    busy = gitBusy,
                                    onClick = { vm.openPatch(f.path) },
                                    onToggleStage = { vm.gitUnstage(listOf(f.path)) },
                                    onToggleViewed = { vm.toggleDiffFileViewed(f.path, f.insertions, f.deletions) },
                                    onDiscard = { discardTarget = f.path },
                                )
                            }
                            item("hdr-unstaged") {
                                SectionLabel("Unstaged (${unstagedList.size})", Modifier.padding(start = 16.dp, end = 16.dp, top = 12.dp, bottom = 4.dp))
                            }
                            itemsIndexed(unstagedList, key = { i, f -> "unstaged-$i-${f.path}" }) { _, f ->
                                val noteCount = patchComments.count { it.file == f.path }
                                val isViewed = viewedFiles[f.path] == (f.insertions to f.deletions)
                                FileRow(
                                    f = f,
                                    noteCount = noteCount,
                                    viewed = isViewed,
                                    busy = gitBusy,
                                    onClick = { vm.openPatch(f.path) },
                                    onToggleStage = { vm.gitStage(listOf(f.path)) },
                                    onToggleViewed = { vm.toggleDiffFileViewed(f.path, f.insertions, f.deletions) },
                                    onDiscard = { discardTarget = f.path },
                                )
                            }
                        } else {
                            itemsIndexed(filteredFiles, key = { i, f -> "file-$i-${f.path}" }) { _, f ->
                                val noteCount = patchComments.count { it.file == f.path }
                                val isViewed = viewedFiles[f.path] == (f.insertions to f.deletions)
                                FileRow(
                                    f = f,
                                    noteCount = noteCount,
                                    viewed = isViewed,
                                    busy = gitBusy,
                                    onClick = { vm.openPatch(f.path) },
                                    onToggleStage = {
                                        if (f.staged) vm.gitUnstage(listOf(f.path)) else vm.gitStage(listOf(f.path))
                                    },
                                    onToggleViewed = { vm.toggleDiffFileViewed(f.path, f.insertions, f.deletions) },
                                    onDiscard = { discardTarget = f.path },
                                )
                            }
                        }
                    }
                }
            }
        }
    }

    discardTarget?.let { path ->
        AlertDialog(
            onDismissRequest = { discardTarget = null },
            containerColor = c.surface,
            title = { Text("Discard changes?", color = c.text) },
            text = { Text("This reverts uncommitted changes in $path. Untracked files will be removed.", color = c.textMuted) },
            confirmButton = {
                TextButton(onClick = { discardTarget = null; vm.gitDiscard(path) }) {
                    Text("Discard", color = c.red)
                }
            },
            dismissButton = {
                TextButton(onClick = { discardTarget = null }) {
                    Text("Cancel", color = c.textMuted)
                }
            },
        )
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
private fun FileRow(
    f: GitFileChange,
    noteCount: Int,
    viewed: Boolean,
    busy: Boolean,
    onClick: () -> Unit,
    onToggleStage: () -> Unit,
    onToggleViewed: () -> Unit,
    onDiscard: () -> Unit,
) {
    val c = Clan.colors
    val haptic = LocalHapticFeedback.current
    val letter = if (f.untracked) "?" else f.status.trim().take(1).ifEmpty { "M" }
    Row(
        Modifier.fillMaxWidth().clickable(onClick = onClick).padding(start = 16.dp, end = 8.dp, top = 8.dp, bottom = 8.dp),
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
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Text(
                    f.path.substringAfterLast('/'),
                    color = c.text,
                    fontSize = 14.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f, fill = false),
                )
                if (f.staged) Badge("staged", BadgeTone.Green)
                if (viewed) Badge("viewed", BadgeTone.Neutral)
                if (noteCount > 0) Badge("$noteCount", BadgeTone.Accent)
            }
            val dir = f.path.substringBeforeLast('/', "")
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                if (dir.isNotEmpty()) {
                    Text(
                        dir,
                        color = c.textFaint,
                        style = ClanType.monoStyle(11),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f, fill = false),
                    )
                }
                if (f.insertions > 0) Text("+${f.insertions}", color = c.green.copy(alpha = 0.85f), style = ClanType.monoStyle(11))
                if (f.deletions > 0) Text("−${f.deletions}", color = c.red.copy(alpha = 0.85f), style = ClanType.monoStyle(11))
            }
        }
        Spacer(Modifier.width(4.dp))
        Box(
            Modifier
                .size(34.dp)
                .clip(RoundedCornerShape(ClanRadius.control))
                .background(if (f.staged) c.greenSoft else c.elevated)
                .clickable(enabled = !busy) {
                    haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                    onToggleStage()
                },
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                if (f.staged) Icons.Outlined.Check else Icons.Outlined.Add,
                contentDescription = if (f.staged) "Unstage file" else "Stage file",
                tint = if (f.staged) c.green else c.textMuted,
                modifier = Modifier.size(16.dp),
            )
        }
        Spacer(Modifier.width(4.dp))
        Box(
            Modifier
                .size(34.dp)
                .clip(RoundedCornerShape(ClanRadius.control))
                .background(if (viewed) c.elevated else c.canvas.copy(alpha = 0f))
                .clickable(onClick = onToggleViewed),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                if (viewed) Icons.Outlined.CheckCircleOutline else Icons.Outlined.Visibility,
                contentDescription = if (viewed) "Mark unviewed" else "Mark viewed",
                tint = if (viewed) c.accent else c.textFaint,
                modifier = Modifier.size(16.dp),
            )
        }
        Spacer(Modifier.width(2.dp))
        Box(
            Modifier
                .size(34.dp)
                .clip(RoundedCornerShape(ClanRadius.control))
                .clickable(enabled = !busy, onClick = onDiscard),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                Icons.Outlined.DeleteOutline,
                contentDescription = "Discard changes",
                tint = c.red.copy(alpha = 0.8f),
                modifier = Modifier.size(17.dp),
            )
        }
    }
}

@Composable
private fun PatchView(
    path: String,
    patch: String,
    viewed: Boolean,
    comments: List<PatchComment>,
    onBack: () -> Unit,
    onPrevFile: (() -> Unit)?,
    onNextFile: (() -> Unit)?,
    onToggleViewed: () -> Unit,
    onCopy: () -> Unit,
    onAddComment: (line: Int, snippet: String, text: String) -> Unit,
    onRemoveComment: (String) -> Unit,
) {
    val c = Clan.colors
    val lines = remember(patch) { annotateDiffLines(patch) }
    val commentsByLine = remember(comments) { comments.groupBy { it.line } }
    var commentingIndex by remember(path) { mutableStateOf<Int?>(null) }
    var commentDraft by remember(path) { mutableStateOf("") }

    Column(Modifier.fillMaxSize()) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            ClanIconButton(Icons.AutoMirrored.Outlined.ArrowBack, "Back to files", onBack)
            Column(Modifier.weight(1f).padding(end = 4.dp)) {
                Text(path, color = c.text, style = ClanType.monoStyle(12), maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text("Tap a numbered line to comment", color = c.textFaint, fontSize = 11.sp, maxLines = 1)
            }
            if (onPrevFile != null && onNextFile != null) {
                ClanIconButton(Icons.Outlined.KeyboardArrowUp, "Previous file", onPrevFile)
                ClanIconButton(Icons.Outlined.KeyboardArrowDown, "Next file", onNextFile)
            }
            ClanIconButton(
                if (viewed) Icons.Outlined.CheckCircleOutline else Icons.Outlined.Visibility,
                if (viewed) "Mark unviewed" else "Mark viewed",
                onToggleViewed,
                active = viewed,
                tint = if (viewed) c.accent else c.textMuted,
            )
            if (patch.isNotEmpty()) {
                ClanIconButton(Icons.Outlined.ContentCopy, "Copy patch", onCopy)
            }
        }
        Box(Modifier.fillMaxWidth().height(1.dp).background(c.hairline))
        if (patch.isEmpty()) {
            Box(Modifier.fillMaxWidth().padding(40.dp), contentAlignment = Alignment.Center) {
                CircularProgressIndicator(color = c.accent, strokeWidth = 2.dp, modifier = Modifier.size(22.dp))
            }
            return
        }
        LazyColumn(Modifier.fillMaxSize().background(c.panel), contentPadding = PaddingValues(vertical = 6.dp)) {
            itemsIndexed(lines, key = { i, _ -> i }) { index, item ->
                val line = item.text
                val lineNo = item.lineNumber
                val (bg, fg) = when {
                    line.startsWith("+++") || line.startsWith("---") -> c.panel to c.textFaint
                    line.startsWith("+") -> c.greenSoft to c.text
                    line.startsWith("-") -> c.redSoft to c.text
                    line.startsWith("@@") -> c.cyanSoft to c.cyan
                    line.startsWith("diff ") || line.startsWith("index ") -> c.panel to c.textFaint
                    else -> c.panel to c.textMuted
                }
                val isCommenting = commentingIndex == index && lineNo != null
                Row(
                    Modifier
                        .fillMaxWidth()
                        .background(if (isCommenting) c.accentSoft else bg)
                        .then(
                            if (lineNo != null) {
                                Modifier.clickable {
                                    if (commentingIndex == index) {
                                        commentingIndex = null
                                        commentDraft = ""
                                    } else {
                                        commentingIndex = index
                                        commentDraft = ""
                                    }
                                }
                            } else {
                                Modifier
                            },
                        )
                        .padding(vertical = 1.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        lineNo?.toString() ?: "",
                        color = c.textFaint.copy(alpha = 0.7f),
                        style = ClanType.monoStyle(10).copy(lineHeight = 15.sp),
                        textAlign = TextAlign.End,
                        modifier = Modifier.width(38.dp).padding(end = 8.dp),
                    )
                    Text(
                        line.ifEmpty { " " },
                        color = fg,
                        style = ClanType.monoStyle(11).copy(lineHeight = 15.sp),
                        modifier = Modifier
                            .weight(1f)
                            .padding(end = 10.dp),
                    )
                }

                if (lineNo != null) {
                    commentsByLine[lineNo].orEmpty().forEach { pc ->
                        val noteShape = RoundedCornerShape(ClanRadius.panelBox)
                        Row(
                            Modifier
                                .fillMaxWidth()
                                .padding(horizontal = 12.dp, vertical = 4.dp)
                                .clip(noteShape)
                                .background(c.surface)
                                .border(1.dp, c.accentLine, noteShape)
                                .padding(horizontal = 10.dp, vertical = 8.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Icon(Icons.AutoMirrored.Outlined.Comment, null, tint = c.accent, modifier = Modifier.size(14.dp))
                            Spacer(Modifier.width(8.dp))
                            Text(pc.text, color = c.text, fontSize = 13.sp, modifier = Modifier.weight(1f))
                            Box(
                                Modifier
                                    .size(24.dp)
                                    .clip(CircleShape)
                                    .clickable { onRemoveComment(pc.id) },
                                contentAlignment = Alignment.Center,
                            ) {
                                Icon(Icons.Outlined.Close, "Remove comment", tint = c.textFaint, modifier = Modifier.size(14.dp))
                            }
                        }
                    }
                }

                if (commentingIndex == index && lineNo != null) {
                    val editorShape = RoundedCornerShape(ClanRadius.panelBox)
                    Column(
                        Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 12.dp, vertical = 6.dp)
                            .clip(editorShape)
                            .background(c.surface)
                            .border(1.dp, c.accent, editorShape)
                            .padding(10.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Text("Comment on line $lineNo", color = c.accent, style = ClanType.label)
                        ClanTextField(
                            value = commentDraft,
                            onValueChange = { commentDraft = it },
                            placeholder = "Write feedback to include in your next prompt…",
                            singleLine = false,
                            minLines = 2,
                        )
                        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End)) {
                            ClanButton(
                                "Cancel",
                                { commentingIndex = null; commentDraft = "" },
                                kind = ButtonKind.Ghost,
                                height = 32.dp,
                            )
                            ClanButton(
                                "Add comment",
                                {
                                    onAddComment(lineNo, line.removePrefix("+").removePrefix(" "), commentDraft)
                                    commentingIndex = null
                                    commentDraft = ""
                                },
                                kind = ButtonKind.Primary,
                                enabled = commentDraft.isNotBlank(),
                                height = 32.dp,
                            )
                        }
                    }
                }
            }
        }
    }
}
