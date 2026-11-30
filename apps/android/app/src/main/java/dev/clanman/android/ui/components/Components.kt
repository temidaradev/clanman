package dev.clanman.android.ui.components

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.AutoAwesome
import androidx.compose.material.icons.outlined.Code
import androidx.compose.material.icons.outlined.RocketLaunch
import androidx.compose.material.icons.outlined.SmartToy
import androidx.compose.material.icons.outlined.Terminal
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.clanman.android.data.model.SessionStatus
import dev.clanman.android.data.repo.HostReachability
import dev.clanman.android.ui.theme.Clan
import dev.clanman.android.ui.theme.ClanRadius
import dev.clanman.android.ui.theme.ClanType

// ---------------------------------------------------------------- Status

@Composable
fun statusColor(status: SessionStatus): Color {
    val c = Clan.colors
    return when (status) {
        SessionStatus.Running -> c.green
        is SessionStatus.NeedsAttention -> c.yellow
        SessionStatus.Starting -> c.accent
        is SessionStatus.Exited -> c.textFaint
        SessionStatus.Idle -> c.textMuted
        is SessionStatus.Unknown -> c.textFaint
    }
}

/** 7pt status dot; needs-attention dots get a soft 3pt yellow halo. */
@Composable
fun StatusDot(status: SessionStatus, size: Dp = 7.dp) {
    val color = statusColor(status)
    val halo = status is SessionStatus.NeedsAttention
    Box(Modifier.size(size + 6.dp), contentAlignment = Alignment.Center) {
        if (halo) Box(Modifier.size(size + 6.dp).clip(CircleShape).background(Clan.colors.yellowSoft))
        Box(Modifier.size(size).clip(CircleShape).background(color))
    }
}

@Composable
fun Dot(color: Color, size: Dp = 6.dp) {
    Box(Modifier.size(size).clip(CircleShape).background(color))
}

@Composable
fun reachabilityColor(r: HostReachability?): Color = when (r) {
    HostReachability.Online -> Clan.colors.green
    HostReachability.Unauthorized -> Clan.colors.yellow
    HostReachability.Offline -> Clan.colors.textFaint
    HostReachability.Unknown, null -> Clan.colors.border
}

fun harnessIcon(harness: String?): ImageVector = when (harness) {
    "claude" -> Icons.Outlined.AutoAwesome
    "codex" -> Icons.Outlined.Code
    "agy" -> Icons.Outlined.RocketLaunch
    null -> Icons.Outlined.SmartToy
    else -> Icons.Outlined.Terminal
}

// ---------------------------------------------------------------- Text bits

/** 11pt medium textFaint, Title Case, no all-caps. */
@Composable
fun SectionLabel(text: String, modifier: Modifier = Modifier, trailing: @Composable RowScope.() -> Unit = {}) {
    Row(modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Text(text, style = ClanType.label.copy(fontWeight = FontWeight.SemiBold), color = Clan.colors.textFaint)
        Spacer(Modifier.weight(1f))
        trailing()
    }
}

enum class BadgeTone { Accent, Green, Yellow, Red, Purple, Cyan, Neutral }

@Composable
fun Badge(text: String, tone: BadgeTone = BadgeTone.Neutral, pill: Boolean = false, mono: Boolean = false) {
    val c = Clan.colors
    val (bg, fg) = when (tone) {
        BadgeTone.Accent -> c.accentSoft to c.accent
        BadgeTone.Green -> c.greenSoft to c.green
        BadgeTone.Yellow -> c.yellowSoft to c.yellow
        BadgeTone.Red -> c.redSoft to c.red
        BadgeTone.Purple -> c.purpleSoft to c.purple
        BadgeTone.Cyan -> c.cyanSoft to c.cyan
        BadgeTone.Neutral -> c.elevated to c.textMuted
    }
    Text(
        text,
        style = ClanType.label.copy(fontFamily = if (mono) ClanType.mono else null),
        color = fg,
        maxLines = 1,
        modifier = Modifier
            .clip(if (pill) CircleShape else RoundedCornerShape(ClanRadius.control))
            .background(bg)
            .padding(horizontal = 7.dp, vertical = 2.dp),
    )
}

// ---------------------------------------------------------------- Buttons

enum class ButtonKind { Primary, Secondary, Ghost, Danger, Success }

@Composable
fun ClanButton(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    kind: ButtonKind = ButtonKind.Secondary,
    icon: ImageVector? = null,
    enabled: Boolean = true,
    height: Dp = 36.dp,
) {
    val c = Clan.colors
    val (bg, fg, outline) = when (kind) {
        ButtonKind.Primary -> Triple(c.accent, c.onAccent, Color.Transparent)
        ButtonKind.Secondary -> Triple(c.elevated, c.text, c.border)
        ButtonKind.Ghost -> Triple(Color.Transparent, c.textMuted, Color.Transparent)
        ButtonKind.Danger -> Triple(c.redSoft, c.red, Color.Transparent)
        ButtonKind.Success -> Triple(c.green, c.canvas, Color.Transparent)
    }
    val shape = RoundedCornerShape(ClanRadius.control)
    Row(
        modifier
            .heightIn(min = height)
            .clip(shape)
            .background(if (enabled) bg else bg.copy(alpha = bg.alpha * 0.5f))
            .border(1.dp, outline, shape)
            .clickable(enabled = enabled, onClick = onClick)
            .padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.Center,
    ) {
        val tint = if (enabled) fg else fg.copy(alpha = 0.5f)
        if (icon != null) {
            Icon(icon, null, tint = tint, modifier = Modifier.size(16.dp))
            Spacer(Modifier.width(6.dp))
        }
        Text(text, color = tint, style = TextStyle(fontSize = 13.sp, fontWeight = FontWeight.SemiBold), maxLines = 1)
    }
}

/** 36dp ghost icon button (28 on desktop; bigger touch target on phones). */
@Composable
fun ClanIconButton(
    icon: ImageVector,
    contentDescription: String?,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    active: Boolean = false,
    tint: Color = if (active) Clan.colors.text else Clan.colors.textMuted,
) {
    Box(
        modifier
            .size(40.dp)
            .clip(RoundedCornerShape(ClanRadius.control))
            .background(if (active) Clan.colors.elevated else Color.Transparent)
            .clickable(onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Icon(icon, contentDescription, tint = tint, modifier = Modifier.size(20.dp))
    }
}

// ---------------------------------------------------------------- Inputs

/** Text input: panel bg, borderStrong outline, accent when focused; label above in textMuted. */
@Composable
fun ClanTextField(
    value: String,
    onValueChange: (String) -> Unit,
    modifier: Modifier = Modifier,
    label: String? = null,
    placeholder: String = "",
    mono: Boolean = false,
    singleLine: Boolean = true,
    minLines: Int = 1,
    keyboardOptions: KeyboardOptions = KeyboardOptions.Default,
    visualTransformation: VisualTransformation = VisualTransformation.None,
    leading: (@Composable () -> Unit)? = null,
    trailing: (@Composable () -> Unit)? = null,
) {
    val c = Clan.colors
    var focused by remember { mutableStateOf(false) }
    Column(modifier) {
        if (label != null) {
            Text(label, style = ClanType.meta, color = c.textMuted, modifier = Modifier.padding(bottom = 6.dp))
        }
        val shape = RoundedCornerShape(ClanRadius.control)
        BasicTextField(
            value = value,
            onValueChange = onValueChange,
            singleLine = singleLine,
            minLines = minLines,
            keyboardOptions = keyboardOptions,
            visualTransformation = visualTransformation,
            cursorBrush = SolidColor(c.accent),
            textStyle = TextStyle(
                color = c.text,
                fontSize = 14.sp,
                fontFamily = if (mono) ClanType.mono else null,
            ),
            modifier = Modifier
                .fillMaxWidth()
                .onFocusChanged { focused = it.isFocused },
            decorationBox = { inner ->
                Row(
                    Modifier
                        .fillMaxWidth()
                        .heightIn(min = 42.dp)
                        .clip(shape)
                        .background(c.panel)
                        .border(1.dp, if (focused) c.accent else c.borderStrong, shape)
                        .padding(horizontal = 12.dp, vertical = 10.dp),
                    verticalAlignment = if (singleLine) Alignment.CenterVertically else Alignment.Top,
                ) {
                    if (leading != null) {
                        leading()
                        Spacer(Modifier.width(8.dp))
                    }
                    Box(Modifier.weight(1f)) {
                        if (value.isEmpty()) {
                            Text(
                                placeholder,
                                color = c.textFaint,
                                fontSize = 14.sp,
                                fontFamily = if (mono) ClanType.mono else null,
                                maxLines = if (singleLine) 1 else Int.MAX_VALUE,
                            )
                        }
                        inner()
                    }
                    if (trailing != null) {
                        Spacer(Modifier.width(8.dp))
                        trailing()
                    }
                }
            },
        )
    }
}

@Composable
fun ClanSwitch(checked: Boolean, onCheckedChange: (Boolean) -> Unit) {
    val c = Clan.colors
    Switch(
        checked = checked,
        onCheckedChange = onCheckedChange,
        colors = SwitchDefaults.colors(
            checkedThumbColor = c.onAccent,
            checkedTrackColor = c.accent,
            checkedBorderColor = c.accent,
            uncheckedThumbColor = c.textMuted,
            uncheckedTrackColor = c.panel,
            uncheckedBorderColor = c.borderStrong,
        ),
    )
}

// ---------------------------------------------------------------- Containers

/** Settings-style group: a section label + a panel box of rows separated by 50% hairlines. */
@Composable
fun SettingsGroup(
    title: String?,
    modifier: Modifier = Modifier,
    footer: String? = null,
    content: @Composable ColumnScope.() -> Unit,
) {
    val c = Clan.colors
    Column(modifier.fillMaxWidth()) {
        if (title != null) SectionLabel(title, Modifier.padding(start = 4.dp, bottom = 8.dp))
        val shape = RoundedCornerShape(ClanRadius.panelBox)
        Column(
            Modifier
                .fillMaxWidth()
                .clip(shape)
                .background(c.panel)
                .border(1.dp, c.cardOutline, shape),
            content = content,
        )
        if (footer != null) {
            Text(footer, style = ClanType.label, color = c.textFaint, modifier = Modifier.padding(start = 4.dp, top = 6.dp))
        }
    }
}

@Composable
fun SettingsRow(
    title: String,
    subtitle: String? = null,
    icon: ImageVector? = null,
    onClick: (() -> Unit)? = null,
    showDivider: Boolean = true,
    trailing: @Composable RowScope.() -> Unit = {},
) {
    val c = Clan.colors
    Column {
        Row(
            Modifier
                .fillMaxWidth()
                .heightIn(min = 50.dp)
                .then(if (onClick != null) Modifier.clickable(onClick = onClick) else Modifier)
                .padding(horizontal = 14.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (icon != null) {
                Icon(icon, null, tint = c.textMuted, modifier = Modifier.size(18.dp))
                Spacer(Modifier.width(12.dp))
            }
            Column(Modifier.weight(1f)) {
                Text(title, style = ClanType.body, color = c.text)
                if (subtitle != null) Text(subtitle, style = ClanType.label.copy(fontWeight = FontWeight.Normal), color = c.textFaint)
            }
            trailing()
        }
        if (showDivider) HorizontalDivider(color = c.hairline, thickness = 1.dp)
    }
}

/** Card: surface bg, 60% border outline, radius 12, padding 16 (20 on desktop). */
@Composable
fun ClanCard(modifier: Modifier = Modifier, padding: PaddingValues = PaddingValues(16.dp), content: @Composable ColumnScope.() -> Unit) {
    val shape = RoundedCornerShape(ClanRadius.card)
    Column(
        modifier
            .fillMaxWidth()
            .clip(shape)
            .background(Clan.colors.surface)
            .border(1.dp, Clan.colors.cardOutline, shape)
            .padding(padding),
        content = content,
    )
}

/** Centred icon in a borderless surface circle, title, description, optional primary action. */
@Composable
fun EmptyState(
    icon: ImageVector,
    title: String,
    description: String,
    modifier: Modifier = Modifier,
    action: (@Composable () -> Unit)? = null,
) {
    val c = Clan.colors
    Column(
        modifier.fillMaxWidth().padding(horizontal = 32.dp, vertical = 48.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Box(Modifier.size(56.dp).clip(CircleShape).background(c.surface), contentAlignment = Alignment.Center) {
            Icon(icon, null, tint = c.textFaint, modifier = Modifier.size(24.dp))
        }
        Spacer(Modifier.size(14.dp))
        Text(title, style = ClanType.cardTitle, color = c.text)
        Spacer(Modifier.size(6.dp))
        Text(
            description,
            style = ClanType.body,
            color = c.textMuted,
            textAlign = androidx.compose.ui.text.style.TextAlign.Center,
        )
        if (action != null) {
            Spacer(Modifier.size(16.dp))
            action()
        }
    }
}

/** Selectable pill used for agent / spinner / theme choices. Selected = elevated + text fg. */
@Composable
fun SelectablePill(text: String, selected: Boolean, onClick: () -> Unit, leading: (@Composable () -> Unit)? = null, enabled: Boolean = true) {
    val c = Clan.colors
    val shape = RoundedCornerShape(50)
    Row(
        Modifier
            .clip(shape)
            .background(if (selected) c.elevated else c.surface)
            .border(1.dp, if (selected) c.borderStrong else c.border, shape)
            .clickable(enabled = enabled, onClick = onClick)
            .padding(horizontal = 12.dp, vertical = 7.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (leading != null) {
            leading()
            Spacer(Modifier.width(6.dp))
        }
        Text(
            text,
            style = TextStyle(fontSize = 13.sp, fontWeight = FontWeight.Medium),
            color = when {
                !enabled -> c.textFaint
                selected -> c.text
                else -> c.textMuted
            },
        )
    }
}
