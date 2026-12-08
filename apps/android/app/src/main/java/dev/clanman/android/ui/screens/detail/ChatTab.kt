package dev.clanman.android.ui.screens.detail

import android.content.ClipData
import android.content.ClipboardManager
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.scrollBy
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ArrowDownward
import androidx.compose.material.icons.outlined.ArrowUpward
import androidx.compose.material.icons.outlined.AttachFile
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.Description
import androidx.compose.material.icons.outlined.Image
import androidx.compose.material.icons.outlined.KeyboardArrowDown
import androidx.compose.material.icons.outlined.KeyboardArrowUp
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material.icons.outlined.Stop
import androidx.compose.material.icons.outlined.WarningAmber
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.material3.OutlinedTextField
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.clanman.android.data.model.ChatInput
import dev.clanman.android.data.model.GitDiffSummary
import dev.clanman.android.data.model.Harness
import dev.clanman.android.data.model.PatchComment
import dev.clanman.android.data.model.Session
import dev.clanman.android.ui.components.ButtonKind
import dev.clanman.android.ui.components.ChatItem
import dev.clanman.android.ui.components.ChatTranscript
import dev.clanman.android.ui.components.ClanButton
import dev.clanman.android.ui.components.ClanIconButton
import dev.clanman.android.ui.components.ClanTextField
import dev.clanman.android.ui.components.HarnessGlyph
import dev.clanman.android.ui.components.ModelChip
import dev.clanman.android.ui.components.ModelPickerSheet
import dev.clanman.android.ui.components.SelectablePill
import dev.clanman.android.ui.components.rememberTranscriptExpansion
import dev.clanman.android.ui.theme.Clan
import dev.clanman.android.ui.theme.ClanRadius
import dev.clanman.android.ui.theme.ClanType
import kotlinx.coroutines.launch

private val StarterPrompts = listOf(
    "Explain codebase" to "Give me a high-level walkthrough of this repository's architecture and key entry points.",
    "Review git changes" to "Review the current uncommitted git diff for bugs, edge cases, or style issues.",
    "Run tests" to "Run the project's test suite and summarize any failures.",
    "Plan a change" to "Help me plan a change before editing any files. Let's start by exploring the relevant modules.",
)

@Composable
fun ChatTab(
    vm: SessionDetailViewModel,
    session: Session,
    onReviewChanges: () -> Unit = { vm.selectTab(DetailTab.Changes) },
) {
    val c = Clan.colors
    val chat by vm.chat.collectAsState()
    val error by vm.chatError.collectAsState()
    val pending by vm.pending.collectAsState()
    val settings by vm.repo.settings.collectAsState()
    val workingSince by vm.workingSince.collectAsState()
    val seed by vm.workingSeed.collectAsState()
    val draft by vm.draft.collectAsState()
    val catalog by vm.catalog.collectAsState()
    val catalogLoading by vm.catalogLoading.collectAsState()
    val attachments by vm.attachments.collectAsState()
    val sending by vm.sending.collectAsState()
    val diff by vm.diff.collectAsState()
    val patchComments by vm.patchComments.collectAsState()
    val cancelling by vm.cancelling.collectAsState()
    val findOpen by vm.findOpen.collectAsState()
    val findQuery by vm.findQuery.collectAsState()
    val findMatchIdx by vm.findMatchIdx.collectAsState()
    val shared by vm.repo.shareInbox.collectAsState()
    val context = LocalContext.current
    val resolver = context.contentResolver
    var showPicker by remember { mutableStateOf(false) }

    fun copyText(text: String) {
        val cm = context.getSystemService(ClipboardManager::class.java)
        cm?.setPrimaryClip(ClipData.newPlainText("Clanman", text))
        vm.repo.post("Copied")
    }

    // Images shared into the app ("Share → Clanman") land in the first chat opened.
    LaunchedEffect(shared) {
        if (shared.isNotEmpty()) {
            vm.addAttachments(resolver, shared)
            vm.repo.shareInbox.value = emptyList()
        }
    }
    val pickMedia = rememberLauncherForActivityResult(ActivityResultContracts.PickMultipleVisualMedia(10)) { uris ->
        if (uris.isNotEmpty()) vm.addAttachments(resolver, uris)
    }
    val pickFiles = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
        if (uris.isNotEmpty()) vm.addAttachments(resolver, uris)
    }
    val listState = rememberLazyListState()
    val scope = rememberCoroutineScope()
    val expansion = rememberTranscriptExpansion()

    val turns = chat?.turns.orEmpty()
    val isWorking = chat?.isWorking == true || pending.isNotEmpty()
    val chatItems = remember(turns) { ChatItem.build(turns) }
    val findQ = if (findOpen) findQuery.trim().lowercase() else ""
    val findMatches = remember(turns, findQ) {
        if (findQ.isEmpty()) emptyList()
        else turns.mapIndexedNotNull { idx, t ->
            if (t.content.lowercase().contains(findQ) || t.title?.lowercase()?.contains(findQ) == true) idx else null
        }
    }
    val activeFindPos = if (findMatches.isEmpty()) 0 else findMatchIdx.coerceIn(0, findMatches.lastIndex)
    val activeFindTurn = findMatches.getOrNull(activeFindPos)

    LaunchedEffect(activeFindTurn, findOpen) {
        val target = activeFindTurn ?: return@LaunchedEffect
        if (!findOpen) return@LaunchedEffect
        val itemPos = chatItems.indexOfFirst { item ->
            when (item) {
                is ChatItem.Turn -> item.index == target
                is ChatItem.ToolRun -> item.tools.any { it.first == target }
            }
        }
        if (itemPos >= 0) {
            listState.animateScrollToItem(itemPos)
        }
    }

    // ---- Auto-scroll only while the user is at the bottom.
    var stick by remember { mutableStateOf(true) }
    var didInitialScroll by remember { mutableStateOf(false) }
    LaunchedEffect(listState) {
        snapshotFlow { listState.isScrollInProgress }.collect { scrolling ->
            if (!scrolling) stick = !listState.canScrollForward
        }
    }
    LaunchedEffect(listState) {
        snapshotFlow { listState.canScrollForward }.collect { canForward ->
            if (listState.isScrollInProgress) stick = !canForward
        }
    }
    suspend fun scrollToEnd() {
        // Let the list lay out the new items first, so the item count is current.
        withFrameNanos { }
        val total = listState.layoutInfo.totalItemsCount
        if (total > 0) {
            listState.scrollToItem(total - 1)
            listState.scrollBy(100_000f)
        }
    }
    val lastLen = turns.lastOrNull()?.content?.length ?: 0
    LaunchedEffect(turns.size, lastLen, isWorking, pending.size, findOpen) {
        if (chat == null || findOpen) return@LaunchedEffect
        if (!didInitialScroll || stick) {
            scrollToEnd()
            didInitialScroll = true
        }
    }
    val showJump by remember { derivedStateOf { listState.canScrollForward && !stick } }

    Column(Modifier.fillMaxSize()) {
        AnimatedVisibility(findOpen) {
            Row(
                Modifier
                    .fillMaxWidth()
                    .background(c.panel)
                    .padding(horizontal = 10.dp, vertical = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                ClanTextField(
                    value = findQuery,
                    onValueChange = vm::setFindQuery,
                    placeholder = "Find in conversation…",
                    leading = { Icon(Icons.Outlined.Search, null, tint = c.textFaint, modifier = Modifier.size(16.dp)) },
                    modifier = Modifier.weight(1f),
                )
                val matchText = when {
                    findQ.isEmpty() -> ""
                    findMatches.isEmpty() -> "0/0"
                    else -> "${activeFindPos + 1}/${findMatches.size}"
                }
                if (matchText.isNotEmpty()) {
                    Text(
                        matchText,
                        color = if (findMatches.isNotEmpty()) c.accent else c.textFaint,
                        style = ClanType.monoStyle(11),
                        modifier = Modifier.padding(horizontal = 4.dp),
                    )
                }
                ClanIconButton(Icons.Outlined.KeyboardArrowUp, "Previous match", { vm.stepFindMatch(-1, findMatches.size) })
                ClanIconButton(Icons.Outlined.KeyboardArrowDown, "Next match", { vm.stepFindMatch(1, findMatches.size) })
                ClanIconButton(Icons.Outlined.Close, "Close find", vm::toggleFind)
            }
        }
        Box(Modifier.weight(1f).fillMaxWidth()) {
            // The synced chat text size scales the transcript's text (14 sp = the design default).
            val density = androidx.compose.ui.platform.LocalDensity.current
            val scaled = androidx.compose.ui.unit.Density(density.density, density.fontScale * settings.chatFontSize / 14f)
            androidx.compose.runtime.CompositionLocalProvider(androidx.compose.ui.platform.LocalDensity provides scaled) {
            ChatTranscript(
                turns = turns,
                listState = listState,
                settings = settings,
                isWorking = isWorking,
                workingSince = workingSince,
                workingSeed = seed,
                activity = chat?.activity,
                tip = chat?.tip,
                pending = pending,
                expansion = expansion,
                matchedTurns = findMatches.toSet(),
                activeMatchTurn = activeFindTurn,
                onCopy = ::copyText,
                contentPadding = PaddingValues(start = 18.dp, end = 18.dp, top = 16.dp, bottom = 16.dp),
                modifier = Modifier.fillMaxSize(),
                empty = {
                    ChatIntro(
                        session = session,
                        loading = chat == null && error == null,
                        error = error,
                        onPrompt = vm::updateDraft,
                    )
                },
            )
            }
            if (error != null && chat != null) {
                Text(
                    "Reconnecting… $error",
                    color = c.yellow,
                    fontSize = 11.sp,
                    modifier = Modifier
                        .align(Alignment.TopCenter)
                        .padding(top = 6.dp)
                        .clip(RoundedCornerShape(50))
                        .background(c.yellowSoft)
                        .padding(horizontal = 10.dp, vertical = 3.dp),
                )
            }
            if (showJump) {
                Box(
                    Modifier
                        .align(Alignment.BottomEnd)
                        .padding(14.dp)
                        .size(36.dp)
                        .shadow(8.dp, CircleShape)
                        .clip(CircleShape)
                        .background(c.elevated)
                        .clickable {
                            stick = true
                            scope.launch { scrollToEnd() }
                        },
                    contentAlignment = Alignment.Center,
                ) { Icon(Icons.Outlined.ArrowDownward, "Jump to latest", tint = c.text, modifier = Modifier.size(18.dp)) }
            }
        }

        val attention = session.needsAttention
        val input = attention?.input
        AnimatedVisibility(attention != null) {
            if (attention != null) ApprovalCard(
                reason = attention.reason,
                snippet = attention.promptSnippet,
                yesNo = attention.isYesNo,
                input = input,
                onReply = vm::respondToInput,
                onApprove = { vm.approve(true) },
                onDeny = { vm.approve(false) },
                onTerminal = { vm.selectTab(DetailTab.Terminal) },
            )
        }

        if (input == null) Composer(
            session = session,
            text = draft,
            attachments = attachments,
            patchComments = patchComments,
            diff = diff,
            isWorking = isWorking,
            cancelling = cancelling,
            sending = sending,
            onPickPhotos = { pickMedia.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) },
            onPickFiles = { pickFiles.launch(arrayOf("*/*")) },
            onRemoveAttachment = vm::removeAttachment,
            onRetryAttachment = { vm.retryAttachment(resolver, it) },
            onRemoveComment = vm::removePatchComment,
            onReviewChanges = onReviewChanges,
            onStop = vm::cancelTurn,
            onTextChange = vm::updateDraft,
            onSend = {
                vm.send {
                    stick = true
                    scope.launch { scrollToEnd() }
                }
            },
            onModel = {
                showPicker = true
                vm.loadCatalog(force = catalog == null)
            },
        )
    }

    if (showPicker) {
        ModelPickerSheet(
            session = session,
            catalog = catalog,
            loading = catalogLoading,
            onSelect = { req ->
                vm.selectModel(req)
                showPicker = false
            },
            onDismiss = { showPicker = false },
        )
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun ChatIntro(
    session: Session,
    loading: Boolean,
    error: String?,
    onPrompt: (String) -> Unit,
) {
    val c = Clan.colors
    Column(
        Modifier.fillMaxWidth().padding(top = 64.dp, start = 16.dp, end = 16.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        HarnessGlyph(session.harness)
        Text(
            when {
                loading -> "Loading transcript…"
                error != null -> "Couldn't load the chat"
                else -> "${Harness.displayName(session.harness)} is ready"
            },
            color = c.text,
            fontSize = 17.sp,
            fontWeight = FontWeight.Medium,
        )
        Text(
            error ?: "Ask for anything below. Switch agent or model from the chip in the composer, or open the Terminal tab to drive the raw tmux pane.",
            color = c.textMuted,
            fontSize = 14.sp,
            textAlign = TextAlign.Center,
        )
        if (!loading && error == null) {
            FlowRow(
                Modifier.padding(top = 10.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                StarterPrompts.forEach { (label, prompt) ->
                    SelectablePill(text = label, selected = false, onClick = { onPrompt(prompt) })
                }
            }
        }
    }
}

/** Above the composer: surface, yellow @ 30% outline, radius 16, soft shadow; Approve / Deny. */
@Composable
private fun ApprovalCard(
    reason: String,
    snippet: String,
    yesNo: Boolean,
    input: ChatInput?,
    onReply: suspend (String, String) -> Unit,
    onApprove: () -> Unit,
    onDeny: () -> Unit,
    onTerminal: () -> Unit,
) {
    val c = Clan.colors
    val shape = RoundedCornerShape(ClanRadius.approval)
    val scope = rememberCoroutineScope()
    var reply by remember(input?.id) { mutableStateOf("") }
    var replying by remember(input?.id) { mutableStateOf(false) }
    val send: (String) -> Unit = { answer ->
        if (input != null && !replying) {
            replying = true
            scope.launch {
                try {
                    onReply(input.id, answer)
                } finally {
                    replying = false
                }
            }
        }
    }
    Column(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 12.dp, vertical = 6.dp)
            .shadow(14.dp, shape, ambientColor = Color.Black.copy(alpha = 0.3f), spotColor = Color.Black.copy(alpha = 0.3f))
            .clip(shape)
            .background(c.surface)
            .border(1.dp, c.yellow.copy(alpha = 0.3f), shape)
            .heightIn(max = 320.dp)
            .verticalScroll(rememberScrollState())
            .padding(14.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Icon(Icons.Outlined.WarningAmber, null, tint = c.yellow, modifier = Modifier.size(16.dp))
            Spacer(Modifier.width(8.dp))
            Text(reason.ifBlank { "Needs your attention" }, color = c.text, fontSize = 14.sp, fontWeight = FontWeight.Medium)
        }
        if (snippet.isNotBlank()) {
            Text(
                snippet,
                color = c.textMuted,
                fontSize = 13.sp,
                modifier = Modifier.padding(top = 6.dp),
            )
        }
        if (input != null) {
            val choiceKind: (String, String) -> ButtonKind = { id, label ->
                val lowId = id.trim().lowercase()
                val lowLabel = label.trim().lowercase()
                when {
                    lowId in setOf("y", "yes", "allow", "approve", "ok") ||
                        lowLabel.startsWith("approve") || lowLabel.startsWith("allow") || lowLabel == "yes" -> ButtonKind.Success
                    lowId in setOf("n", "no", "deny", "reject", "cancel") ||
                        lowLabel.startsWith("deny") || lowLabel.startsWith("reject") || lowLabel == "no" -> ButtonKind.Danger
                    else -> ButtonKind.Secondary
                }
            }
            Column(Modifier.padding(top = 12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                if (input.choices.size == 2 && !input.acceptsText) {
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        input.choices.forEach { choice ->
                            ClanButton(
                                choice.label,
                                { send(choice.id) },
                                modifier = Modifier.weight(1f),
                                enabled = !replying,
                                kind = choiceKind(choice.id, choice.label),
                            )
                        }
                    }
                } else {
                    input.choices.forEach { choice ->
                        ClanButton(
                            choice.label,
                            { send(choice.id) },
                            modifier = Modifier.fillMaxWidth(),
                            enabled = !replying,
                            kind = choiceKind(choice.id, choice.label),
                        )
                    }
                }
                if (input.acceptsText) {
                    OutlinedTextField(
                        reply, { reply = it }, label = { Text("Reply to harness") }, singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                        visualTransformation = if (input.secret) PasswordVisualTransformation() else VisualTransformation.None,
                    )
                    ClanButton("Reply", { send(reply.trim()) }, enabled = !replying && reply.isNotBlank(), kind = ButtonKind.Primary)
                }
            }
        } else Row(Modifier.padding(top = 12.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            if (yesNo) {
                ClanButton("Approve", onApprove, kind = ButtonKind.Success)
                ClanButton("Deny", onDeny, kind = ButtonKind.Danger)
            } else {
                ClanButton("Open terminal", onTerminal, kind = ButtonKind.Secondary)
            }
        }
    }
}

/**
 * Floating composer: surface, radius 20, no border at rest; attachment chips, paperclip,
 * model chip + round send button. Send waits for uploads still in flight.
 */
@Composable
private fun Composer(
    session: Session,
    text: String,
    attachments: List<PendingAttachment>,
    patchComments: List<PatchComment>,
    diff: GitDiffSummary?,
    isWorking: Boolean,
    cancelling: Boolean,
    sending: Boolean,
    onPickPhotos: () -> Unit,
    onPickFiles: () -> Unit,
    onRemoveAttachment: (String) -> Unit,
    onRetryAttachment: (String) -> Unit,
    onRemoveComment: (String) -> Unit,
    onReviewChanges: () -> Unit,
    onStop: () -> Unit,
    onTextChange: (String) -> Unit,
    onSend: () -> Unit,
    onModel: () -> Unit,
) {
    val c = Clan.colors
    val haptic = LocalHapticFeedback.current
    var focused by remember { mutableStateOf(false) }
    var attachMenu by remember { mutableStateOf(false) }
    val failed = attachments.any { it.state == UploadState.Failed }
    val canSend = (text.isNotBlank() || attachments.isNotEmpty() || patchComments.isNotEmpty()) && !sending && !failed
    val shape = RoundedCornerShape(ClanRadius.composer)
    Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
        Column(
            Modifier
                .widthIn(max = 760.dp)
                .fillMaxWidth()
                .padding(start = 10.dp, end = 10.dp, top = 4.dp, bottom = 10.dp)
                .shadow(if (focused) 18.dp else 10.dp, shape, ambientColor = Color.Black.copy(alpha = 0.3f), spotColor = Color.Black.copy(alpha = 0.3f))
                .clip(shape)
                .background(c.surface)
                .border(1.dp, if (focused) c.borderStrong else Color.Transparent, shape),
        ) {
            if (diff != null && diff.isGitRepo && diff.files.isNotEmpty()) {
                val ins = diff.files.sumOf { it.insertions }
                val del = diff.files.sumOf { it.deletions }
                val count = diff.files.size
                Row(
                    Modifier
                        .fillMaxWidth()
                        .clickable(onClick = onReviewChanges)
                        .padding(horizontal = 16.dp, vertical = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        "$count ${if (count == 1) "file" else "files"} modified",
                        color = c.textMuted,
                        fontSize = 12.sp,
                        fontWeight = FontWeight.Medium,
                    )
                    if (ins > 0) {
                        Spacer(Modifier.width(6.dp))
                        Text("+$ins", color = c.green, style = ClanType.monoStyle(11))
                    }
                    if (del > 0) {
                        Spacer(Modifier.width(4.dp))
                        Text("−$del", color = c.red, style = ClanType.monoStyle(11))
                    }
                    Spacer(Modifier.weight(1f))
                    Text("Review →", color = c.accent, fontSize = 12.sp, fontWeight = FontWeight.Medium)
                }
                Box(Modifier.fillMaxWidth().height(1.dp).background(c.hairline))
            }
            if (patchComments.isNotEmpty()) {
                Row(
                    Modifier
                        .fillMaxWidth()
                        .horizontalScroll(rememberScrollState())
                        .padding(start = 12.dp, end = 12.dp, top = 8.dp),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    patchComments.forEach { pc ->
                        val chipShape = RoundedCornerShape(ClanRadius.control)
                        Row(
                            Modifier
                                .clip(chipShape)
                                .background(c.accentSoft)
                                .border(1.dp, c.accentLine, chipShape)
                                .padding(start = 8.dp, end = 4.dp, top = 4.dp, bottom = 4.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Text(
                                "${pc.file.substringAfterLast('/')}:${pc.line}",
                                color = c.accent,
                                style = ClanType.monoStyle(11).copy(fontWeight = FontWeight.Medium),
                                maxLines = 1,
                            )
                            Spacer(Modifier.width(5.dp))
                            Text(
                                pc.text,
                                color = c.text,
                                fontSize = 11.sp,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                                modifier = Modifier.widthIn(max = 140.dp),
                            )
                            Spacer(Modifier.width(4.dp))
                            Box(
                                Modifier
                                    .size(20.dp)
                                    .clip(CircleShape)
                                    .clickable { onRemoveComment(pc.id) },
                                contentAlignment = Alignment.Center,
                            ) {
                                Icon(Icons.Outlined.Close, "Remove comment", tint = c.textMuted, modifier = Modifier.size(13.dp))
                            }
                        }
                    }
                }
            }
            if (attachments.isNotEmpty()) PendingAttachmentsRow(attachments, onRemoveAttachment, onRetryAttachment)
            BasicTextField(
                value = text,
                onValueChange = onTextChange,
                textStyle = TextStyle(color = c.text, fontSize = 15.sp, lineHeight = 21.sp),
                cursorBrush = SolidColor(c.accent),
                minLines = 1,
                maxLines = 8,
                modifier = Modifier
                    .fillMaxWidth()
                    .heightIn(min = 44.dp)
                    .onFocusChanged { focused = it.isFocused }
                    .padding(start = 16.dp, end = 16.dp, top = 14.dp, bottom = 6.dp),
                decorationBox = { inner ->
                    Box {
                        if (text.isEmpty()) Text("Ask ${Harness.shortName(session.harness)} anything…", color = c.textFaint, fontSize = 15.sp)
                        inner()
                    }
                },
            )
            Row(Modifier.fillMaxWidth().padding(start = 6.dp, end = 8.dp, bottom = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                Box {
                    Box(
                        Modifier.size(40.dp).clip(CircleShape).clickable { attachMenu = true },
                        contentAlignment = Alignment.Center,
                    ) { Icon(Icons.Outlined.AttachFile, "Attach", tint = c.textMuted, modifier = Modifier.size(19.dp)) }
                    DropdownMenu(expanded = attachMenu, onDismissRequest = { attachMenu = false }, containerColor = c.surface) {
                        DropdownMenuItem(
                            text = { Text("Photos", color = c.text) },
                            leadingIcon = { Icon(Icons.Outlined.Image, null, tint = c.textMuted) },
                            onClick = { attachMenu = false; onPickPhotos() },
                        )
                        DropdownMenuItem(
                            text = { Text("Files", color = c.text) },
                            leadingIcon = { Icon(Icons.Outlined.Description, null, tint = c.textMuted) },
                            onClick = { attachMenu = false; onPickFiles() },
                        )
                    }
                }
                Box(Modifier.weight(1f)) { ModelChip(session, onModel) }
                if (isWorking) {
                    Box(
                        Modifier
                            .padding(end = 6.dp)
                            .size(40.dp)
                            .clip(CircleShape)
                            .background(c.redSoft)
                            .clickable(enabled = !cancelling) {
                                haptic.performHapticFeedback(HapticFeedbackType.LongPress)
                                onStop()
                            },
                        contentAlignment = Alignment.Center,
                    ) {
                        if (cancelling) {
                            CircularProgressIndicator(color = c.red, strokeWidth = 2.dp, modifier = Modifier.size(16.dp))
                        } else {
                            Icon(Icons.Outlined.Stop, "Stop turn", tint = c.red, modifier = Modifier.size(18.dp))
                        }
                    }
                }
                Box(
                    Modifier
                        .size(40.dp)
                        .clip(CircleShape)
                        .background(if (canSend) c.accent else c.elevated)
                        .clickable(enabled = canSend, onClick = onSend),
                    contentAlignment = Alignment.Center,
                ) {
                    if (sending) {
                        // Waiting for uploads (or the daemon) before the prompt goes out.
                        CircularProgressIndicator(color = c.textMuted, strokeWidth = 2.dp, modifier = Modifier.size(16.dp))
                    } else {
                        Icon(
                            Icons.Outlined.ArrowUpward,
                            "Send",
                            tint = if (canSend) c.onAccent else c.textFaint,
                            modifier = Modifier.size(18.dp),
                        )
                    }
                }
            }
        }
    }
}
