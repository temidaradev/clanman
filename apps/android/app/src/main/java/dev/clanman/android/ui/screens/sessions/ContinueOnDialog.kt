package dev.clanman.android.ui.screens.sessions

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Computer
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.RadioButton
import androidx.compose.material3.RadioButtonDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.clanman.android.data.model.Session
import dev.clanman.android.data.repo.ClanmanRepository
import dev.clanman.android.data.repo.HostReachability
import dev.clanman.android.ui.components.ClanSwitch
import dev.clanman.android.ui.screens.hosts.platformIcon
import dev.clanman.android.ui.theme.Clan
import dev.clanman.android.ui.theme.ClanType
import kotlinx.coroutines.launch

/**
 * "Continue on…": pick an online machine, optionally end the session on the source, then
 * export → import. [onDone] gets the target host and the new session id.
 */
@Composable
fun ContinueOnDialog(
    repo: ClanmanRepository,
    sourceHostId: String,
    session: Session,
    onDismiss: () -> Unit,
    onDone: (targetHostId: String, sessionId: String) -> Unit,
) {
    val c = Clan.colors
    val hosts by repo.hosts.collectAsState()
    val status by repo.hostStatus.collectAsState()
    val devices by repo.connect.devices.collectAsState()
    val targets = hosts.filter { it.id != sourceHostId }
    val online = targets.filter { status[it.id]?.reachability == HostReachability.Online }
    var selected by remember { mutableStateOf(online.singleOrNull()?.id) }
    var endOnSource by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    val sourceName = repo.host(sourceHostId)?.name ?: "this computer"

    AlertDialog(
        onDismissRequest = { if (!busy) onDismiss() },
        containerColor = c.surface,
        title = { Text("Continue ${session.name} on…", color = c.text) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(
                    "Moves the conversation and workspace state to another computer and starts the agent there.",
                    color = c.textMuted,
                    style = ClanType.meta,
                )
                Spacer(Modifier.size(6.dp))
                if (targets.isEmpty()) Text("No other computers.", color = c.textFaint, style = ClanType.body)
                targets.forEach { h ->
                    val isOnline = h in online
                    val device = h.connectId?.let { cid -> devices.firstOrNull { it.hostId == cid } }
                    Row(
                        Modifier
                            .fillMaxWidth()
                            .clickable(enabled = isOnline && !busy) { selected = h.id }
                            .padding(vertical = 2.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        RadioButton(
                            selected = selected == h.id,
                            onClick = { selected = h.id },
                            enabled = isOnline && !busy,
                            colors = RadioButtonDefaults.colors(selectedColor = c.accent, unselectedColor = c.textMuted),
                        )
                        Icon(device?.let { platformIcon(it.platform) } ?: Icons.Outlined.Computer, null, tint = c.textMuted, modifier = Modifier.size(16.dp))
                        Spacer(Modifier.width(8.dp))
                        Text(
                            h.name + if (isOnline) "" else " (offline)",
                            color = if (isOnline) c.text else c.textFaint,
                            style = ClanType.body,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
                Spacer(Modifier.size(6.dp))
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text("End it on the source", color = c.text, style = ClanType.body)
                        Text("Stops the session on $sourceName after it starts on the new computer.", color = c.textFaint, style = ClanType.label)
                    }
                    ClanSwitch(endOnSource, onCheckedChange = { if (!busy) endOnSource = it })
                }
                if (busy) {
                    Row(Modifier.padding(top = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                        CircularProgressIndicator(color = c.accent, strokeWidth = 2.dp, modifier = Modifier.size(14.dp))
                        Spacer(Modifier.width(8.dp))
                        Text("Moving the session…", color = c.textMuted, style = ClanType.meta)
                    }
                }
                error?.let { Text(it, color = c.red, style = ClanType.meta, modifier = Modifier.padding(top = 8.dp)) }
            }
        },
        confirmButton = {
            TextButton(
                enabled = selected != null && !busy,
                onClick = {
                    val target = selected ?: return@TextButton
                    busy = true
                    error = null
                    scope.launch {
                        repo.continueOn(sourceHostId, session.id, target, endOnSource)
                            .onSuccess { r ->
                                val name = repo.host(target)?.name ?: "the other computer"
                                repo.post(
                                    if (r.warnings.isEmpty()) "Continued on $name."
                                    else "Continued on $name. " + r.warnings.joinToString(" "),
                                )
                                onDone(target, r.session.id)
                            }
                            .onFailure { error = it.message ?: "Couldn't move the session" }
                        busy = false
                    }
                },
            ) { Text("Continue", color = if (selected != null && !busy) c.accent else c.textFaint) }
        },
        dismissButton = { TextButton(onClick = onDismiss, enabled = !busy) { Text("Cancel", color = c.textMuted) } },
    )
}
