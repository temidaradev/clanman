package dev.clanman.android.ui.terminal

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Canvas
import android.graphics.Typeface
import android.text.InputType
import android.util.TypedValue
import android.view.GestureDetector
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputMethodManager
import com.termux.terminal.TerminalColors
import com.termux.terminal.TerminalEmulator
import com.termux.terminal.TerminalOutput
import com.termux.terminal.TerminalSession
import com.termux.terminal.TerminalSessionClient
import com.termux.terminal.TextStyle
import com.termux.view.TerminalRenderer
import kotlin.math.abs
import kotlin.math.max

/**
 * A remote terminal: Termux's xterm-compatible [TerminalEmulator] (UTF-8, SGR / 256 / true
 * colour, cursor movement, erase, scroll regions, alternate screen) fed by the daemon's PTY
 * WebSocket, drawn with Termux's [TerminalRenderer]. No local process is spawned.
 *
 * Touch: tap focuses and shows the keyboard; vertical drags send SGR wheel reports
 * (`ESC[<64;x;yM` up / `ESC[<65;x;yM` down) so tmux scrolls its own history.
 */
@SuppressLint("ViewConstructor")
class TerminalSurfaceView(context: Context) : View(context) {

    /** Bytes the user (or the emulator, e.g. cursor reports) wants to send to the PTY. */
    var output: ((ByteArray) -> Unit)? = null
    /** Called with (cols, rows) whenever the grid size changes. */
    var onResize: ((Int, Int) -> Unit)? = null
    /** One-shot Ctrl modifier armed from the accessory row. */
    var ctrlArmed: Boolean = false
        set(value) {
            field = value
            onCtrlChanged?.invoke(value)
        }
    var onCtrlChanged: ((Boolean) -> Unit)? = null

    private val textSizePx = TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_SP, 12f, resources.displayMetrics).toInt()
    private val renderer = TerminalRenderer(textSizePx, Typeface.MONOSPACE)
    private var backgroundColor = 0xFF0F1014.toInt()

    private val terminalOutput = object : TerminalOutput() {
        override fun write(data: ByteArray, offset: Int, count: Int) {
            output?.invoke(data.copyOfRange(offset, offset + count))
        }
        override fun titleChanged(oldTitle: String?, newTitle: String?) = Unit
        override fun onCopyTextToClipboard(text: String?) = Unit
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

    private var scrollRemainder = 0f

    private val gestures = GestureDetector(context, object : GestureDetector.SimpleOnGestureListener() {
        override fun onDown(e: MotionEvent): Boolean {
            scrollRemainder = 0f
            return true
        }

        override fun onSingleTapUp(e: MotionEvent): Boolean {
            showKeyboard()
            return true
        }

        override fun onScroll(e1: MotionEvent?, e2: MotionEvent, distanceX: Float, distanceY: Float): Boolean {
            if (abs(distanceY) < abs(distanceX)) return false
            scrollRemainder += distanceY
            val line = renderer.fontLineSpacing.toFloat().coerceAtLeast(1f)
            val (col, row) = cellAt(e2.x, e2.y)
            while (abs(scrollRemainder) >= line) {
                // Finger moving down (negative distance) reveals older output: wheel up.
                val up = scrollRemainder < 0
                send("\u001b[<${if (up) 64 else 65};$col;${row}M")
                scrollRemainder += if (up) line else -line
            }
            return true
        }
    })

    init {
        isFocusable = true
        isFocusableInTouchMode = true
    }

    private fun cellAt(x: Float, y: Float): Pair<Int, Int> {
        val col = (x / renderer.fontWidth).toInt().coerceIn(0, emulator.mColumns - 1) + 1
        val row = (y / renderer.fontLineSpacing).toInt().coerceIn(0, emulator.mRows - 1) + 1
        return col to row
    }

    /**
     * Maps the 16 ANSI colours onto theme tokens; [ansi] holds 16 ARGB ints (0–7 normal,
     * 8–15 bright). Also sets default foreground / background / cursor.
     */
    fun setPalette(ansi: IntArray, foreground: Int, background: Int, cursor: Int) {
        backgroundColor = background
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

    fun sendKey(key: SpecialKey) {
        val app = emulator.isCursorKeysApplicationMode
        val seq = when (key) {
            SpecialKey.Esc -> "\u001b"
            SpecialKey.Tab -> "\t"
            SpecialKey.Enter -> "\r"
            SpecialKey.Backspace -> "\u007f"
            SpecialKey.Up -> if (app) "\u001bOA" else "\u001b[A"
            SpecialKey.Down -> if (app) "\u001bOB" else "\u001b[B"
            SpecialKey.Right -> if (app) "\u001bOC" else "\u001b[C"
            SpecialKey.Left -> if (app) "\u001bOD" else "\u001b[D"
        }
        send(seq)
    }

    /** Sends typed text, applying a one-shot Ctrl to the first character when armed. */
    fun sendTyped(text: String) {
        if (text.isEmpty()) return
        var t = text.replace("\n", "\r")
        if (ctrlArmed) {
            val ch = t[0]
            val code = when (ch) {
                in 'a'..'z' -> ch.code - 'a'.code + 1
                in 'A'..'Z' -> ch.code - 'A'.code + 1
                ' ', '@', '2' -> 0
                '[', '3' -> 27
                '\\', '4' -> 28
                ']', '5' -> 29
                '^', '6' -> 30
                '_', '7', '/' -> 31
                '?', '8' -> 127
                else -> -1
            }
            if (code >= 0) t = code.toChar() + t.substring(1)
            ctrlArmed = false
        }
        send(t)
    }

    fun showKeyboard() {
        requestFocus()
        val imm = context.getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager
        imm.showSoftInput(this, 0)
    }

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        super.onSizeChanged(w, h, oldw, oldh)
        val cols = max(4, (w / renderer.fontWidth).toInt())
        val rows = max(2, h / renderer.fontLineSpacing)
        if (cols != emulator.mColumns || rows != emulator.mRows) emulator.resize(cols, rows)
        onResize?.invoke(cols, rows)
        invalidate()
    }

    /** Re-announces the current grid (e.g. after a reconnect). */
    fun currentSize(): Pair<Int, Int> = emulator.mColumns to emulator.mRows

    override fun onDraw(canvas: Canvas) {
        canvas.drawColor(backgroundColor)
        renderer.render(emulator, canvas, 0, -1, -1, -1, -1)
    }

    @SuppressLint("ClickableViewAccessibility")
    override fun onTouchEvent(event: MotionEvent): Boolean {
        parent?.requestDisallowInterceptTouchEvent(true)
        return gestures.onTouchEvent(event) || super.onTouchEvent(event)
    }

    // ---------------------------------------------------------------- Keyboard

    override fun onCheckIsTextEditor(): Boolean = true

    override fun onCreateInputConnection(outAttrs: EditorInfo): InputConnection {
        outAttrs.inputType = InputType.TYPE_CLASS_TEXT or
            InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD or
            InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
        outAttrs.imeOptions = EditorInfo.IME_FLAG_NO_EXTRACT_UI or EditorInfo.IME_FLAG_NO_FULLSCREEN or EditorInfo.IME_ACTION_NONE
        return object : BaseInputConnection(this, true) {
            override fun commitText(text: CharSequence?, newCursorPosition: Int): Boolean {
                super.commitText(text, newCursorPosition)
                flushEditable()
                return true
            }

            override fun finishComposingText(): Boolean {
                super.finishComposingText()
                flushEditable()
                return true
            }

            override fun deleteSurroundingText(beforeLength: Int, afterLength: Int): Boolean {
                val editable = editable
                if (editable.isNullOrEmpty()) {
                    repeat(max(1, beforeLength)) { sendKey(SpecialKey.Backspace) }
                    return true
                }
                return super.deleteSurroundingText(beforeLength, afterLength)
            }

            override fun sendKeyEvent(event: KeyEvent): Boolean {
                if (event.action == KeyEvent.ACTION_DOWN) onKeyDown(event.keyCode, event)
                return true
            }

            private fun flushEditable() {
                val e = editable ?: return
                val s = e.toString()
                if (s.isNotEmpty()) sendTyped(s)
                e.clear()
            }
        }
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean {
        when (keyCode) {
            KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_NUMPAD_ENTER -> sendKey(SpecialKey.Enter)
            KeyEvent.KEYCODE_DEL -> sendKey(SpecialKey.Backspace)
            KeyEvent.KEYCODE_FORWARD_DEL -> send("\u001b[3~")
            KeyEvent.KEYCODE_TAB -> sendKey(SpecialKey.Tab)
            KeyEvent.KEYCODE_ESCAPE -> sendKey(SpecialKey.Esc)
            KeyEvent.KEYCODE_DPAD_UP -> sendKey(SpecialKey.Up)
            KeyEvent.KEYCODE_DPAD_DOWN -> sendKey(SpecialKey.Down)
            KeyEvent.KEYCODE_DPAD_LEFT -> sendKey(SpecialKey.Left)
            KeyEvent.KEYCODE_DPAD_RIGHT -> sendKey(SpecialKey.Right)
            KeyEvent.KEYCODE_BACK -> return super.onKeyDown(keyCode, event)
            else -> {
                val ctrl = event.isCtrlPressed
                val uni = event.getUnicodeChar(event.metaState and KeyEvent.META_CTRL_MASK.inv())
                if (uni == 0) return super.onKeyDown(keyCode, event)
                if (ctrl) ctrlArmed = true
                sendTyped(String(Character.toChars(uni)))
            }
        }
        return true
    }
}

enum class SpecialKey { Esc, Tab, Enter, Backspace, Up, Down, Left, Right }
