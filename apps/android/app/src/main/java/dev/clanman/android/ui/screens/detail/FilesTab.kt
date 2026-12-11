package dev.clanman.android.ui.screens.detail

import android.content.ActivityNotFoundException
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.os.Build
import android.provider.MediaStore
import android.webkit.MimeTypeMap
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
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Archive
import androidx.compose.material.icons.outlined.Description
import androidx.compose.material.icons.outlined.Download
import androidx.compose.material.icons.outlined.Image
import androidx.compose.material.icons.outlined.InstallMobile
import androidx.compose.material.icons.outlined.Inventory2
import androidx.compose.material.icons.outlined.Movie
import androidx.compose.material.icons.outlined.MoreVert
import androidx.compose.material.icons.outlined.Terminal
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.FileProvider
import dev.clanman.android.data.model.SessionOutput
import dev.clanman.android.ui.components.Badge
import dev.clanman.android.ui.components.BadgeTone
import dev.clanman.android.ui.components.EmptyState
import dev.clanman.android.ui.components.SectionLabel
import dev.clanman.android.ui.theme.Clan
import dev.clanman.android.ui.theme.ClanType
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import java.io.File

/** "Files·3" once outputs are known. */
fun filesLabel(label: String, outputs: List<SessionOutput>?): String =
    if (!outputs.isNullOrEmpty()) "$label·${outputs.size}" else label

/**
 * Files the agent produced (any harness): packages it built, images, documents and anything it
 * shared with `clanman share`. APKs install through the system installer; everything else opens
 * in a matching app, can be shared, or saved to Downloads.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun FilesTab(vm: SessionDetailViewModel) {
    val c = Clan.colors
    val outputs by vm.outputs.collectAsState()
    val error by vm.outputsError.collectAsState()
    val downloads by vm.downloads.collectAsState()
    var refreshing by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    PullToRefreshBox(
        isRefreshing = refreshing,
        onRefresh = {
            scope.launch {
                refreshing = true
                vm.loadOutputs()
                delay(350)
                refreshing = false
            }
        },
        modifier = Modifier.fillMaxSize(),
    ) {
        val list = outputs
        LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(horizontal = 8.dp, vertical = 8.dp)) {
            when {
                list == null && error != null -> item("err") { EmptyState(Icons.Outlined.Inventory2, "Couldn't load files", error ?: "") }
                list == null -> item("loading") {
                    Box(Modifier.fillMaxWidth().padding(40.dp), contentAlignment = Alignment.Center) {
                        CircularProgressIndicator(color = c.accent, strokeWidth = 2.dp, modifier = Modifier.size(22.dp))
                    }
                }
                list.isEmpty() -> item("empty") {
                    EmptyState(
                        Icons.Outlined.Inventory2,
                        "No files yet",
                        "Packages, images and documents the agent builds show up here. " +
                            "Ask it to run `clanman share <file>` to send you anything else.",
                    )
                }
                else -> {
                    item("h") { SectionLabel("From the agent", Modifier.padding(start = 8.dp, top = 8.dp, bottom = 6.dp)) }
                    items(list, key = { it.path }) { o ->
                        OutputRow(
                            o = o,
                            state = downloads[o.path],
                            onPrimary = { vm.downloadOutput(o, outputsDir(context)) { f -> openOrInstall(context, o, f) } },
                            onShare = { vm.downloadOutput(o, outputsDir(context)) { f -> share(context, o, f) } },
                            onSave = { vm.downloadOutput(o, outputsDir(context)) { f -> saveToDownloads(context, vm, o, f) } },
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun OutputRow(
    o: SessionOutput,
    state: OutputDownload?,
    onPrimary: () -> Unit,
    onShare: () -> Unit,
    onSave: () -> Unit,
) {
    val c = Clan.colors
    var menu by remember { mutableStateOf(false) }
    Column(Modifier.fillMaxWidth().clickable(onClick = onPrimary).padding(horizontal = 8.dp, vertical = 10.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Icon(kindIcon(o), null, tint = c.textMuted, modifier = Modifier.size(20.dp))
            Spacer(Modifier.width(10.dp))
            Column(Modifier.weight(1f)) {
                Text(
                    o.name,
                    color = c.text,
                    fontSize = 14.sp,
                    fontWeight = FontWeight.Medium,
                    maxLines = 1,
                    overflow = TextOverflow.MiddleEllipsis,
                )
                Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.padding(top = 3.dp)) {
                    if (o.source == "shared") {
                        Badge("shared", tone = BadgeTone.Accent)
                        Spacer(Modifier.width(6.dp))
                    }
                    Text(
                        listOfNotNull(
                            formatBytes(o.size),
                            (o.relPath ?: o.path).substringBeforeLast('/', "").ifBlank { null },
                        ).joinToString(" · "),
                        color = c.textFaint,
                        style = ClanType.monoStyle(11),
                        maxLines = 1,
                        overflow = TextOverflow.MiddleEllipsis,
                    )
                }
            }
            Spacer(Modifier.width(6.dp))
            TextButton(onClick = onPrimary, enabled = state !is OutputDownload.Running) {
                Text(primaryLabel(o, state), color = c.accent, fontSize = 13.sp)
            }
            Box {
                IconButton(onClick = { menu = true }, modifier = Modifier.size(32.dp)) {
                    Icon(Icons.Outlined.MoreVert, "More", tint = c.textMuted, modifier = Modifier.size(18.dp))
                }
                DropdownMenu(expanded = menu, onDismissRequest = { menu = false }, containerColor = c.surface) {
                    DropdownMenuItem(text = { Text("Share…", color = c.text) }, onClick = { menu = false; onShare() })
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                        DropdownMenuItem(
                            text = { Text("Save to Downloads", color = c.text) },
                            leadingIcon = { Icon(Icons.Outlined.Download, null, tint = c.textMuted) },
                            onClick = { menu = false; onSave() },
                        )
                    }
                }
            }
        }
        if (state is OutputDownload.Running) {
            if (state.progress >= 0f) {
                LinearProgressIndicator(
                    progress = { state.progress },
                    color = c.accent,
                    trackColor = c.hairline,
                    modifier = Modifier.fillMaxWidth().padding(start = 30.dp, top = 6.dp),
                )
            } else {
                LinearProgressIndicator(color = c.accent, trackColor = c.hairline, modifier = Modifier.fillMaxWidth().padding(start = 30.dp, top = 6.dp))
            }
        }
    }
}

private fun primaryLabel(o: SessionOutput, state: OutputDownload?): String = when {
    state is OutputDownload.Running -> "Downloading"
    o.isApk -> "Install"
    else -> "Open"
}

private fun kindIcon(o: SessionOutput): ImageVector = when {
    o.isApk -> Icons.Outlined.InstallMobile
    o.kind == "package" -> Icons.Outlined.Inventory2
    o.kind == "executable" -> Icons.Outlined.Terminal
    o.kind == "archive" -> Icons.Outlined.Archive
    o.kind == "image" -> Icons.Outlined.Image
    o.kind == "media" -> Icons.Outlined.Movie
    else -> Icons.Outlined.Description
}

/** Cache folder exposed by the `outputs` FileProvider path. */
private fun outputsDir(context: Context): File = File(context.cacheDir, "outputs").apply { mkdirs() }

private fun mimeOf(o: SessionOutput): String {
    if (o.isApk) return "application/vnd.android.package-archive"
    val ext = o.name.substringAfterLast('.', "").lowercase()
    return MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext) ?: "application/octet-stream"
}

private fun uriFor(context: Context, f: File) =
    FileProvider.getUriForFile(context, "${context.packageName}.outputs", f)

/** APKs go to the system package installer (it asks for "install unknown apps" once); others open in a viewer. */
private fun openOrInstall(context: Context, o: SessionOutput, f: File) {
    val intent = Intent(Intent.ACTION_VIEW)
        .setDataAndType(uriFor(context, f), mimeOf(o))
        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
    try {
        context.startActivity(intent)
    } catch (_: ActivityNotFoundException) {
        share(context, o, f)
    }
}

private fun share(context: Context, o: SessionOutput, f: File) {
    val send = Intent(Intent.ACTION_SEND)
        .setType(mimeOf(o))
        .putExtra(Intent.EXTRA_STREAM, uriFor(context, f))
        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    context.startActivity(Intent.createChooser(send, o.name).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
}

private fun saveToDownloads(context: Context, vm: SessionDetailViewModel, o: SessionOutput, f: File) {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) return
    val resolver = context.contentResolver
    val values = ContentValues().apply {
        put(MediaStore.Downloads.DISPLAY_NAME, o.name)
        put(MediaStore.Downloads.MIME_TYPE, mimeOf(o))
        put(MediaStore.Downloads.IS_PENDING, 1)
    }
    val uri = resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values)
    if (uri == null) {
        vm.repo.post("Couldn't save ${o.name} to Downloads")
        return
    }
    runCatching {
        resolver.openOutputStream(uri)?.use { out -> f.inputStream().use { it.copyTo(out) } }
        values.clear()
        values.put(MediaStore.Downloads.IS_PENDING, 0)
        resolver.update(uri, values, null, null)
    }.onSuccess { vm.repo.post("Saved ${o.name} to Downloads") }
        .onFailure {
            resolver.delete(uri, null, null)
            vm.repo.post("Couldn't save ${o.name}: ${it.message}")
        }
}
