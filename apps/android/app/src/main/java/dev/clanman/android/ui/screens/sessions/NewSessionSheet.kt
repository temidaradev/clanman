package dev.clanman.android.ui.screens.sessions

import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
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
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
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
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import dev.clanman.android.data.model.CreateSessionRequest
import dev.clanman.android.data.model.Harness
import dev.clanman.android.data.model.ModelCatalog
import dev.clanman.android.data.model.Session
import dev.clanman.android.data.repo.ClanmanRepository
import dev.clanman.android.ui.components.ButtonKind
import dev.clanman.android.ui.components.ClanButton
import dev.clanman.android.ui.components.ClanSwitch
import dev.clanman.android.ui.components.ClanTextField
import dev.clanman.android.ui.components.Dot
import dev.clanman.android.ui.components.SectionLabel
import dev.clanman.android.ui.components.SelectablePill
import dev.clanman.android.ui.theme.Clan
import dev.clanman.android.ui.theme.ClanType
import kotlinx.coroutines.launch

/** New session: workspace (+ recent chips), agent pills, model, worktree switch, initial prompt. */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun NewSessionSheet(repo: ClanmanRepository, onDismiss: () -> Unit, onCreated: (Session) -> Unit) {
    val c = Clan.colors
    val scope = rememberCoroutineScope()
    val sessions by repo.sessions.collectAsState()
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val recent = remember(sessions) {
        sessions.sortedByDescending { it.lastActivityAt }.map { it.workspacePath }.filter { it.isNotBlank() }.distinct().take(6)
    }
    var catalog by remember { mutableStateOf<ModelCatalog?>(null) }
    LaunchedEffect(Unit) { catalog = repo.models() }

    var workspace by remember { mutableStateOf(recent.firstOrNull() ?: "") }
    var harness by remember { mutableStateOf("claude") }
    var model by remember { mutableStateOf("") }
    var name by remember { mutableStateOf("") }
    var useWorktree by remember { mutableStateOf(false) }
    var branch by remember { mutableStateOf("") }
    var prompt by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }

    val agents = remember(catalog) {
        val fromCatalog = catalog?.groups?.filter { it.isNative }?.mapNotNull { g -> g.harness?.let { it to g.available } }.orEmpty()
        val base = listOf("claude", "codex", "agy")
        (fromCatalog.map { it.first } + base).distinct().map { h -> h to (fromCatalog.firstOrNull { it.first == h }?.second) }
    }
    val suggestions = remember(catalog, harness) {
        catalog?.groups?.firstOrNull { it.isNative && it.harness == harness }?.models.orEmpty().take(8)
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
                    agents.forEach { (h, available) ->
                        SelectablePill(
                            Harness.shortName(h),
                            harness == h,
                            { harness = h; model = "" },
                            leading = if (available != null) {
                                { Dot(if (available) c.green else c.textFaint) }
                            } else {
                                null
                            },
                        )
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

            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End), verticalAlignment = Alignment.CenterVertically) {
                if (busy) CircularProgressIndicator(color = c.accent, strokeWidth = 2.dp, modifier = Modifier.size(18.dp))
                ClanButton("Cancel", onDismiss, kind = ButtonKind.Ghost)
                ClanButton(
                    "Launch session",
                    kind = ButtonKind.Primary,
                    enabled = !busy && workspace.isNotBlank(),
                    onClick = {
                        busy = true
                        error = null
                        scope.launch {
                            val req = CreateSessionRequest(
                                name = name.trim().ifBlank { null },
                                workspacePath = workspace.trim(),
                                harness = harness,
                                profileId = "native",
                                modelOverride = model.trim().ifBlank { null },
                                useWorktree = useWorktree,
                                worktreeBranch = branch.trim().ifBlank { null }.takeIf { useWorktree },
                                initialPrompt = prompt.trim().ifBlank { null },
                            )
                            repo.createSession(req)
                                .onSuccess(onCreated)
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
