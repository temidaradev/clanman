package dev.clanman.android.ui.components

import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.CompareArrows
import androidx.compose.material.icons.outlined.Build
import androidx.compose.material.icons.outlined.ChevronRight
import androidx.compose.material.icons.outlined.ContentCopy
import androidx.compose.material.icons.outlined.ErrorOutline
import androidx.compose.material.icons.outlined.Handyman
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.snapshots.SnapshotStateMap
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.clanman.android.data.model.ChatTurn
import dev.clanman.android.data.repo.AppSettings
import dev.clanman.android.ui.theme.Clan
import dev.clanman.android.ui.theme.ClanRadius
import dev.clanman.android.ui.theme.ClanType

/** One rendered row of the transcript: a single turn, or a run of 2+ consecutive tool turns. */
sealed interface ChatItem {
    /** Index of the first underlying turn: the stable, index-based LazyColumn key. */
    val index: Int
    val role: String
    val isActivity get() = role == "tool" || role == "thinking"

    data class Turn(override val index: Int, val turn: ChatTurn) : ChatItem {
        override val role get() = turn.role
    }

    data class ToolRun(override val index: Int, val tools: List<Pair<Int, ChatTurn>>) : ChatItem {
        override val role get() = "tool"
    }

    companion object {
        fun build(turns: List<ChatTurn>): List<ChatItem> {
            val out = mutableListOf<ChatItem>()
            val run = mutableListOf<Pair<Int, ChatTurn>>()
            fun flush() {
                when (run.size) {
                    0 -> Unit
                    1 -> out += Turn(run[0].first, run[0].second)
                    else -> out += ToolRun(run[0].first, run.toList())
                }
                run.clear()
            }
            turns.forEachIndexed { i, t ->
                if (t.role == "tool") {
                    run += i to t
                } else {
                    flush()
                    out += Turn(i, t)
                }
            }
            flush()
            return out
        }
    }
}

/** Expanded state for thinking lines, tool rows and tool runs, keyed by turn index. */
class TranscriptExpansion(
    val thinking: SnapshotStateMap<Int, Boolean> = mutableStateMapOf(),
    val tools: SnapshotStateMap<Int, Boolean> = mutableStateMapOf(),
    val runs: SnapshotStateMap<Int, Boolean> = mutableStateMapOf(),
)

@Composable
fun rememberTranscriptExpansion() = remember { TranscriptExpansion() }

/**
 * The transcript list shared by session chat and read-only subagent transcripts.
 * Keys are index-based (`turn-<firstTurnIndex>`), never content-based.
 */
@Composable
fun ChatTranscript(
    turns: List<ChatTurn>,
    listState: LazyListState,
    settings: AppSettings,
    modifier: Modifier = Modifier,
    isWorking: Boolean = false,
    workingSince: Long = 0L,
    workingSeed: Int = 0,
    activity: String? = null,
    tip: String? = null,
    pending: List<String> = emptyList(),
    contentPadding: PaddingValues = PaddingValues(),
    expansion: TranscriptExpansion = rememberTranscriptExpansion(),
    matchedTurns: Set<Int> = emptySet(),
    activeMatchTurn: Int? = null,
    onCopy: ((String) -> Unit)? = null,
    empty: @Composable () -> Unit = {},
) {
    val c = Clan.colors
    val items = remember(turns) { ChatItem.build(turns) }
    LazyColumn(
        state = listState,
        modifier = modifier.fillMaxWidth(),
        contentPadding = contentPadding,
    ) {
        if (items.isEmpty() && pending.isEmpty() && !isWorking) {
            item(key = "empty") { empty() }
        }
        itemsIndexed(items, key = { _, item -> "turn-${item.index}" }) { position, item ->
            val previous = items.getOrNull(position - 1)
            val gap = when {
                position == 0 -> 0.dp
                item.isActivity && previous?.isActivity == true -> 4.dp
                else -> 18.dp
            }
            val itemIndices = when (item) {
                is ChatItem.Turn -> listOf(item.index)
                is ChatItem.ToolRun -> item.tools.map { it.first }
            }
            val isMatch = matchedTurns.isNotEmpty() && itemIndices.any { it in matchedTurns }
            val isActive = activeMatchTurn != null && activeMatchTurn in itemIndices
            val highlightShape = RoundedCornerShape(ClanRadius.panelBox)
            Column(
                Modifier
                    .padding(top = gap)
                    .then(
                        if (isMatch) {
                            Modifier
                                .fillMaxWidth()
                                .clip(highlightShape)
                                .background(c.accentSoft)
                                .border(1.dp, if (isActive) c.accent else c.accentLine, highlightShape)
                                .padding(horizontal = 8.dp, vertical = 6.dp)
                        } else {
                            Modifier
                        },
                    ),
            ) {
                ChatItemView(item, expansion, onCopy = onCopy)
            }
        }
        itemsIndexed(pending, key = { i, _ -> "pending-$i" }) { _, text ->
            Box(Modifier.padding(top = 18.dp)) { UserBubble(text, pending = true) }
        }
        if (isWorking) {
            item(key = "working") {
                WorkingIndicator(
                    startedAtMillis = workingSince,
                    seed = workingSeed,
                    settings = settings,
                    activity = activity,
                    agentTip = tip,
                    modifier = Modifier.padding(top = 18.dp, bottom = 4.dp),
                )
            }
        }
    }
}

@Composable
fun ChatItemView(
    item: ChatItem,
    expansion: TranscriptExpansion,
    onCopy: ((String) -> Unit)? = null,
) {
    when (item) {
        is ChatItem.ToolRun -> ToolRunView(
            tools = item.tools,
            expanded = expansion.runs[item.index] == true,
            toolExpanded = { expansion.tools[it] == true },
            onToggle = { expansion.runs[item.index] = expansion.runs[item.index] != true },
            onToggleTool = { expansion.tools[it] = expansion.tools[it] != true },
        )
        is ChatItem.Turn -> {
            val t = item.turn
            when (t.role) {
                "user" -> UserBubble(t.content, onCopy = onCopy)
                "thinking" -> ThinkingBlock(t.content, expansion.thinking[item.index] == true) {
                    expansion.thinking[item.index] = expansion.thinking[item.index] != true
                }
                "tool" -> ToolRow(t.title ?: "Tool", t.content, expansion.tools[item.index] == true) {
                    expansion.tools[item.index] = expansion.tools[item.index] != true
                }
                "status" -> StatusCaption(t)
                else -> AssistantTurn(t.content, onCopy = onCopy)
            }
        }
    }
}

@Composable
private fun AssistantTurn(content: String, onCopy: ((String) -> Unit)? = null) {
    val c = Clan.colors
    val haptic = LocalHapticFeedback.current
    Column(Modifier.fillMaxWidth()) {
        MarkdownText(content)
        if (onCopy != null && content.isNotBlank()) {
            Row(
                Modifier
                    .padding(top = 4.dp)
                    .clip(RoundedCornerShape(ClanRadius.control))
                    .clickable {
                        haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                        onCopy(content)
                    }
                    .padding(horizontal = 6.dp, vertical = 3.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(Icons.Outlined.ContentCopy, "Copy response", tint = c.textFaint, modifier = Modifier.size(13.dp))
                Spacer(Modifier.width(4.dp))
                Text("Copy", color = c.textFaint, fontSize = 11.sp)
            }
        }
    }
}

/**
 * Right-aligned bubble, max ~80% width, elevated bg, radius 18. An `Attached:` suffix
 * (added by the daemon) is shown as file chips under the bubble instead of raw paths.
 */
@Composable
fun UserBubble(content: String, pending: Boolean = false, onCopy: ((String) -> Unit)? = null) {
    val c = Clan.colors
    val haptic = LocalHapticFeedback.current
    val (text, files) = remember(content) { AttachmentText.split(content) }
    Column(Modifier.fillMaxWidth()) {
        if (text.isNotBlank() || files.isEmpty()) {
            Row(
                Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.End,
                verticalAlignment = Alignment.Bottom,
            ) {
                if (onCopy != null && !pending && text.isNotBlank()) {
                    Box(
                        Modifier
                            .padding(end = 4.dp, bottom = 4.dp)
                            .size(28.dp)
                            .clip(CircleShape)
                            .clickable {
                                haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                                onCopy(text)
                            },
                        contentAlignment = Alignment.Center,
                    ) {
                        Icon(Icons.Outlined.ContentCopy, "Copy message", tint = c.textFaint, modifier = Modifier.size(14.dp))
                    }
                }
                SelectionContainer {
                    Text(
                        text,
                        color = c.text.copy(alpha = if (pending) 0.6f else 1f),
                        style = ClanType.chat,
                        modifier = Modifier
                            .widthIn(max = 300.dp)
                            .clip(RoundedCornerShape(ClanRadius.bubble))
                            .background(c.elevated)
                            .padding(horizontal = 16.dp, vertical = 10.dp),
                    )
                }
            }
        }
        if (files.isNotEmpty()) AttachedFiles(files, pending)
    }
}

/** A plain line: icon · tool name · one-line mono summary; tap to expand long summaries. */
@Composable
fun ToolRow(name: String, summary: String, expanded: Boolean, onToggle: () -> Unit) {
    val c = Clan.colors
    val oneLine = summary.lineSequence().firstOrNull().orEmpty()
    val expandable = summary.length > 60 || summary.contains('\n')
    Column(Modifier.fillMaxWidth().animateContentSize()) {
        Row(
            Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(ClanRadius.control))
                .clickable(enabled = expandable, onClick = onToggle)
                .padding(vertical = 3.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(Icons.Outlined.Build, null, tint = c.textFaint, modifier = Modifier.size(13.dp))
            Spacer(Modifier.width(7.dp))
            Text(name, color = c.textMuted, fontSize = 13.sp, fontWeight = FontWeight.Medium, maxLines = 1)
            Spacer(Modifier.width(8.dp))
            Text(
                oneLine,
                color = c.textFaint,
                style = ClanType.monoStyle(12),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
            if (expandable && expanded) Chevron(true)
        }
        if (expanded) {
            SelectionContainer {
                Text(
                    summary,
                    color = c.textFaint,
                    style = ClanType.monoStyle(12).copy(lineHeight = 17.sp),
                    modifier = Modifier.padding(start = 20.dp, top = 2.dp, bottom = 4.dp),
                )
            }
        }
    }
}

@Composable
private fun Chevron(expanded: Boolean) {
    val angle by animateFloatAsState(if (expanded) 90f else 0f, label = "chevron")
    Icon(
        Icons.Outlined.ChevronRight,
        null,
        tint = Clan.colors.textFaint,
        modifier = Modifier.size(16.dp).rotate(angle),
    )
}

/** "Ran 3 tools · Edit, Bash ×2"; expanded shows the tool lines indented 21dp. */
@Composable
fun ToolRunView(
    tools: List<Pair<Int, ChatTurn>>,
    expanded: Boolean,
    toolExpanded: (Int) -> Boolean,
    onToggle: () -> Unit,
    onToggleTool: (Int) -> Unit,
) {
    val c = Clan.colors
    val summary = remember(tools) {
        val counts = linkedMapOf<String, Int>()
        tools.forEach { (_, t) -> counts[t.title ?: "Tool"] = (counts[t.title ?: "Tool"] ?: 0) + 1 }
        counts.entries.joinToString(", ") { (name, n) -> if (n > 1) "$name ×$n" else name }
    }
    Column(Modifier.fillMaxWidth().animateContentSize()) {
        Row(
            Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(ClanRadius.control))
                .clickable(onClick = onToggle)
                .padding(vertical = 3.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(Icons.Outlined.Handyman, null, tint = c.textFaint, modifier = Modifier.size(13.dp))
            Spacer(Modifier.width(7.dp))
            Text("Ran ${tools.size} tools", color = c.textMuted, fontSize = 13.sp, maxLines = 1)
            Text(
                "  ·  $summary",
                color = c.textFaint,
                fontSize = 13.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f, fill = false),
            )
            Chevron(expanded)
        }
        if (expanded) {
            Column(Modifier.padding(start = 21.dp, top = 2.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                tools.forEach { (index, t) ->
                    ToolRow(t.title ?: "Tool", t.content, toolExpanded(index)) { onToggleTool(index) }
                }
            }
        }
    }
}

/** Italic faint "Thought · first words…"; expanded = text with a 2dp purple @ 70% left rule. */
@Composable
fun ThinkingBlock(content: String, expanded: Boolean, onToggle: () -> Unit) {
    val c = Clan.colors
    Column(Modifier.fillMaxWidth().animateContentSize()) {
        Text(
            "Thought · " + content.trim().replace('\n', ' ').take(90) + if (content.length > 90) "…" else "",
            color = c.textFaint,
            fontSize = 13.sp,
            fontStyle = FontStyle.Italic,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(ClanRadius.control))
                .clickable(onClick = onToggle)
                .padding(vertical = 3.dp),
        )
        if (expanded) {
            Row(Modifier.padding(top = 4.dp).height(IntrinsicSize.Min)) {
                Box(Modifier.width(2.dp).fillMaxHeight().background(c.purple.copy(alpha = 0.7f)))
                Spacer(Modifier.width(10.dp))
                SelectionContainer {
                    Text(content.trim(), color = c.textMuted, fontSize = 13.sp, lineHeight = 19.sp)
                }
            }
        }
    }
}

/** Centred 11pt faint caption; settings changes get a swap icon; errors are a quiet red line. */
@Composable
fun StatusCaption(turn: ChatTurn) {
    val c = Clan.colors
    val isError = turn.title?.contains("error", ignoreCase = true) == true ||
        turn.content.startsWith("Error", ignoreCase = true)
    if (isError) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Icon(Icons.Outlined.ErrorOutline, null, tint = c.red, modifier = Modifier.size(14.dp))
            Spacer(Modifier.width(6.dp))
            Text(turn.content, color = c.red, fontSize = 13.sp)
        }
        return
    }
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.Center, verticalAlignment = Alignment.CenterVertically) {
        if (turn.title == "Settings") {
            Icon(Icons.AutoMirrored.Outlined.CompareArrows, null, tint = c.textFaint, modifier = Modifier.size(12.dp))
            Spacer(Modifier.width(4.dp))
        }
        Text(turn.content, color = c.textFaint, fontSize = 11.sp, textAlign = TextAlign.Center)
    }
}

/** Small harness glyph circle, used in transcript intros. */
@Composable
fun HarnessGlyph(harness: String?, size: Int = 52) {
    val c = Clan.colors
    Box(Modifier.size(size.dp).clip(CircleShape).background(c.surface), contentAlignment = Alignment.Center) {
        Icon(harnessIcon(harness), null, tint = c.textMuted, modifier = Modifier.size((size * 0.42f).dp))
    }
}
