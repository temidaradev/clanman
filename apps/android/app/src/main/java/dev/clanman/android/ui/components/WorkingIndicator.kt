package dev.clanman.android.ui.components

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import kotlinx.coroutines.delay
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.clanman.android.data.repo.AppSettings
import dev.clanman.android.ui.theme.Clan
import dev.clanman.android.ui.theme.ClanType
import kotlin.math.PI
import kotlin.math.sin

/**
 * Claude-Code-style working indicator: `✻ Synthesizing… (12s)` with a dim `⎿ Tip: …` line.
 * When the agent's TUI reports its own spinner line (`activity`) and tip, they're mirrored
 * unless the user turned that off.
 */
@Composable
fun WorkingIndicator(
    startedAtMillis: Long,
    seed: Int,
    settings: AppSettings,
    modifier: Modifier = Modifier,
    activity: String? = null,
    agentTip: String? = null,
) {
    val c = Clan.colors
    var now by remember { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(Unit) {
        while (true) {
            now = System.currentTimeMillis()
            delay(120L)
        }
    }
    val elapsedMs = (now - startedAtMillis).coerceAtLeast(0)
    val elapsed = elapsedMs / 1000.0
    val frames = settings.spinner.frames
    val glyph = frames[((elapsedMs / 120) % frames.size).toInt()]
    val safeSeed = seed and Int.MAX_VALUE
    val verbs = settings.effectiveVerbs
    val verb = verbs[safeSeed % verbs.size]
    val pulse = (0.78 + 0.22 * (0.5 + 0.5 * sin(elapsed * PI))).toFloat()
    val mirrored = if (settings.mirrorAgentStatus) splitActivity(activity) else null
    val tip = (if (settings.mirrorAgentStatus) cleanTip(agentTip) else null)
        ?: if (settings.showTips && settings.tips.isNotEmpty()) {
            settings.tips[(safeSeed + (elapsed / settings.tipIntervalSecs.coerceAtLeast(1)).toInt()) % settings.tips.size]
        } else {
            null
        }
    val head = mirrored?.first ?: "$verb…"

    Column(
        modifier.semantics { contentDescription = "$head working" },
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(
                glyph,
                color = c.accent,
                style = ClanType.monoStyle(15).copy(fontWeight = FontWeight.SemiBold),
                modifier = Modifier.widthIn(min = 16.dp),
            )
            Text(
                head,
                color = c.accent.copy(alpha = pulse),
                fontSize = 15.sp,
                fontWeight = FontWeight.Medium,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            val tail = if (mirrored != null) mirrored.second else if (settings.showElapsed) "(${formatElapsed(elapsed.toLong())})" else null
            if (tail != null) {
                Text(tail, color = c.textFaint, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        if (tip != null) {
            Row(Modifier.padding(start = 4.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Text("⎿", color = c.textFaint, style = ClanType.monoStyle(12))
                AnimatedContent(tip, transitionSpec = { fadeIn() togetherWith fadeOut() }, label = "tip") { t ->
                    Text("Tip: $t", color = c.textFaint, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
        }
    }
}

/** Splits "Synthesizing… (33m 42s · ↓ 109.3k tokens)" into the verb and its parenthesised tail. */
fun splitActivity(activity: String?): Pair<String, String?>? {
    val raw = activity?.trim().orEmpty()
    if (raw.isEmpty()) return null
    val open = raw.indexOf('(')
    if (open > 0) {
        val head = raw.substring(0, open).trim()
        val tail = raw.substring(open).trim()
        if (head.isNotEmpty()) return head to tail.ifEmpty { null }
    }
    return raw to null
}

/** Drops a leading "⎿" / "Tip:" the TUI may include. */
fun cleanTip(raw: String?): String? {
    var s = raw?.trim().orEmpty()
    if (s.startsWith("⎿")) s = s.drop(1).trim()
    if (s.lowercase().startsWith("tip:")) s = s.drop(4).trim()
    return s.ifEmpty { null }
}
