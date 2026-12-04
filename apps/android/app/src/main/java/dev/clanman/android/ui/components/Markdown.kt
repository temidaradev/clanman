package dev.clanman.android.ui.components

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ContentCopy
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.ClipEntry
import androidx.compose.ui.platform.LocalClipboard
import androidx.compose.runtime.rememberCoroutineScope
import kotlinx.coroutines.launch
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.withLink
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.clanman.android.ui.theme.Clan
import dev.clanman.android.ui.theme.ClanColors
import dev.clanman.android.ui.theme.ClanRadius
import dev.clanman.android.ui.theme.ClanType

/** Block-level Markdown nodes: enough for agent prose (paragraphs, lists, code, quotes, tables). */
sealed interface MdBlock {
    data class Heading(val level: Int, val text: String) : MdBlock
    data class Paragraph(val text: String) : MdBlock
    data class ListBlock(val ordered: Boolean, val items: List<Pair<Int, String>>, val start: Int) : MdBlock
    data class Code(val lang: String, val code: String) : MdBlock
    data class Quote(val text: String) : MdBlock
    data class Table(val rows: List<List<String>>) : MdBlock
    data object Rule : MdBlock
}

object Markdown {
    private val bullet = Regex("^(\\s*)[-*+]\\s+(.*)$")
    private val numbered = Regex("^(\\s*)(\\d+)[.)]\\s+(.*)$")
    private val heading = Regex("^(#{1,6})\\s+(.*)$")
    private val rule = Regex("^\\s*([-*_])(\\s*\\1){2,}\\s*$")
    private val tableSep = Regex("^\\s*\\|?\\s*:?-{2,}:?\\s*(\\|\\s*:?-{2,}:?\\s*)*\\|?\\s*$")

    fun parse(src: String): List<MdBlock> {
        val lines = src.replace("\r\n", "\n").split('\n')
        val out = mutableListOf<MdBlock>()
        val para = StringBuilder()
        fun flushPara() {
            if (para.isNotBlank()) out += MdBlock.Paragraph(para.toString().trim())
            para.clear()
        }
        var i = 0
        while (i < lines.size) {
            val line = lines[i]
            val trimmed = line.trimStart()
            when {
                trimmed.startsWith("```") || trimmed.startsWith("~~~") -> {
                    flushPara()
                    val fence = trimmed.take(3)
                    val lang = trimmed.drop(3).trim()
                    val code = StringBuilder()
                    i++
                    while (i < lines.size && !lines[i].trimStart().startsWith(fence)) {
                        if (code.isNotEmpty()) code.append('\n')
                        code.append(lines[i])
                        i++
                    }
                    out += MdBlock.Code(lang, code.toString())
                }
                line.isBlank() -> flushPara()
                heading.matches(trimmed) -> {
                    flushPara()
                    val m = heading.find(trimmed)!!
                    out += MdBlock.Heading(m.groupValues[1].length, m.groupValues[2].trim().trimEnd('#').trim())
                }
                rule.matches(line) && para.isEmpty() -> {
                    flushPara()
                    out += MdBlock.Rule
                }
                trimmed.startsWith(">") -> {
                    flushPara()
                    val q = StringBuilder()
                    while (i < lines.size && lines[i].trimStart().startsWith(">")) {
                        if (q.isNotEmpty()) q.append('\n')
                        q.append(lines[i].trimStart().removePrefix(">").removePrefix(" "))
                        i++
                    }
                    out += MdBlock.Quote(q.toString())
                    continue
                }
                trimmed.startsWith("|") && i + 1 < lines.size && tableSep.matches(lines[i + 1]) -> {
                    flushPara()
                    val rows = mutableListOf(splitRow(line))
                    i += 2
                    while (i < lines.size && lines[i].trimStart().startsWith("|")) {
                        rows += splitRow(lines[i])
                        i++
                    }
                    out += MdBlock.Table(rows)
                    continue
                }
                bullet.matches(line) || numbered.matches(line) -> {
                    flushPara()
                    val ordered = numbered.matches(line)
                    val start = numbered.find(line)?.groupValues?.get(2)?.toIntOrNull() ?: 1
                    val items = mutableListOf<Pair<Int, String>>()
                    while (i < lines.size) {
                        val l = lines[i]
                        val b = bullet.find(l)
                        val n = numbered.find(l)
                        when {
                            b != null -> items += (b.groupValues[1].length / 2) to b.groupValues[2]
                            n != null -> items += (n.groupValues[1].length / 2) to n.groupValues[3]
                            l.isNotBlank() && l.startsWith("  ") && items.isNotEmpty() -> {
                                val (lvl, t) = items.removeAt(items.lastIndex)
                                items += lvl to "$t ${l.trim()}"
                            }
                            else -> break
                        }
                        i++
                    }
                    out += MdBlock.ListBlock(ordered, items, start)
                    continue
                }
                else -> {
                    if (para.isNotEmpty()) para.append('\n')
                    para.append(line)
                }
            }
            i++
        }
        flushPara()
        return out
    }

    private fun splitRow(line: String): List<String> =
        line.trim().removePrefix("|").removeSuffix("|").split('|').map { it.trim() }

    /** Inline spans: **bold**, *italic*, `code`, [links](url), ~~strike~~. */
    fun inline(text: String, c: ClanColors): AnnotatedString = buildAnnotatedString {
        var i = 0
        val n = text.length
        while (i < n) {
            val ch = text[i]
            when {
                ch == '\\' && i + 1 < n -> {
                    append(text[i + 1]); i += 2
                }
                ch == '`' -> {
                    val end = text.indexOf('`', i + 1)
                    if (end > i) {
                        withStyle(SpanStyle(fontFamily = ClanType.mono, background = c.elevated, color = c.text, fontSize = 13.sp)) {
                            append(' '); append(text, i + 1, end); append(' ')
                        }
                        i = end + 1
                    } else {
                        append(ch); i++
                    }
                }
                text.startsWith("**", i) || text.startsWith("__", i) -> {
                    val mark = text.substring(i, i + 2)
                    val end = text.indexOf(mark, i + 2)
                    if (end > i + 2) {
                        withStyle(SpanStyle(fontWeight = FontWeight.SemiBold)) { append(inline(text.substring(i + 2, end), c)) }
                        i = end + 2
                    } else {
                        append(mark); i += 2
                    }
                }
                text.startsWith("~~", i) -> {
                    val end = text.indexOf("~~", i + 2)
                    if (end > i + 2) {
                        withStyle(SpanStyle(textDecoration = TextDecoration.LineThrough)) { append(inline(text.substring(i + 2, end), c)) }
                        i = end + 2
                    } else {
                        append("~~"); i += 2
                    }
                }
                (ch == '*' || ch == '_') && i + 1 < n && !text[i + 1].isWhitespace() &&
                    (i == 0 || !text[i - 1].isLetterOrDigit()) -> {
                    val end = text.indexOf(ch, i + 1)
                    if (end > i + 1 && !text[end - 1].isWhitespace() && (end + 1 >= n || !text[end + 1].isLetterOrDigit())) {
                        withStyle(SpanStyle(fontStyle = FontStyle.Italic)) { append(inline(text.substring(i + 1, end), c)) }
                        i = end + 1
                    } else {
                        append(ch); i++
                    }
                }
                ch == '[' -> {
                    val close = text.indexOf(']', i + 1)
                    if (close > i && close + 1 < n && text[close + 1] == '(') {
                        val endParen = text.indexOf(')', close + 2)
                        if (endParen > close) {
                            val label = text.substring(i + 1, close)
                            val url = text.substring(close + 2, endParen).trim()
                            val lower = url.lowercase()
                            val safeExternal = lower.startsWith("https://") || lower.startsWith("http://") || lower.startsWith("mailto:")
                            if (safeExternal) {
                                withLink(LinkAnnotation.Url(url, TextLinkStyles(SpanStyle(color = c.accent)))) {
                                    append(label)
                                }
                            } else {
                                withStyle(SpanStyle(color = c.accent)) { append(label) }
                            }
                            i = endParen + 1
                            continue
                        }
                    }
                    append(ch); i++
                }
                else -> {
                    append(ch); i++
                }
            }
        }
    }
}

@Composable
fun MarkdownText(content: String, modifier: Modifier = Modifier) {
    val c = Clan.colors
    val blocks = remember(content) { Markdown.parse(content) }
    SelectionContainer(modifier) {
        Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
            blocks.forEach { block -> MdBlockView(block, c) }
        }
    }
}

@Composable
private fun MdBlockView(block: MdBlock, c: ClanColors) {
    when (block) {
        is MdBlock.Heading -> Text(
            Markdown.inline(block.text, c),
            color = c.text,
            style = when (block.level) {
                1 -> ClanType.pageTitle.copy(fontSize = 19.sp)
                2 -> ClanType.cardTitle.copy(fontSize = 17.sp)
                else -> ClanType.cardTitle
            },
            modifier = Modifier.padding(top = 4.dp),
        )
        is MdBlock.Paragraph -> Text(Markdown.inline(block.text, c), color = c.text, style = ClanType.chat)
        is MdBlock.ListBlock -> Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
            var number = block.start
            block.items.forEach { (level, text) ->
                Row(Modifier.padding(start = (level * 16).dp)) {
                    Text(
                        if (block.ordered) "${number++}." else "•",
                        color = c.textMuted,
                        style = ClanType.chat,
                        modifier = Modifier.widthIn(min = 18.dp),
                    )
                    Spacer(Modifier.width(4.dp))
                    Text(Markdown.inline(text, c), color = c.text, style = ClanType.chat)
                }
            }
        }
        is MdBlock.Code -> CodeBlock(block.lang, block.code)
        is MdBlock.Quote -> Row(Modifier.height(IntrinsicSize.Min)) {
            Box(Modifier.width(2.dp).fillMaxHeight().background(c.borderStrong))
            Spacer(Modifier.width(10.dp))
            Text(Markdown.inline(block.text, c), color = c.textMuted, style = ClanType.chat)
        }
        is MdBlock.Table -> TableView(block.rows, c)
        MdBlock.Rule -> HorizontalDivider(color = c.hairline)
    }
}

@Composable
fun CodeBlock(lang: String, code: String) {
    val c = Clan.colors
    val clipboard = LocalClipboard.current
    val scope = rememberCoroutineScope()
    val shape = RoundedCornerShape(ClanRadius.code)
    Column(
        Modifier
            .fillMaxWidth()
            .clip(shape)
            .background(c.panel)
            .border(1.dp, c.cardOutline, shape),
    ) {
        Row(
            Modifier.fillMaxWidth().padding(start = 12.dp, end = 4.dp, top = 2.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(lang.ifBlank { "code" }, style = ClanType.monoStyle(11), color = c.textFaint, modifier = Modifier.weight(1f))
            Box(
                Modifier.size(32.dp).clip(RoundedCornerShape(ClanRadius.control))
                    .clickable {
                        scope.launch { clipboard.setClipEntry(ClipEntry(android.content.ClipData.newPlainText("code", code))) }
                    },
                contentAlignment = Alignment.Center,
            ) {
                Icon(Icons.Outlined.ContentCopy, "Copy code", tint = c.textFaint, modifier = Modifier.size(14.dp))
            }
        }
        Text(
            code,
            style = ClanType.monoStyle(12).copy(lineHeight = 17.sp),
            color = c.text,
            softWrap = false,
            modifier = Modifier
                .horizontalScroll(rememberScrollState())
                .padding(start = 12.dp, end = 12.dp, bottom = 10.dp),
        )
    }
}

@Composable
private fun TableView(rows: List<List<String>>, c: ClanColors) {
    val cols = rows.maxOfOrNull { it.size } ?: 0
    val shape = RoundedCornerShape(ClanRadius.code)
    Box(Modifier.clip(shape).border(1.dp, c.cardOutline, shape).horizontalScroll(rememberScrollState())) {
        Column {
            rows.forEachIndexed { r, row ->
                Row(Modifier.background(if (r == 0) c.surface else c.canvas)) {
                    for (col in 0 until cols) {
                        Text(
                            Markdown.inline(row.getOrElse(col) { "" }, c),
                            color = if (r == 0) c.text else c.textMuted,
                            style = ClanType.body.copy(fontWeight = if (r == 0) FontWeight.SemiBold else FontWeight.Normal),
                            modifier = Modifier.widthIn(min = 80.dp, max = 240.dp).padding(horizontal = 10.dp, vertical = 6.dp),
                        )
                    }
                }
                if (r < rows.lastIndex) HorizontalDivider(color = c.hairline)
            }
        }
    }
}
