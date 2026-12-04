package dev.clanman.android.ui.terminal

import android.annotation.SuppressLint
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Typeface
import android.os.SystemClock
import android.text.InputType
import android.util.TypedValue
import android.view.GestureDetector
import android.view.HapticFeedbackConstants
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.ScaleGestureDetector
import android.view.View
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputMethodManager
import android.widget.OverScroller
import com.termux.terminal.KeyHandler
import com.termux.terminal.TerminalColors
import com.termux.terminal.TerminalEmulator
import com.termux.terminal.TerminalOutput
import com.termux.terminal.TerminalSession
import com.termux.terminal.TerminalSessionClient
import com.termux.terminal.TextStyle
import com.termux.view.TerminalRenderer
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/** A sticky modifier on the key row: off, armed for the next key, or locked on. */
enum class ModState { Off, Once, Locked }

/**
 * A remote terminal: Termux's xterm-compatible [TerminalEmulator] (UTF-8, SGR / 256 / true
 * colour, cursor movement, erase, scroll regions, alternate screen) fed by the daemon's PTY
 * WebSocket, drawn with Termux's [TerminalRenderer]. No local process is spawned.
 *
 * Touch: tap shows the keyboard; vertical drags and flings send SGR wheel reports
 * (`ESC[<64;1;1M` up / `ESC[<65;1;1M` down) so tmux scrolls its own history; pinch zooms the
 * font; long-press then drag selects text.
 */
@SuppressLint("ViewConstructor")
class TerminalSurfaceView(context: Context) : View(context) {

    /** Bytes the user (or the emulator, e.g. cursor reports) wants to send to the PTY. */
    var output: ((ByteArray) -> Unit)? = null
    /** Called with (cols, rows) whenever the grid size changes. */
    var onResize: ((Int, Int) -> Unit)? = null
    /** Sticky Ctrl / Alt changed (for the key row highlight). */
    var onModifiersChanged: ((ctrl: ModState, alt: ModState) -> Unit)? = null
    /** Pinch zoom changed the font size; [commit] is true once the gesture ends. */
    var onFontSizeChanged: ((sp: Int, commit: Boolean) -> Unit)? = null
    /** A selection appeared (true) or was cleared (false). */
    var onSelectionChanged: ((Boolean) -> Unit)? = null

    var ctrl: ModState = ModState.Off
        private set
    var alt: ModState = ModState.Off
        private set
    private var ctrlTapAt = 0L
    private var altTapAt = 0L

    var fontSizeSp: Int = 13
        private set
    private var renderer = makeRenderer(fontSizeSp)
    private var backgroundColor = 0xFF0F1014.toInt()
    private var accentColor = 0xFF7AA2F7.toInt()

    private val terminalOutput = object : TerminalOutput() {
        override fun write(data: ByteArray, offset: Int, count: Int) {
            output?.invoke(data.copyOfRange(offset, offset + count))
        }
        override fun titleChanged(oldTitle: String?, newTitle: String?) = Unit
        override fun onCopyTextToClipboard(text: String?) {
            // OSC 52 from the remote side (e.g. tmux set-clipboard): honour it.
            if (!text.isNullOrEmpty()) post { copyToClipboard(text) }
        }
        override fun onPasteTextFromClipboard() = Unit
        override fun onBell() = Unit
        override fun onColorsChanged() = invalidate()
    }

    private val sessionClient = object : TerminalSessionClient {
        override fun onTextChanged(changedSession: TerminalSession) = Unit
        override fun onTitleChanged(changedSession: TerminalSession) = Unit
        override fun onSessionFinished(finishedSession: TerminalSession) = Unit
        override fun onCopyTextToClipboard(session: TerminalSession, text: String?) = Unit
        override fun onPasteTextFromClipboard(session: TerminalSession?) = Unit
        override fun onBell(session: TerminalSession) = Unit
        override fun onColorsChanged(session: TerminalSession) = Unit
        override fun onTerminalCursorStateChange(state: Boolean) = Unit
        override fun getTerminalCursorStyle(): Int = TerminalEmulator.TERMINAL_CURSOR_STYLE_BLOCK
        override fun logError(tag: String?, message: String?) = Unit
        override fun logWarn(tag: String?, message: String?) = Unit
        override fun logInfo(tag: String?, message: String?) = Unit
        override fun logDebug(tag: String?, message: String?) = Unit
        override fun logVerbose(tag: String?, message: String?) = Unit
        override fun logStackTraceWithMessage(tag: String?, message: String?, e: Exception?) = Unit
        override fun logStackTrace(tag: String?, e: Exception?) = Unit
    }

    val emulator = TerminalEmulator(terminalOutput, 80, 24, 2000, sessionClient)

    // ---------------------------------------------------------------- Touch state

    private var scrollRemainder = 0f
    private var topRow = 0
    private val scroller = OverScroller(context)
    private var flingLastY = 0
    private var scaling = false
    private var scaleStartSize = fontSizeSp
    private var scaleAccum = 1f

    private var selecting = false
    private var selAnchor: Pair<Int, Int>? = null // (col, row)
    private var selHead: Pair<Int, Int>? = null
    val hasSelection: Boolean get() = selAnchor != null && selHead != null

    /** Text being composed by the IME (shown at the cursor until it's committed). */
    private var composing = ""
    private val backgroundPaint = Paint()
    private val composePaint =Paint(Paint.ANTI_ALIAS_FLAG).apply { typeface = Typeface.MONOSPACE }

    private val scaleDetector = ScaleGestureDetector(context, object : ScaleGestureDetector.SimpleOnScaleGestureListener() {
        override fun onScaleBegin(detector: ScaleGestureDetector): Boolean {
            scaling = true
            stopFling()
            scaleStartSize = fontSizeSp
            scaleAccum = 1f
            return true
        }

        override fun onScale(detector: ScaleGestureDetector): Boolean {
            scaleAccum *= detector.scaleFactor
            val target = (scaleStartSize * scaleAccum).roundToInt().coerceIn(MIN_FONT, MAX_FONT)
            if (target != fontSizeSp) {
                setFontSize(target)
                onFontSizeChanged?.invoke(target, false)
            }
            return true
        }

        override fun onScaleEnd(detector: ScaleGestureDetector) {
            onFontSizeChanged?.invoke(fontSizeSp, true)
        }
    })

    private val gestures = GestureDetector(context, object : GestureDetector.SimpleOnGestureListener() {
        override fun onDown(e: MotionEvent): Boolean {
            stopFling()
            scrollRemainder = 0f
            return true
        }

        override fun onSingleTapUp(e: MotionEvent): Boolean {
            if (scaling) return true
            if (hasSelection) clearSelection() else showKeyboard()
            return true
        }

        override fun onScroll(e1: MotionEvent?, e2: MotionEvent, distanceX: Float, distanceY: Float): Boolean {
            if (scaling || selecting || e2.pointerCount > 1) return false
            if (abs(distanceY) < abs(distanceX)) return false
            wheel(distanceY, maxEvents = Int.MAX_VALUE)
            return true
        }

        override fun onFling(e1: MotionEvent?, e2: MotionEvent, velocityX: Float, velocityY: Float): Boolean {
            if (scaling || selecting || abs(velocityY) < abs(velocityX)) return false
            startFling(velocityY)
            return true
        }

        override fun onLongPress(e: MotionEvent) {
            if (scaling) return
            val cell = cellAt(e.x, e.y)
            selecting = true
            selAnchor = cell
            selHead = cell
            performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
            invalidate()
        }
    })

    private val flingStep = object : Runnable {
        override fun run() {
            if (!scroller.computeScrollOffset()) return
            val y = scroller.currY
            val dy = y - flingLastY
            flingLastY = y
            // A downward fling (positive velocity) reveals older output, like dragging down.
            wheel(-dy.toFloat(), maxEvents = 3)
            if (!scroller.isFinished) postOnAnimation(this)
        }
    }

    init {
        isFocusable = true
        isFocusableInTouchMode = true
        // The screen stays awake while a terminal is on screen.
        keepScreenOn = true
        isHapticFeedbackEnabled = true
    }

    private fun makeRenderer(sp: Int): TerminalRenderer {
        val px = TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_SP, sp.toFloat(), resources.displayMetrics).roundToInt()
        return TerminalRenderer(max(4, px), Typeface.MONOSPACE)
    }

    /** Sets the font size (sp) and re-fits the grid to the view. */
    fun setFontSize(sp: Int) {
        val v = sp.coerceIn(MIN_FONT, MAX_FONT)
        if (v == fontSizeSp) return
        fontSizeSp = v
        renderer = makeRenderer(v)
        fitGrid(width, height)
        invalidate()
    }

    private fun cellAt(x: Float, y: Float): Pair<Int, Int> {
        val col = (x / renderer.fontWidth).toInt().coerceIn(0, emulator.mColumns - 1)
        val row = (y / renderer.fontLineSpacing).toInt().coerceIn(0, emulator.mRows - 1)
        return col to row
    }

    /** Turns finger travel into either local Termux scrollback (plain shell) or SGR wheel reports (tmux / mouse-tracking TUIs). */
    private fun wheel(distanceY: Float, maxEvents: Int) {
        val useLocalScrollback = !emulator.isMouseTrackingActive && !emulator.isAlternateBufferActive
        if (useLocalScrollback) {
            scrollRemainder += distanceY
            val lineH = renderer.fontLineSpacing.toFloat().coerceAtLeast(1f)
            val lines = (scrollRemainder / lineH).toInt()
            if (lines != 0) {
                scrollRemainder -= lines * lineH
                val minTop = -emulator.screen.activeTranscriptRows
                topRow = (topRow + lines).coerceIn(minTop, 0)
                invalidate()
            }
            return
        }
        scrollRemainder += distanceY
        val step = (renderer.fontLineSpacing * WHEEL_STEP_LINES).coerceAtLeast(1f)
        var sent = 0
        while (abs(scrollRemainder) >= step && sent < maxEvents) {
            // Finger moving down (negative distance) reveals older output: wheel up.
            val up = scrollRemainder < 0
            send(if (up) WHEEL_UP else WHEEL_DOWN)
            scrollRemainder += if (up) step else -step
            sent++
        }
        if (sent >= maxEvents) scrollRemainder = scrollRemainder.coerceIn(-step, step)
    }

    private fun startFling(velocityY: Float) {
        scroller.forceFinished(true)
        flingLastY = 0
        scroller.fling(0, 0, 0, velocityY.toInt(), 0, 0, Int.MIN_VALUE / 2, Int.MAX_VALUE / 2)
        postOnAnimation(flingStep)
    }

    private fun stopFling() {
        if (!scroller.isFinished) scroller.forceFinished(true)
        removeCallbacks(flingStep)
    }

    /**
     * Maps the 16 ANSI colours onto theme tokens; [ansi] holds 16 ARGB ints (0–7 normal,
     * 8–15 bright). Also sets default foreground / background / cursor.
     */
    fun setPalette(ansi: IntArray, foreground: Int, background: Int, cursor: Int) {
        backgroundColor = background
        accentColor = cursor
        fun apply(target: IntArray) {
            for (i in 0 until 16) target[i] = ansi[i]
            target[TextStyle.COLOR_INDEX_FOREGROUND] = foreground
            target[TextStyle.COLOR_INDEX_BACKGROUND] = background
            target[TextStyle.COLOR_INDEX_CURSOR] = cursor
        }
        // The static scheme is what `reset()` / OSC 104 restore to.
        apply(TerminalColors.COLOR_SCHEME.mDefaultColors)
        apply(emulator.mColors.mCurrentColors)
        invalidate()
    }

    /** Must be called on the main thread. */
    fun feed(bytes: ByteArray) {
        emulator.append(bytes, bytes.size)
        invalidate()
    }

    fun send(text: String) = output?.invoke(text.toByteArray(Charsets.UTF_8))

    // ---------------------------------------------------------------- Modifiers

    /** Key-row tap on Ctrl / Alt: off → once; a second tap within 350 ms locks; tap again to release. */
    fun tapModifier(isCtrl: Boolean) {
        val now = SystemClock.uptimeMillis()
        val state = if (isCtrl) ctrl else alt
        val last = if (isCtrl) ctrlTapAt else altTapAt
        val next = when (state) {
            ModState.Off -> ModState.Once
            ModState.Once -> if (now - last < DOUBLE_TAP_MS) ModState.Locked else ModState.Off
            ModState.Locked -> ModState.Off
        }
        if (isCtrl) {
            ctrl = next
            ctrlTapAt = now
        } else {
            alt = next
            altTapAt = now
        }
        onModifiersChanged?.invoke(ctrl, alt)
    }

    private fun consumeModifiers() {
        val c = if (ctrl == ModState.Once) ModState.Off else ctrl
        val a = if (alt == ModState.Once) ModState.Off else alt
        if (c != ctrl || a != alt) {
            ctrl = c
            alt = a
            onModifiersChanged?.invoke(ctrl, alt)
        }
    }

    private fun keyMode(extraCtrl: Boolean = false, extraAlt: Boolean = false, shift: Boolean = false): Int {
        var m = 0
        if (ctrl != ModState.Off || extraCtrl) m = m or KeyHandler.KEYMOD_CTRL
        if (alt != ModState.Off || extraAlt) m = m or KeyHandler.KEYMOD_ALT
        if (shift) m = m or KeyHandler.KEYMOD_SHIFT
        return m
    }

    /** Sends a special key (arrows, Home, PgUp, Esc, Tab, …) with any sticky modifiers applied. */
    fun sendKeyCode(keyCode: Int, extraCtrl: Boolean = false, extraAlt: Boolean = false, shift: Boolean = false): Boolean {
        val code = KeyHandler.getCode(
            keyCode,
            keyMode(extraCtrl, extraAlt, shift),
            emulator.isCursorKeysApplicationMode,
            emulator.isKeypadApplicationMode,
        ) ?: return false
        send(code)
        consumeModifiers()
        return true
    }

    /** Sends typed text, applying sticky Ctrl / Alt to its first character. */
    fun sendTyped(text: String, extraCtrl: Boolean = false, extraAlt: Boolean = false) {
        if (text.isEmpty()) return
        var t = text.replace("\r\n", "\r").replace("\n", "\r")
        val useCtrl = ctrl != ModState.Off || extraCtrl
        val useAlt = alt != ModState.Off || extraAlt
        if (useCtrl) {
            val code = ctrlCode(t[0])
            if (code >= 0) t = code.toChar() + t.substring(1)
        }
        if (useAlt) t = "\u001b" + t
        send(t)
        consumeModifiers()
    }

    private fun ctrlCode(ch: Char): Int = when (ch) {
        in 'a'..'z' -> ch.code - 'a'.code + 1
        in 'A'..'Z' -> ch.code - 'A'.code + 1
        ' ', '@', '2' -> 0
        '[', '3' -> 27
        '\\', '4' -> 28
        ']', '5' -> 29
        '^', '6' -> 30
        '_', '7', '/', '-' -> 31
        '?', '8' -> 127
        else -> -1
    }

    // ---------------------------------------------------------------- Clipboard / selection

    /** Pastes [text] (bracketed when the remote app asked for it). */
    fun paste(text: String) {
        if (text.isEmpty()) return
        emulator.paste(text)
    }

    fun pasteClipboard(): Boolean {
        val cm = context.getSystemService(ClipboardManager::class.java) ?: return false
        val text = cm.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(context)?.toString()
        if (text.isNullOrEmpty()) return false
        paste(text)
        return true
    }

    fun selectedText(): String? {
        val (a, b) = orderedSelection() ?: return null
        return emulator.getSelectedText(a.first, a.second, b.first, b.second)?.trimEnd()
    }

    fun copySelection(): Boolean {
        val text = selectedText()?.takeIf { it.isNotEmpty() } ?: return false
        copyToClipboard(text)
        clearSelection()
        return true
    }

    private fun copyToClipboard(text: String) {
        context.getSystemService(ClipboardManager::class.java)?.setPrimaryClip(ClipData.newPlainText("Terminal", text))
    }

    /** Selects the whole visible screen. */
    fun selectAll() {
        selecting = false
        selAnchor = 0 to 0
        selHead = (emulator.mColumns - 1) to (emulator.mRows - 1)
        onSelectionChanged?.invoke(true)
        invalidate()
    }

    fun clearSelection() {
        val had = hasSelection
        selecting = false
        selAnchor = null
        selHead = null
        if (had) onSelectionChanged?.invoke(false)
        invalidate()
    }

    /** (start, end) in reading order, as (col, row) pairs. */
    private fun orderedSelection(): Pair<Pair<Int, Int>, Pair<Int, Int>>? {
        val a = selAnchor ?: return null
        val b = selHead ?: return null
        return if (a.second < b.second || (a.second == b.second && a.first <= b.first)) a to b else b to a
    }

    // ---------------------------------------------------------------- Layout / drawing

    fun showKeyboard() {
        requestFocus()
        val imm = context.getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager
        imm.showSoftInput(this, 0)
    }

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        super.onSizeChanged(w, h, oldw, oldh)
        fitGrid(w, h)
        invalidate()
    }

    private fun fitGrid(w: Int, h: Int) {
        if (w <= 0 || h <= 0) return
        val cols = max(4, (w / renderer.fontWidth).toInt())
        val rows = max(2, h / renderer.fontLineSpacing)
        if (cols != emulator.mColumns || rows != emulator.mRows) {
            emulator.resize(cols, rows)
            if (hasSelection) clearSelection()
        }
        onResize?.invoke(cols, rows)
    }

    /** Re-announces the current grid (e.g. after a reconnect). */
    fun currentSize(): Pair<Int, Int> = emulator.mColumns to emulator.mRows

    override fun onDraw(canvas: Canvas) {
        // Inside Compose the canvas isn't clipped to this view: drawColor() would paint over
        // the whole window (sidebar, toolbar…), so fill and draw within our own bounds only.
        canvas.save()
        canvas.clipRect(0, 0, width, height)
        backgroundPaint.color = backgroundColor
        canvas.drawRect(0f, 0f, width.toFloat(), height.toFloat(), backgroundPaint)
        drawContent(canvas)
        canvas.restore()
    }

    private fun drawContent(canvas: Canvas) {
        val clampedTop = topRow.coerceIn(-emulator.screen.activeTranscriptRows, 0)
        topRow = clampedTop
        val sel = orderedSelection()
        if (sel == null) {
            renderer.render(emulator, canvas, clampedTop, -1, -1, -1, -1)
        } else {
            val (a, b) = sel
            renderer.render(emulator, canvas, clampedTop, a.second, b.second, a.first, b.first)
        }
        if (composing.isNotEmpty()) drawComposing(canvas)
    }

    /** Draws the IME's in-progress text over the cursor cell, underlined in the accent colour. */
    private fun drawComposing(canvas: Canvas) {
        val fw = renderer.fontWidth
        val lh = renderer.fontLineSpacing.toFloat()
        composePaint.textSize = TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_SP, fontSizeSp.toFloat(), resources.displayMetrics)
        val textW = composePaint.measureText(composing)
        val x = min(emulator.cursorCol * fw, max(0f, width - textW))
        val y = emulator.cursorRow * lh
        composePaint.color = backgroundColor
        canvas.drawRect(x, y, x + textW, y + lh, composePaint)
        composePaint.color = accentColor
        canvas.drawText(composing, x, y + lh - composePaint.descent(), composePaint)
        canvas.drawRect(x, y + lh - 2f, x + textW, y + lh, composePaint)
    }

    override fun onDetachedFromWindow() {
        stopFling()
        super.onDetachedFromWindow()
    }

    @SuppressLint("ClickableViewAccessibility")
    override fun onTouchEvent(event: MotionEvent): Boolean {
        parent?.requestDisallowInterceptTouchEvent(true)
        scaleDetector.onTouchEvent(event)
        if (selecting) {
            when (event.actionMasked) {
                MotionEvent.ACTION_MOVE -> {
                    val cell = cellAt(event.x, event.y)
                    if (cell != selHead) {
                        selHead = cell
                        invalidate()
                    }
                    return true
                }
                MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                    selecting = false
                    gestures.onTouchEvent(event)
                    onSelectionChanged?.invoke(hasSelection)
                    return true
                }
            }
        }
        if (event.actionMasked == MotionEvent.ACTION_DOWN) scaling = false
        gestures.onTouchEvent(event)
        if (event.actionMasked == MotionEvent.ACTION_UP || event.actionMasked == MotionEvent.ACTION_CANCEL) {
            if (scaleDetector.isInProgress.not()) scaling = false
        }
        return true
    }

    // ---------------------------------------------------------------- Keyboard

    override fun onCheckIsTextEditor(): Boolean = true

    override fun onCreateInputConnection(outAttrs: EditorInfo): InputConnection {
        // No suggestions / autocorrect (Gboard honours VISIBLE_PASSWORD + NO_SUGGESTIONS).
        outAttrs.inputType = InputType.TYPE_CLASS_TEXT or
            InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD or
            InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
        outAttrs.imeOptions = EditorInfo.IME_FLAG_NO_EXTRACT_UI or
            EditorInfo.IME_FLAG_NO_FULLSCREEN or
            EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING or
            EditorInfo.IME_ACTION_NONE
        return TerminalInputConnection()
    }

    private inner class TerminalInputConnection : BaseInputConnection(this@TerminalSurfaceView, true) {
        override fun commitText(text: CharSequence?, newCursorPosition: Int): Boolean {
            super.commitText(text, newCursorPosition)
            flushEditable()
            return true
        }

        override fun setComposingText(text: CharSequence?, newCursorPosition: Int): Boolean {
            super.setComposingText(text, newCursorPosition)
            updateComposing()
            return true
        }

        override fun finishComposingText(): Boolean {
            super.finishComposingText()
            flushEditable()
            return true
        }

        override fun deleteSurroundingText(beforeLength: Int, afterLength: Int): Boolean {
            val e = editable
            if (e.isNullOrEmpty()) {
                // Nothing composed locally: each deletion is a Backspace for the remote side
                // (the IME repeats this while Backspace is held).
                repeat(max(1, beforeLength)) { sendKeyCode(KeyEvent.KEYCODE_DEL) }
                return true
            }
            super.deleteSurroundingText(beforeLength, afterLength)
            updateComposing()
            return true
        }

        override fun deleteSurroundingTextInCodePoints(beforeLength: Int, afterLength: Int): Boolean =
            deleteSurroundingText(beforeLength, afterLength)

        override fun performEditorAction(actionCode: Int): Boolean {
            flushEditable()
            sendKeyCode(KeyEvent.KEYCODE_ENTER)
            return true
        }

        override fun sendKeyEvent(event: KeyEvent): Boolean {
            if (event.action == KeyEvent.ACTION_DOWN) {
                // Commit anything composed first so the key lands after it.
                if (event.keyCode == KeyEvent.KEYCODE_DEL && composing.isNotEmpty()) {
                    // Backspace inside the composition edits it locally.
                    val e = editable
                    if (e != null && e.isNotEmpty()) e.delete(e.length - 1, e.length)
                    updateComposing()
                    return true
                }
                flushEditable()
                onKeyDown(event.keyCode, event)
            }
            return true
        }

        private fun updateComposing() {
            val e = editable
            composing = if (e == null) "" else {
                val start = getComposingSpanStart(e)
                val end = getComposingSpanEnd(e)
                if (start in 0..end && end <= e.length) e.subSequence(start, end).toString() else e.toString()
            }
            invalidate()
        }

        private fun flushEditable() {
            val e = editable ?: return
            val s = e.toString()
            e.clear()
            composing = ""
            if (s.isNotEmpty()) sendTyped(s)
            invalidate()
        }
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean {
        if (keyCode == KeyEvent.KEYCODE_BACK) return super.onKeyDown(keyCode, event)
        if (hasSelection) clearSelection()
        val hwCtrl = event.isCtrlPressed
        val hwAlt = event.isAltPressed
        val shift = event.isShiftPressed
        when (keyCode) {
            KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_NUMPAD_ENTER, KeyEvent.KEYCODE_DEL, KeyEvent.KEYCODE_FORWARD_DEL,
            KeyEvent.KEYCODE_TAB, KeyEvent.KEYCODE_ESCAPE,
            KeyEvent.KEYCODE_DPAD_UP, KeyEvent.KEYCODE_DPAD_DOWN, KeyEvent.KEYCODE_DPAD_LEFT, KeyEvent.KEYCODE_DPAD_RIGHT,
            KeyEvent.KEYCODE_MOVE_HOME, KeyEvent.KEYCODE_MOVE_END, KeyEvent.KEYCODE_PAGE_UP, KeyEvent.KEYCODE_PAGE_DOWN,
            KeyEvent.KEYCODE_INSERT,
            in KeyEvent.KEYCODE_F1..KeyEvent.KEYCODE_F12,
            -> {
                val code = if (keyCode == KeyEvent.KEYCODE_NUMPAD_ENTER) KeyEvent.KEYCODE_ENTER else keyCode
                if (!sendKeyCode(code, hwCtrl, hwAlt, shift)) return super.onKeyDown(keyCode, event)
            }
            else -> {
                val uni = event.getUnicodeChar(event.metaState and (KeyEvent.META_CTRL_MASK or KeyEvent.META_ALT_MASK).inv())
                if (uni == 0) return super.onKeyDown(keyCode, event)
                sendTyped(String(Character.toChars(uni)), hwCtrl, hwAlt)
            }
        }
        return true
    }

    companion object {
        const val MIN_FONT = 6
        const val MAX_FONT = 32
        private const val DOUBLE_TAP_MS = 350L
        /** Lines of finger travel per wheel report (tmux scrolls several lines per report). */
        private const val WHEEL_STEP_LINES = 2.5f
        private const val WHEEL_UP = "\u001b[<64;1;1M"
        private const val WHEEL_DOWN = "\u001b[<65;1;1M"
    }
}
