package dev.clanman.android.ui.components

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.CompareArrows
import androidx.compose.material.icons.outlined.Check
import androidx.compose.material.icons.outlined.Edit
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material.icons.outlined.UnfoldMore
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.clanman.android.data.model.Harness
import dev.clanman.android.data.model.ModelCatalog
import dev.clanman.android.data.model.ModelGroup
import dev.clanman.android.data.model.Session
import dev.clanman.android.data.model.UpdateSessionRequest
import dev.clanman.android.ui.theme.Clan
import dev.clanman.android.ui.theme.ClanRadius
import dev.clanman.android.ui.theme.ClanType

/** Composer chip: harness icon + agent + "·" + model (faint when Default) + ⇄ via CLIProxy + chevron. */
@Composable
fun ModelChip(session: Session, onClick: () -> Unit, compact: Boolean = false) {
    val c = Clan.colors
    val model = session.modelOverride
    val viaProxy = session.effectiveProfileId != "native"
    Row(
        Modifier
            .clip(RoundedCornerShape(ClanRadius.control))
            .clickable(onClick = onClick)
            .padding(horizontal = 8.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(harnessIcon(session.harness), null, tint = c.textMuted, modifier = Modifier.size(14.dp))
        Spacer(Modifier.width(6.dp))
        if (!compact) {
            Text(Harness.shortName(session.harness), color = c.textMuted, fontSize = 13.sp, fontWeight = FontWeight.Medium)
            Text(" · ", color = c.textFaint, fontSize = 13.sp)
        }
        Text(
            model ?: "Default",
            color = if (model == null) c.textFaint else c.textMuted,
            style = ClanType.monoStyle(12),
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f, fill = false),
        )
        if (viaProxy) {
            Spacer(Modifier.width(4.dp))
            Icon(Icons.AutoMirrored.Outlined.CompareArrows, "via CLIProxy", tint = c.textFaint, modifier = Modifier.size(12.dp))
        }
        Spacer(Modifier.width(2.dp))
        Icon(Icons.Outlined.UnfoldMore, null, tint = c.textFaint, modifier = Modifier.size(14.dp))
    }
}

/** What to PATCH when a model row is picked (null model = "Default", i.e. clear the override). */
fun selectionRequest(group: ModelGroup, model: String?): UpdateSessionRequest =
    if (group.isNative) {
        UpdateSessionRequest(harness = group.harness, profileId = group.profileId, modelOverride = model ?: "")
    } else {
        UpdateSessionRequest(profileId = group.profileId, modelOverride = model ?: "")
    }

private fun isCurrent(session: Session, group: ModelGroup, model: String?): Boolean {
    if (group.harness != null && group.isNative && session.harness != group.harness) return false
    return session.effectiveProfileId == group.profileId && session.modelOverride == model
}

/**
 * Searchable model picker: one section per service from `GET /api/v1/models`; unavailable
 * groups are dimmed and not selectable; native groups start with a "Default" row; a
 * "Custom model…" row takes a free-form id.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ModelPickerSheet(
    session: Session,
    catalog: ModelCatalog?,
    loading: Boolean,
    onSelect: (UpdateSessionRequest) -> Unit,
    onDismiss: () -> Unit,
) {
    val c = Clan.colors
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    var query by remember { mutableStateOf("") }
    var customMode by remember { mutableStateOf(false) }

    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheetState,
        containerColor = c.surface,
        scrimColor = c.scrim,
    ) {
        Column(Modifier.fillMaxWidth().imePadding().navigationBarsPadding()) {
            Text(
                "Model",
                style = ClanType.cardTitle,
                color = c.text,
                modifier = Modifier.padding(horizontal = 20.dp),
            )
            Spacer(Modifier.size(10.dp))
            if (customMode) {
                val cliproxy = catalog?.groups?.firstOrNull { !it.isNative && it.available }
                var custom by remember { mutableStateOf("") }
                fun submit() {
                    val id = custom.trim()
                    if (id.isEmpty()) return
                    onSelect(UpdateSessionRequest(profileId = cliproxy?.profileId ?: "native", modelOverride = id))
                }
                ClanTextField(
                    value = custom,
                    onValueChange = { custom = it },
                    placeholder = "e.g. claude-opus-4-5 or gpt-5-codex",
                    mono = true,
                    label = if (cliproxy != null) "Custom model id (via ${cliproxy.label})" else "Custom model id (native login)",
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                    modifier = Modifier.padding(horizontal = 20.dp),
                )
                Row(
                    Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 12.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End),
                ) {
                    ClanButton("Back", { customMode = false }, kind = ButtonKind.Ghost)
                    ClanButton("Use model", ::submit, kind = ButtonKind.Primary, enabled = custom.isNotBlank())
                }
            } else {
                ClanTextField(
                    value = query,
                    onValueChange = { query = it },
                    placeholder = "Search models",
                    leading = { Icon(Icons.Outlined.Search, null, tint = c.textFaint, modifier = Modifier.size(16.dp)) },
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                    modifier = Modifier.padding(horizontal = 20.dp),
                )
                Spacer(Modifier.size(8.dp))
                if (catalog == null) {
                    Box(Modifier.fillMaxWidth().padding(32.dp), contentAlignment = Alignment.Center) {
                        if (loading) CircularProgressIndicator(color = c.accent, strokeWidth = 2.dp, modifier = Modifier.size(22.dp))
                        else Text("Couldn't load models from this host.", color = c.textMuted, fontSize = 13.sp)
                    }
                } else {
                    val q = query.trim().lowercase()
                    LazyColumn(Modifier.fillMaxWidth().heightIn(max = 520.dp)) {
                        catalog.groups.forEachIndexed { gi, group ->
                            val groupMatches = q.isEmpty() || group.label.lowercase().contains(q)
                            val models = if (groupMatches) group.models else group.models.filter { it.lowercase().contains(q) }
                            val showDefault = group.isNative && (q.isEmpty() || groupMatches || "default".contains(q))
                            if (models.isEmpty() && !showDefault) return@forEachIndexed
                            item(key = "g-$gi") { GroupHeader(group) }
                            if (showDefault) {
                                item(key = "g-$gi-default") {
                                    ModelRow("Default", isDefault = true, current = isCurrent(session, group, null), enabled = group.available) {
                                        onSelect(selectionRequest(group, null))
                                    }
                                }
                            }
                            models.forEachIndexed { mi, m ->
                                item(key = "g-$gi-m-$mi") {
                                    ModelRow(m, isDefault = false, current = isCurrent(session, group, m), enabled = group.available) {
                                        onSelect(selectionRequest(group, m))
                                    }
                                }
                            }
                        }
                        item(key = "custom") {
                            Row(
                                Modifier
                                    .fillMaxWidth()
                                    .clickable { customMode = true }
                                    .padding(horizontal = 20.dp, vertical = 12.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Icon(Icons.Outlined.Edit, null, tint = c.textMuted, modifier = Modifier.size(16.dp))
                                Spacer(Modifier.width(10.dp))
                                Text("Custom model…", color = c.textMuted, fontSize = 14.sp)
                            }
                        }
                        item(key = "footer") {
                            Text(
                                "Applies to the next turn",
                                color = c.textFaint,
                                fontSize = 11.sp,
                                modifier = Modifier.padding(horizontal = 20.dp, vertical = 10.dp),
                            )
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun GroupHeader(group: ModelGroup) {
    val c = Clan.colors
    Row(
        Modifier
            .fillMaxWidth()
            .alpha(if (group.available) 1f else 0.5f)
            .padding(start = 20.dp, end = 20.dp, top = 14.dp, bottom = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Dot(if (group.available) c.green else c.textFaint)
        Spacer(Modifier.width(8.dp))
        Icon(harnessIcon(group.harness), null, tint = c.textMuted, modifier = Modifier.size(13.dp))
        Spacer(Modifier.width(6.dp))
        Text(group.label, color = c.textMuted, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
        group.note?.takeIf { it.isNotBlank() }?.let {
            Spacer(Modifier.width(8.dp))
            Text(it, color = c.textFaint, fontSize = 11.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

@Composable
private fun ModelRow(label: String, isDefault: Boolean, current: Boolean, enabled: Boolean, onClick: () -> Unit) {
    val c = Clan.colors
    Row(
        Modifier
            .fillMaxWidth()
            .alpha(if (enabled) 1f else 0.5f)
            .padding(horizontal = 12.dp)
            .clip(RoundedCornerShape(ClanRadius.row))
            .background(if (current) c.elevated else c.surface)
            .clickable(enabled = enabled, onClick = onClick)
            .heightIn(min = 40.dp)
            .padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            label,
            color = if (isDefault) c.textMuted else c.text,
            style = if (isDefault) ClanType.body else ClanType.monoStyle(13),
            modifier = Modifier.weight(1f),
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        if (current) Icon(Icons.Outlined.Check, "Current", tint = c.accent, modifier = Modifier.size(16.dp))
    }
}
