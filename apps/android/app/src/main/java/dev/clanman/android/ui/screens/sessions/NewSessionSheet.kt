package dev.clanman.android.ui.screens.sessions

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.BookmarkBorder
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.clanman.android.data.model.CreateSessionRequest
import dev.clanman.android.data.model.Harness
import dev.clanman.android.data.model.ModelCatalog
import dev.clanman.android.data.model.Session
import dev.clanman.android.data.model.SessionTemplate
import dev.clanman.android.data.repo.ClanmanRepository
import dev.clanman.android.data.repo.HostReachability
import dev.clanman.android.data.repo.MachineSetup
import dev.clanman.android.ui.components.ButtonKind
import dev.clanman.android.ui.components.ClanButton
import dev.clanman.android.ui.components.ClanSwitch
import dev.clanman.android.ui.components.ClanTextField
import dev.clanman.android.ui.components.Dot
import dev.clanman.android.ui.components.SectionLabel
import dev.clanman.android.ui.components.SelectablePill
import dev.clanman.android.ui.theme.Clan
import dev.clanman.android.ui.theme.ClanRadius
import dev.clanman.android.ui.theme.ClanType
import kotlinx.coroutines.launch
import java.util.UUID

/**
 * New session: machine (online ones), workspace (+ that machine's recent folders), agent
 * pills with login state, profile, model, worktree switch, initial prompt. The form loads
 * the chosen machine's own harnesses, profiles, models and sessions, and creates the session there.
 */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun NewSessionSheet(
    repo: ClanmanRepository,
    onDismiss: () -> Unit,
    onCreated: (hostId: String, Session) -> Unit,
    initialHostId: String? = null,
    initialWorkspace: String? = null,
) {
    val c = Clan.colors
    val scope = rememberCoroutineScope()
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val hosts by repo.hosts.collectAsState()
    val status by repo.hostStatus.collectAsState()
    val open by repo.currentHost.collectAsState()
    val templates by repo.templates.collectAsState()
    // Online machines only; the open machine stays listed until its status is known.
    val machines = hosts.filter { h ->
        val r = status[h.id]?.reachability
        r == HostReachability.Online || (h.id == open?.id && r == null) || (h.id == initialHostId && r == null)
    }
    var hostId by remember {
        mutableStateOf(
            initialHostId?.takeIf { id -> machines.any { it.id == id } }
                ?: open?.id?.takeIf { id -> machines.any { it.id == id } }
                ?: machines.firstOrNull()?.id,
        )
    }

    var setup by remember { mutableStateOf<MachineSetup?>(null) }
    var setupError by remember { mutableStateOf<String?>(null) }
    var loading by remember { mutableStateOf(false) }

    var workspace by remember { mutableStateOf(initialWorkspace.orEmpty()) }
    // Start from the synced New Session defaults (the last agent / profile / model launched).
    val defaults = remember { repo.settings.value }
    var harness by remember { mutableStateOf(defaults.newSessionHarness) }
    var profile by remember { mutableStateOf(defaults.newSessionProfile) }
    var model by remember { mutableStateOf(defaults.newSessionModel) }
    var name by remember { mutableStateOf("") }
    var useWorktree by remember { mutableStateOf(false) }
    var skipPermissions by remember { mutableStateOf(false) }
    var branch by remember { mutableStateOf("") }
    var prompt by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }

    LaunchedEffect(hostId) {
        val id = hostId ?: return@LaunchedEffect
        loading = true
        setupError = null
        setup = null
        repo.machineSetup(id)
            .onSuccess { st ->
                setup = st
                if (workspace.isBlank() && st.workspaces.isNotEmpty()) workspace = st.workspaces.first()
                val usable = st.harnesses.filter { it.available }
                if (st.harnesses.isNotEmpty() && st.harnesses.none { it.kind == harness && it.available }) {
                    harness = (usable.firstOrNull { it.kind == "claude" } ?: usable.firstOrNull())?.kind ?: "claude"
                    model = ""
                }
                if (profile != "native" && st.profiles.none { it.id == profile }) profile = "native"
            }
            .onFailure { setupError = "Couldn't load this computer's setup: ${it.message}" }
        loading = false
    }

    val recent = setup?.workspaces.orEmpty().take(6)
    val catalog: ModelCatalog? = setup?.models
    val agents = remember(setup) {
        val infos = setup?.harnesses.orEmpty()
        if (infos.isEmpty()) listOf("claude", "codex", "agy").map { it to null } else infos.map { it.kind to it }
    }
    val profiles = remember(setup) {
        listOf("native" to "Native") + setup?.profiles.orEmpty().filter { it.id != "native" }.map { it.id to it.name.ifBlank { it.id } }
    }
    val suggestions = remember(catalog, harness, profile) {
        val group = if (profile != "native") {
            catalog?.groups?.firstOrNull { it.profileId == profile }
        } else {
            catalog?.groups?.firstOrNull { it.isNative && it.harness == harness }
        }
        group?.models.orEmpty().take(8)
    }

    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = sheetState, containerColor = c.surface, scrimColor = c.scrim) {
        Column(
            Modifier
                .fillMaxWidth()
                .imePadding()
                .navigationBarsPadding()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 20.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Text("New session", style = ClanType.cardTitle, color = c.text)

            if (templates.isNotEmpty()) {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    SectionLabel("Templates")
                    Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        templates.forEach { tpl ->
                            val chipShape = RoundedCornerShape(50)
                            Row(
                                Modifier
                                    .clip(chipShape)
                                    .background(c.elevated)
                                    .border(1.dp, c.border, chipShape)
                                    .clickable {
                                        workspace = tpl.workspacePath
                                        harness = tpl.harness
                                        profile = tpl.profileId
                                        model = tpl.modelOverride
                                        useWorktree = tpl.useWorktree
                                        skipPermissions = tpl.skipPermissions
                                        prompt = tpl.initialPrompt
                                    }
                                    .padding(start = 10.dp, end = 6.dp, top = 6.dp, bottom = 6.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Text(tpl.name, color = c.text, fontSize = 12.sp, fontWeight = FontWeight.Medium)
                                Spacer(Modifier.width(4.dp))
                                Box(
                                    Modifier.size(18.dp).clip(CircleShape).clickable { repo.deleteTemplate(tpl.id) },
                                    contentAlignment = Alignment.Center,
                                ) {
                                    Icon(Icons.Outlined.Close, "Delete template", tint = c.textFaint, modifier = Modifier.size(12.dp))
                                }
                            }
                        }
                    }
                }
            }

            if (hosts.size > 1) {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    SectionLabel("Machine")
                    if (machines.isEmpty()) {
                        Text("No computer is online right now.", color = c.textFaint, style = ClanType.meta)
                    }
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        machines.forEach { h ->
                            SelectablePill(h.name, hostId == h.id, { if (!busy) hostId = h.id }, leading = { Dot(c.green) })
                        }
                    }
                }
            }
            if (loading) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    CircularProgressIndicator(color = c.accent, strokeWidth = 2.dp, modifier = Modifier.size(14.dp))
                    Spacer(Modifier.size(8.dp))
                    Text("Loading agents and folders…", color = c.textMuted, style = ClanType.meta)
                }
            }
            setupError?.let { Text(it, color = c.red, style = ClanType.meta) }

            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                SectionLabel("Workspace")
                ClanTextField(
                    value = workspace,
                    onValueChange = { workspace = it },
                    placeholder = "/Users/me/Projects/app",
                    mono = true,
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, autoCorrectEnabled = false),
                )
                if (recent.isNotEmpty()) {
                    Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        recent.forEach { path ->
                            SelectablePill(path.trimEnd('/').substringAfterLast('/'), workspace == path, { workspace = path })
                        }
                    }
                }
            }

            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                SectionLabel("Agent")
                FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    agents.forEach { (h, info) ->
                        SelectablePill(
                            info?.displayName?.ifBlank { null } ?: Harness.shortName(h),
                            harness == h,
                            { harness = h; model = "" },
                            enabled = info == null || info.available,
                            leading = if (info != null) {
                                {
                                    Dot(
                                        when {
                                            !info.available -> c.textFaint
                                            info.loggedIn -> c.green
                                            else -> c.yellow
                                        },
                                    )
                                }
                            } else {
                                null
                            },
                        )
                    }
                }
                agents.firstOrNull { it.first == harness }?.second?.let { info ->
                    if (info.available && !info.loggedIn) {
                        Text(
                            info.authSummary ?: "${info.displayName.ifBlank { Harness.shortName(harness) }} isn't logged in on this computer.",
                            color = c.yellow,
                            style = ClanType.label,
                        )
                    }
                }
            }

            if (profiles.size > 1) {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    SectionLabel("Profile")
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        profiles.forEach { (id, label) -> SelectablePill(label, profile == id, { profile = id }) }
                    }
                }
            }

            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                SectionLabel("Model")
                ClanTextField(
                    value = model,
                    onValueChange = { model = it },
                    placeholder = "Default",
                    mono = true,
                    keyboardOptions = KeyboardOptions(autoCorrectEnabled = false),
                )
                if (suggestions.isNotEmpty()) {
                    Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        suggestions.forEach { m -> SelectablePill(m, model == m, { model = if (model == m) "" else m }) }
                    }
                }
            }

            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                SectionLabel("Options")
                ClanTextField(value = name, onValueChange = { name = it }, placeholder = "Name (optional)")
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text("Use a git worktree", color = c.text, style = ClanType.body)
                        Text("Isolates the agent's changes on their own branch.", color = c.textFaint, style = ClanType.label)
                    }
                    ClanSwitch(useWorktree, { useWorktree = it })
                }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text("Dangerously skip permissions", modifier = Modifier.weight(1f), color = c.text, style = ClanType.body)
                    ClanSwitch(skipPermissions, { skipPermissions = it })
                }
                if (useWorktree) {
                    ClanTextField(value = branch, onValueChange = { branch = it }, placeholder = "Branch (optional)", mono = true)
                }
            }

            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                SectionLabel("Initial prompt")
                ClanTextField(
                    value = prompt,
                    onValueChange = { prompt = it },
                    placeholder = "What should the agent do first? (optional)",
                    singleLine = false,
                    minLines = 3,
                )
            }

            error?.let { Text(it, color = c.red, style = ClanType.meta) }

            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                ClanButton(
                    "Save template",
                    onClick = {
                        val ws = workspace.trim()
                        if (ws.isNotEmpty()) {
                            val label = name.trim().ifBlank {
                                "${ws.trimEnd('/').substringAfterLast('/')} · ${Harness.shortName(harness)}"
                            }
                            repo.saveTemplate(
                                SessionTemplate(
                                    id = UUID.randomUUID().toString(),
                                    name = label,
                                    workspacePath = ws,
                                    harness = harness,
                                    profileId = profile,
                                    modelOverride = model.trim(),
                                    useWorktree = useWorktree,
                                    skipPermissions = skipPermissions,
                                    initialPrompt = prompt.trim(),
                                ),
                            )
                        }
                    },
                    kind = ButtonKind.Ghost,
                    icon = Icons.Outlined.BookmarkBorder,
                    enabled = workspace.isNotBlank(),
                )
                Spacer(Modifier.weight(1f))
                if (busy) CircularProgressIndicator(color = c.accent, strokeWidth = 2.dp, modifier = Modifier.size(18.dp))
                ClanButton("Cancel", onDismiss, kind = ButtonKind.Ghost)
                ClanButton(
                    "Launch session",
                    kind = ButtonKind.Primary,
                    enabled = !busy && workspace.isNotBlank() && hostId != null,
                    onClick = {
                        busy = true
                        error = null
                        scope.launch {
                            val req = CreateSessionRequest(
                                name = name.trim().ifBlank { null },
                                workspacePath = workspace.trim(),
                                harness = harness,
                                profileId = profile,
                                modelOverride = model.trim().ifBlank { null },
                                useWorktree = useWorktree,
                                skipPermissions = skipPermissions,
                                worktreeBranch = branch.trim().ifBlank { null }.takeIf { useWorktree },
                                initialPrompt = prompt.trim().ifBlank { null },
                            )
                            val target = hostId ?: return@launch
                            repo.createSession(req, target)
                                .onSuccess {
                                    val m = model.trim()
                                    repo.updateSettings { setNewSessionDefaults(harness, profile, m) }
                                    onCreated(target, it)
                                }
                                .onFailure { error = it.message ?: "Couldn't start the session" }
                            busy = false
                        }
                    },
                )
            }
            Spacer(Modifier.size(16.dp))
        }
    }
}
