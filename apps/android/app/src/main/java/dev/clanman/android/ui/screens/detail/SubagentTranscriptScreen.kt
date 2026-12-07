package dev.clanman.android.ui.screens.detail

import android.content.ClipData
import android.content.ClipboardManager
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.material3.Text
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.clanman.android.data.model.ChatSnapshot
import dev.clanman.android.data.repo.ClanmanRepository
import dev.clanman.android.ui.components.ChatTranscript
import dev.clanman.android.ui.components.ClanIconButton
import dev.clanman.android.ui.theme.Clan
import kotlinx.coroutines.delay

/** Read-only subagent transcript, rendered with the same chat renderer. */
@Composable
fun SubagentTranscriptScreen(
    repo: ClanmanRepository,
    sessionId: String,
    agentId: String,
    title: String,
    onBack: () -> Unit,
) {
    val c = Clan.colors
    val settings by repo.settings.collectAsState()
    val context = LocalContext.current
    var snap by remember { mutableStateOf<ChatSnapshot?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    val startedAt = remember { System.currentTimeMillis() }
    val listState = rememberLazyListState()

    LaunchedEffect(sessionId, agentId) {
        while (true) {
            val api = repo.api()
            if (api != null) {
                runCatching { api.subagentChat(sessionId, agentId) }
                    .onSuccess { snap = it; error = null }
                    .onFailure { error = it.message }
            }
            delay(if (snap?.isWorking == true) 2_000 else 6_000)
        }
    }

    Column(Modifier.fillMaxSize().background(c.canvas).statusBarsPadding()) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 4.dp, vertical = 2.dp), verticalAlignment = Alignment.CenterVertically) {
            ClanIconButton(Icons.AutoMirrored.Outlined.ArrowBack, "Back", onBack)
            Text(title, color = c.text, fontSize = 15.sp, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        Box(Modifier.fillMaxWidth().height(1.dp).background(c.hairline))
        ChatTranscript(
            turns = snap?.turns.orEmpty(),
            listState = listState,
            settings = settings,
            isWorking = snap?.isWorking == true,
            workingSince = startedAt,
            workingSeed = agentId.hashCode(),
            onCopy = { text ->
                val cm = context.getSystemService(ClipboardManager::class.java)
                cm?.setPrimaryClip(ClipData.newPlainText("Clanman", text))
                repo.post("Copied")
            },
            contentPadding = PaddingValues(18.dp),
            modifier = Modifier.weight(1f).navigationBarsPadding(),
            empty = {
                Text(
                    error ?: if (snap == null) "Loading transcript…" else "No messages yet.",
                    color = c.textMuted,
                    textAlign = TextAlign.Center,
                    modifier = Modifier.fillMaxWidth().padding(top = 60.dp),
                )
            },
        )
    }
}
