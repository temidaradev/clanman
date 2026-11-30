package dev.clanman.android.ui.screens.detail

import android.content.ContentResolver
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import android.os.Build
import android.provider.OpenableColumns
import android.util.Size
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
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
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.Refresh
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.clanman.android.ui.components.attachmentIcon
import dev.clanman.android.ui.theme.Clan
import dev.clanman.android.ui.theme.ClanRadius
import dev.clanman.android.ui.theme.ClanType
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** The daemon's upload limit. */
const val MAX_ATTACHMENT_BYTES = 25L * 1024 * 1024

enum class UploadState { Uploading, Done, Failed }

/** A file picked in the composer; it uploads right away and is sent by path. */
data class PendingAttachment(
    val key: String,
    val uri: Uri,
    val name: String,
    val mime: String?,
    val size: Long?,
    val state: UploadState = UploadState.Uploading,
    /** 0..1, or null when the size is unknown. */
    val progress: Float? = 0f,
    /** Path on the session's machine once uploaded. */
    val path: String? = null,
    val error: String? = null,
) {
    val isImage get() = mime?.startsWith("image/") == true
}

data class FileMeta(val name: String, val size: Long?, val mime: String?)

fun queryFileMeta(resolver: ContentResolver, uri: Uri): FileMeta {
    var name: String? = null
    var size: Long? = null
    runCatching {
        resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE), null, null, null)?.use { cur ->
            if (cur.moveToFirst()) {
                val n = cur.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                val s = cur.getColumnIndex(OpenableColumns.SIZE)
                if (n >= 0 && !cur.isNull(n)) name = cur.getString(n)
                if (s >= 0 && !cur.isNull(s)) size = cur.getLong(s)
            }
        }
    }
    val mime = runCatching { resolver.getType(uri) }.getOrNull()
    val fallback = uri.lastPathSegment?.substringAfterLast('/')?.takeIf { it.isNotBlank() } ?: "attachment"
    val ext = mime?.let { android.webkit.MimeTypeMap.getSingleton().getExtensionFromMimeType(it) }
    val finalName = name ?: if (ext != null && !fallback.contains('.')) "$fallback.$ext" else fallback
    return FileMeta(finalName, size?.takeIf { it >= 0 }, mime)
}

fun formatBytes(n: Long): String = when {
    n >= 1024 * 1024 -> String.format(java.util.Locale.US, "%.1f MB", n / (1024.0 * 1024.0))
    n >= 1024 -> "${n / 1024} KB"
    else -> "$n B"
}

private suspend fun loadThumbnail(resolver: ContentResolver, uri: Uri, px: Int): ImageBitmap? = withContext(Dispatchers.IO) {
    runCatching {
        val bmp: Bitmap? = if (Build.VERSION.SDK_INT >= 29) {
            resolver.loadThumbnail(uri, Size(px, px), null)
        } else {
            val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            resolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, bounds) }
            var sample = 1
            while (bounds.outWidth / (sample * 2) >= px && bounds.outHeight / (sample * 2) >= px) sample *= 2
            val opts = BitmapFactory.Options().apply { inSampleSize = sample }
            resolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, opts) }
        }
        bmp?.asImageBitmap()
    }.getOrNull()
}

/** Removable chips above the composer text: thumbnail or icon, name, progress / retry. */
@Composable
fun PendingAttachmentsRow(items: List<PendingAttachment>, onRemove: (String) -> Unit, onRetry: (String) -> Unit) {
    Row(
        Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(start = 12.dp, end = 12.dp, top = 10.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        items.forEach { a -> PendingChip(a, onRemove = { onRemove(a.key) }, onRetry = { onRetry(a.key) }) }
    }
}

@Composable
private fun PendingChip(a: PendingAttachment, onRemove: () -> Unit, onRetry: () -> Unit) {
    val c = Clan.colors
    val resolver = LocalContext.current.contentResolver
    val shape = RoundedCornerShape(ClanRadius.panelBox)
    val thumb by produceState<ImageBitmap?>(null, a.uri) {
        if (a.isImage) value = loadThumbnail(resolver, a.uri, 160)
    }
    Column(
        Modifier
            .widthIn(min = 120.dp, max = 200.dp)
            .clip(shape)
            .background(c.elevated)
            .border(1.dp, if (a.state == UploadState.Failed) c.red.copy(alpha = 0.5f) else c.border, shape),
    ) {
        Row(Modifier.padding(6.dp), verticalAlignment = Alignment.CenterVertically) {
            Box(
                Modifier.size(36.dp).clip(RoundedCornerShape(6.dp)).background(c.panel),
                contentAlignment = Alignment.Center,
            ) {
                val t = thumb
                if (t != null) {
                    Image(t, a.name, contentScale = ContentScale.Crop, modifier = Modifier.size(36.dp))
                } else {
                    Icon(attachmentIcon(a.isImage), null, tint = c.textMuted, modifier = Modifier.size(18.dp))
                }
            }
            Spacer(Modifier.width(8.dp))
            Column(Modifier.weight(1f, fill = false)) {
                Text(a.name, style = ClanType.meta, color = c.text, maxLines = 1, overflow = TextOverflow.MiddleEllipsis)
                Text(
                    when (a.state) {
                        UploadState.Uploading -> a.progress?.let { "Uploading ${(it * 100).toInt()}%" } ?: "Uploading…"
                        UploadState.Done -> a.size?.let(::formatBytes) ?: "Ready"
                        UploadState.Failed -> a.error ?: "Upload failed"
                    },
                    style = ClanType.label,
                    color = if (a.state == UploadState.Failed) c.red else c.textFaint,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            Spacer(Modifier.width(4.dp))
            if (a.state == UploadState.Failed) {
                Box(
                    Modifier.size(24.dp).clip(CircleShape).clickable(onClick = onRetry),
                    contentAlignment = Alignment.Center,
                ) { Icon(Icons.Outlined.Refresh, "Retry upload of ${a.name}", tint = c.accent, modifier = Modifier.size(15.dp)) }
            }
            Box(
                Modifier.size(24.dp).clip(CircleShape).clickable(onClick = onRemove),
                contentAlignment = Alignment.Center,
            ) { Icon(Icons.Outlined.Close, "Remove ${a.name}", tint = c.textMuted, modifier = Modifier.size(15.dp)) }
        }
        if (a.state == UploadState.Uploading) {
            val p = a.progress
            if (p != null) {
                LinearProgressIndicator(
                    progress = { p },
                    color = c.accent,
                    trackColor = c.panel,
                    drawStopIndicator = {},
                    modifier = Modifier.fillMaxWidth().height(2.dp),
                )
            } else {
                LinearProgressIndicator(color = c.accent, trackColor = c.panel, modifier = Modifier.fillMaxWidth().height(2.dp))
            }
        }
    }
}
