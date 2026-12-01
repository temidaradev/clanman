package dev.clanman.android.ui.components

import android.content.ActivityNotFoundException
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.ExpandMore
import androidx.compose.material.icons.outlined.NewReleases
import androidx.compose.material.icons.outlined.SystemUpdate
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.clanman.android.data.update.AppUpdater
import dev.clanman.android.data.update.InstallPhase
import dev.clanman.android.ui.theme.Clan
import dev.clanman.android.ui.theme.ClanRadius
import dev.clanman.android.ui.theme.ClanType

/** Slim "Update available" strip (Sessions list / tablet sidebar); dismissable per release. */
@Composable
fun UpdateBanner(updater: AppUpdater, onOpenDetails: () -> Unit) {
    val c = Clan.colors
    val s by updater.state.collectAsState()
    AnimatedVisibility(s.showBanner) {
        Row(
            Modifier
                .fillMaxWidth()
                .padding(horizontal = 12.dp, vertical = 4.dp)
                .clip(RoundedCornerShape(ClanRadius.panelBox))
                .background(c.accentSoft)
                .clickable(onClick = onOpenDetails)
                .padding(start = 12.dp, end = 2.dp, top = 4.dp, bottom = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(Icons.Outlined.NewReleases, null, tint = c.accent, modifier = Modifier.size(16.dp))
            Spacer(Modifier.width(8.dp))
            Text(
                "Clanman ${s.latest?.tagName.orEmpty()} is available",
                color = c.text,
                fontSize = 13.sp,
                fontWeight = FontWeight.Medium,
                modifier = Modifier.weight(1f),
                maxLines = 1,
            )
            Text(
                "Update",
                color = c.accent,
                fontSize = 13.sp,
                fontWeight = FontWeight.SemiBold,
                modifier = Modifier
                    .clip(RoundedCornerShape(ClanRadius.control))
                    .clickable { onOpenDetails(); updater.startInstall() }
                    .padding(horizontal = 8.dp, vertical = 6.dp),
            )
            ClanIconButton(Icons.Outlined.Close, "Dismiss", updater::dismissBanner, tint = c.textFaint)
        }
    }
}

/** Settings → Updates: version, check button, release notes, download / verify / install. */
@Composable
fun UpdatesSection(updater: AppUpdater) {
    val c = Clan.colors
    val context = LocalContext.current
    val s by updater.state.collectAsState()
    var notesOpen by remember { mutableStateOf(false) }

    val status = when {
        s.checking -> "Checking…"
        s.available -> "${s.latest?.tagName} is available"
        s.latest != null -> "Up to date"
        s.checkError != null -> null
        else -> "Not checked yet"
    }
    SettingsGroup("Updates", footer = s.checkError?.let { "Couldn't check: $it" } ?: checkedFooter(s.checkedAt)) {
        SettingsRow(
            "Clanman for Android",
            subtitle = "Version ${s.currentVersion}" + (status?.let { " · $it" } ?: ""),
            icon = Icons.Outlined.SystemUpdate,
            showDivider = s.available,
        ) {
            if (s.checking) {
                CircularProgressIndicator(color = c.accent, strokeWidth = 2.dp, modifier = Modifier.size(16.dp))
            } else {
                ClanButton("Check for updates", updater::check, height = 30.dp)
            }
        }
        if (s.available) {
            val rel = s.latest
            Column(Modifier.padding(horizontal = 14.dp, vertical = 10.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                when (val p = s.phase) {
                    InstallPhase.Idle -> Row(verticalAlignment = Alignment.CenterVertically) {
                        val size = rel?.apk?.size?.takeIf { it > 0 }?.let { " · ${it / (1024 * 1024)} MB" }.orEmpty()
                        Text("Download and install ${rel?.tagName}$size", color = c.textMuted, style = ClanType.meta, modifier = Modifier.weight(1f))
                        ClanButton("Install", updater::startInstall, kind = ButtonKind.Primary, height = 30.dp)
                    }
                    is InstallPhase.Downloading -> Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            val pct = p.fraction?.let { " ${(it * 100).toInt()}%" }.orEmpty()
                            Text("Downloading…$pct", color = c.textMuted, style = ClanType.meta, modifier = Modifier.weight(1f))
                            ClanButton("Cancel", updater::cancel, kind = ButtonKind.Ghost, height = 28.dp)
                        }
                        val f = p.fraction
                        if (f != null) {
                            LinearProgressIndicator(progress = { f }, color = c.accent, trackColor = c.elevated, modifier = Modifier.fillMaxWidth())
                        } else {
                            LinearProgressIndicator(color = c.accent, trackColor = c.elevated, modifier = Modifier.fillMaxWidth())
                        }
                    }
                    InstallPhase.Verifying -> Text("Verifying the SHA-256 checksum…", color = c.textMuted, style = ClanType.meta)
                    InstallPhase.Installing -> Text("Installing… confirm in the Android dialog.", color = c.textMuted, style = ClanType.meta)
                    InstallPhase.NeedsPermission -> Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text(
                            "Android needs your permission for Clanman to install updates. Allow \"Install unknown apps\" for Clanman, then come back.",
                            color = c.textMuted,
                            style = ClanType.meta,
                        )
                        ClanButton("Open settings", {
                            try {
                                context.startActivity(updater.permissionIntent())
                            } catch (_: ActivityNotFoundException) {
                                Unit
                            }
                        }, kind = ButtonKind.Primary, height = 30.dp)
                    }
                    is InstallPhase.Failed -> Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text(p.message, color = c.red, style = ClanType.meta)
                        ClanButton("Try again", updater::startInstall, height = 30.dp)
                    }
                }
                val notes = rel?.body?.trim().orEmpty()
                if (notes.isNotEmpty()) {
                    Row(
                        Modifier
                            .fillMaxWidth()
                            .heightIn(min = 32.dp)
                            .clip(RoundedCornerShape(ClanRadius.control))
                            .clickable { notesOpen = !notesOpen },
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text("Release notes", color = c.text, fontSize = 13.sp, fontWeight = FontWeight.Medium, modifier = Modifier.weight(1f))
                        Icon(Icons.Outlined.ExpandMore, null, tint = c.textFaint, modifier = Modifier.size(16.dp).rotate(if (notesOpen) 180f else 0f))
                    }
                    AnimatedVisibility(notesOpen) { MarkdownText(notes) }
                }
            }
        }
    }
}

private fun checkedFooter(at: Long): String? {
    if (at <= 0) return null
    val mins = (System.currentTimeMillis() - at) / 60_000
    val ago = when {
        mins < 1 -> "just now"
        mins < 60 -> "$mins min ago"
        mins < 48 * 60 -> "${mins / 60} h ago"
        else -> "${mins / (24 * 60)} days ago"
    }
    return "Checked $ago. Clanman checks GitHub Releases at most every 6 hours."
}
