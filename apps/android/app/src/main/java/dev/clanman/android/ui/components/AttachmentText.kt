package dev.clanman.android.ui.components

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Description
import androidx.compose.material.icons.outlined.Image
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.clanman.android.ui.theme.Clan
import dev.clanman.android.ui.theme.ClanRadius
import dev.clanman.android.ui.theme.ClanType

/**
 * The daemon appends `"\n\nAttached:\n<path>\n<path>"` to prompts sent with attachments
 * (just `"Attached:\n…"` when the text is empty). These helpers split that suffix off so the
 * transcript can show file chips instead of raw paths.
 */
object AttachmentText {
    private const val MARKER = "Attached:\n"
    private val IMAGE_EXT = setOf("png", "jpg", "jpeg", "gif", "webp", "heic", "heif", "bmp", "svg")

    fun compose(text: String, paths: List<String>): String = when {
        paths.isEmpty() -> text
        text.isBlank() -> MARKER + paths.joinToString("\n")
        else -> "$text\n\n$MARKER" + paths.joinToString("\n")
    }

    /** (message text, attached paths); paths are empty when there's no well-formed suffix. */
    fun split(content: String): Pair<String, List<String>> {
        val body: String
        val tail: String
        val idx = content.lastIndexOf("\n\n$MARKER")
        when {
            idx >= 0 -> {
                body = content.substring(0, idx)
                tail = content.substring(idx + 2 + MARKER.length)
            }
            content.startsWith(MARKER) -> {
                body = ""
                tail = content.substring(MARKER.length)
            }
            else -> return content to emptyList()
        }
        val paths = tail.trimEnd().lines().map { it.trim() }.filter { it.isNotEmpty() }
        if (paths.isEmpty() || !paths.all(::looksLikePath)) return content to emptyList()
        return body to paths
    }

    private fun looksLikePath(s: String) = s.startsWith("/") || s.startsWith("~") || Regex("^[A-Za-z]:[\\\\/]").containsMatchIn(s)

    fun fileName(path: String): String = path.substringAfterLast('/').substringAfterLast('\\').ifBlank { path }

    fun isImage(path: String): Boolean = fileName(path).substringAfterLast('.', "").lowercase() in IMAGE_EXT
}

fun attachmentIcon(isImage: Boolean): ImageVector = if (isImage) Icons.Outlined.Image else Icons.Outlined.Description

/** Read-only chips for files attached to a sent message (right-aligned under the bubble). */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun AttachedFiles(paths: List<String>, pending: Boolean = false) {
    val c = Clan.colors
    FlowRow(
        Modifier.fillMaxWidth().padding(top = 6.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.End),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        paths.forEach { path ->
            val shape = RoundedCornerShape(ClanRadius.panelBox)
            Row(
                Modifier
                    .widthIn(max = 240.dp)
                    .clip(shape)
                    .background(c.surface)
                    .border(1.dp, c.cardOutline, shape)
                    .padding(horizontal = 10.dp, vertical = 7.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                val image = AttachmentText.isImage(path)
                Icon(attachmentIcon(image), if (image) "Image" else "File", tint = c.textMuted, modifier = Modifier.size(15.dp))
                Spacer(Modifier.width(6.dp))
                Text(
                    AttachmentText.fileName(path),
                    style = ClanType.meta,
                    color = c.text.copy(alpha = if (pending) 0.6f else 1f),
                    maxLines = 1,
                    overflow = TextOverflow.MiddleEllipsis,
                )
            }
        }
    }
}
