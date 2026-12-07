use alacritty_terminal::event::VoidListener;
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{Config as TermConfig, Term, TermMode};
use alacritty_terminal::vte::ansi::{Color, NamedColor, Processor};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use portable_pty::{Child, CommandBuilder, PtySize, native_pty_system};
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

static NEXT_TERMINAL_ID: AtomicU64 = AtomicU64::new(1);

use crate::theme::ThemePalette;

const DEFAULT_FONT_PX: f32 = 12.0;
const CHAR_WIDTH_RATIO: f32 = 7.4 / 12.0;
const LINE_HEIGHT_RATIO: f32 = 17.0 / 12.0;

struct SimpleSize {
    cols: usize,
    rows: usize,
}

impl Dimensions for SimpleSize {
    fn total_lines(&self) -> usize {
        self.rows
    }
    fn screen_lines(&self) -> usize {
        self.rows
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

#[derive(Clone, PartialEq)]
struct SpanStyle {
    fg: Rgba,
    bg: Option<Rgba>,
    bold: bool,
    dim: bool,
    is_cursor: bool,
}

struct TermSpan {
    text: String,
    style: SpanStyle,
}

/// Interactive GPU-rendered terminal view attached to a live `tmux -L clanman` session.
pub struct TmuxTerminal {
    instance_id: u64,
    tmux_session: String,
    term: Arc<Mutex<Term<VoidListener>>>,
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    resizer: Arc<Mutex<Resizer>>,
    child: Option<Box<dyn Child + Send>>,
    disconnected: Arc<AtomicBool>,
    focus_handle: FocusHandle,
    cols: u16,
    rows: u16,
    /// Optional row range selection for easy copy (`Cmd+C`).
    selection_start_row: Option<usize>,
    selection_end_row: Option<usize>,
    selecting: bool,
    palette: ThemePalette,
    /// Terminal font size in pixels (Ctrl/Cmd + / - / 0).
    font_size_px: f32,
    /// Trackpad pixels accumulated toward the next tmux wheel report.
    scroll_remainder: f32,
}

impl Drop for TmuxTerminal {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            std::thread::spawn(move || {
                let _ = child.kill();
                let _ = child.wait();
            });
        }
    }
}

/// Resizes the far end of the terminal: the local PTY, or the remote one via a
/// WebSocket control frame.
type Resizer = Box<dyn Fn(u16, u16) + Send>;

/// A connected terminal transport: bytes in, bytes out, and a resize hook.
pub struct AttachedPty {
    tmux_session: String,
    reader: Box<dyn Read + Send>,
    writer: Box<dyn Write + Send>,
    resizer: Resizer,
    child: Option<Box<dyn Child + Send>>,
    cols: u16,
    rows: u16,
}

/// Blocking reader over chunks delivered on a channel (WebSocket → terminal).
struct ChannelReader {
    rx: std::sync::mpsc::Receiver<Vec<u8>>,
    pending: Vec<u8>,
    pos: usize,
}

impl Read for ChannelReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.pos >= self.pending.len() {
            match self.rx.recv() {
                Ok(chunk) => {
                    self.pending = chunk;
                    self.pos = 0;
                }
                Err(_) => return Ok(0), // connection closed
            }
        }
        let n = buf.len().min(self.pending.len() - self.pos);
        buf[..n].copy_from_slice(&self.pending[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

enum WsOut {
    Bytes(Vec<u8>),
    Resize(u16, u16),
}

/// Writer that forwards keystrokes to the WebSocket task.
struct ChannelWriter(tokio::sync::mpsc::UnboundedSender<WsOut>);

impl Write for ChannelWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0
            .send(WsOut::Bytes(buf.to_vec()))
            .map_err(|_| std::io::Error::new(std::io::ErrorKind::BrokenPipe, "terminal closed"))?;
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl TmuxTerminal {
    pub fn open_pty(
        tmux_session: String,
        initial_cols: u16,
        initial_rows: u16,
    ) -> anyhow::Result<AttachedPty> {
        let cols = initial_cols.clamp(40, 260);
        let rows = initial_rows.clamp(12, 120);

        let pty_system = native_pty_system();
        let pair = pty_system.openpty(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        })?;

        let mut cmd = CommandBuilder::new("tmux");
        cmd.args(clanman_protocol::tmux_styled_attach_args(&tmux_session));
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        // Apps launched from Finder/launchd have no locale; tmux would then
        // replace every non-ASCII glyph with `_`.
        if !std::env::var("LANG")
            .unwrap_or_default()
            .to_ascii_uppercase()
            .contains("UTF-8")
        {
            cmd.env("LANG", "en_US.UTF-8");
            cmd.env("LC_CTYPE", "en_US.UTF-8");
        }

        let child = pair.slave.spawn_command(cmd)?;
        drop(pair.slave);

        let reader = pair.master.try_clone_reader()?;
        let writer = pair.master.take_writer()?;
        let master = pair.master;

        Ok(AttachedPty {
            tmux_session,
            reader,
            writer,
            resizer: Box::new(move |cols, rows| {
                let _ = master.resize(PtySize {
                    rows,
                    cols,
                    pixel_width: 0,
                    pixel_height: 0,
                });
            }),
            child: Some(child),
            cols,
            rows,
        })
    }

    /// Attach asynchronously to a daemon PTY/shell WebSocket without blocking the UI thread.
    pub async fn open_ws_async(
        url: String,
        tmux_session: String,
        initial_cols: u16,
        initial_rows: u16,
    ) -> anyhow::Result<AttachedPty> {
        use futures_util::{SinkExt, StreamExt};
        use tokio_tungstenite::tungstenite::Message;

        let cols = initial_cols.clamp(40, 260);
        let rows = initial_rows.clamp(12, 120);
        let (ws, _) = tokio::time::timeout(
            std::time::Duration::from_secs(6),
            tokio_tungstenite::connect_async(url.as_str()),
        )
        .await
        .map_err(|_| anyhow::anyhow!("timed out connecting to the remote terminal"))??;

        let (in_tx, in_rx) = std::sync::mpsc::channel::<Vec<u8>>();
        let (out_tx, mut out_rx) = tokio::sync::mpsc::unbounded_channel::<WsOut>();
        let (mut sink, mut stream) = ws.split();
        let resize_frame = |cols: u16, rows: u16| {
            Message::Text(
                serde_json::json!({ "type": "resize", "cols": cols, "rows": rows })
                    .to_string()
                    .into(),
            )
        };
        tokio::spawn(async move {
            let _ = sink.send(resize_frame(cols, rows)).await;
            let mut ping = tokio::time::interval(std::time::Duration::from_secs(20));
            ping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                tokio::select! {
                    incoming = stream.next() => match incoming {
                        Some(Ok(Message::Binary(bytes))) => {
                            if in_tx.send(bytes.to_vec()).is_err() { break; }
                        }
                        Some(Ok(Message::Text(txt))) => {
                            // Ignore JSON control frames (e.g. PtyControlMessage::Pong).
                            if txt.trim_start().starts_with("{\"type\"") {
                                continue;
                            }
                            if in_tx.send(txt.as_bytes().to_vec()).is_err() { break; }
                        }
                        Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                        _ => {}
                    },
                    outgoing = out_rx.recv() => match outgoing {
                        Some(WsOut::Bytes(b)) => {
                            if sink.send(Message::Binary(b.into())).await.is_err() { break; }
                        }
                        Some(WsOut::Resize(c, r)) => {
                            if sink.send(resize_frame(c, r)).await.is_err() { break; }
                        }
                        None => break,
                    },
                    _ = ping.tick() => {
                        if sink.send(Message::Ping(Vec::new().into())).await.is_err() {
                            break;
                        }
                    }
                }
            }
            let _ = tokio::time::timeout(std::time::Duration::from_secs(1), sink.close()).await;
        });

        let resize_tx = out_tx.clone();
        Ok(AttachedPty {
            tmux_session,
            reader: Box::new(ChannelReader {
                rx: in_rx,
                pending: Vec::new(),
                pos: 0,
            }),
            writer: Box::new(ChannelWriter(out_tx)),
            resizer: Box::new(move |c, r| {
                let _ = resize_tx.send(WsOut::Resize(c, r));
            }),
            child: None,
            cols,
            rows,
        })
    }

    pub fn from_pty(
        mut attached: AttachedPty,
        palette: ThemePalette,
        cx: &mut Context<Self>,
    ) -> Self {
        let size = SimpleSize {
            cols: attached.cols as usize,
            rows: attached.rows as usize,
        };
        let cfg = TermConfig {
            scrolling_history: 10_000,
            ..Default::default()
        };
        let term = Arc::new(Mutex::new(Term::new(cfg, &size, VoidListener)));
        let disconnected = Arc::new(AtomicBool::new(false));

        let term_reader = term.clone();
        let disc_reader = disconnected.clone();
        let (notify_tx, mut notify_rx) = tokio::sync::mpsc::unbounded_channel::<()>();

        std::thread::spawn(move || {
            let mut parser: Processor = Processor::new();
            let mut buf = [0u8; 8192];
            loop {
                match attached.reader.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let mut guard = term_reader.lock().unwrap_or_else(|e| e.into_inner());
                        parser.advance(&mut *guard, &buf[..n]);
                        drop(guard);
                        let _ = notify_tx.send(());
                    }
                }
            }
            disc_reader.store(true, Ordering::Relaxed);
            let _ = notify_tx.send(());
        });

        cx.spawn(async move |this, cx| {
            while notify_rx.recv().await.is_some() {
                while notify_rx.try_recv().is_ok() {}
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        })
        .detach();

        Self {
            instance_id: NEXT_TERMINAL_ID.fetch_add(1, Ordering::Relaxed),
            tmux_session: attached.tmux_session,
            term,
            writer: Arc::new(Mutex::new(attached.writer)),
            resizer: Arc::new(Mutex::new(attached.resizer)),
            child: attached.child.take(),
            disconnected,
            focus_handle: cx.focus_handle(),
            cols: attached.cols,
            rows: attached.rows,
            selection_start_row: None,
            selection_end_row: None,
            selecting: false,
            scroll_remainder: 0.0,
            font_size_px: DEFAULT_FONT_PX,
            palette,
        }
    }

    fn char_width_px(&self) -> f32 {
        self.font_size_px * CHAR_WIDTH_RATIO
    }

    fn line_height_px(&self) -> f32 {
        (self.font_size_px * LINE_HEIGHT_RATIO).round()
    }

    pub fn set_palette(&mut self, palette: ThemePalette, cx: &mut Context<Self>) {
        self.palette = palette;
        cx.notify();
    }

    pub fn tmux_session(&self) -> &str {
        &self.tmux_session
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// Resize both the underlying PTY and `alacritty_terminal` grid to match the current pane size.
    pub fn resize_for_pane(&mut self, pane_width_px: f32, pane_height_px: f32) {
        let usable_w = (pane_width_px - 24.0).max(300.0);
        let usable_h = (pane_height_px - 24.0).max(200.0);
        let new_cols = ((usable_w / self.char_width_px()).floor() as u16).clamp(40, 260);
        let new_rows = ((usable_h / self.line_height_px()).floor() as u16).clamp(12, 120);

        if new_cols == self.cols && new_rows == self.rows {
            return;
        }
        self.cols = new_cols;
        self.rows = new_rows;

        if let Ok(resize) = self.resizer.lock() {
            resize(new_cols, new_rows);
        }
        if let Ok(mut term) = self.term.lock() {
            term.resize(SimpleSize {
                cols: new_cols as usize,
                rows: new_rows as usize,
            });
        }
    }

    pub fn write_bytes(&self, bytes: &[u8]) {
        if let Ok(mut w) = self.writer.lock() {
            let _ = w.write_all(bytes);
            let _ = w.flush();
        }
    }

    fn copy_selected_or_visible(&self, cx: &mut Context<Self>) {
        let (rows, _) = self.snapshot_rows();
        let range = match (self.selection_start_row, self.selection_end_row) {
            (Some(a), Some(b)) => a.min(b)..=a.max(b),
            _ => 0..=rows.len().saturating_sub(1),
        };
        let mut out = Vec::new();
        for idx in range {
            if let Some(spans) = rows.get(idx) {
                let line: String = spans.iter().map(|s| s.text.as_str()).collect();
                out.push(line.trim_end().to_string());
            }
        }
        let text = out.join("\n").trim_end().to_string();
        if !text.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn scroll_bottom(&self, cx: &mut Context<Self>) {
        if let Ok(mut guard) = self.term.lock() {
            guard.scroll_display(Scroll::Bottom);
        }
        cx.notify();
    }

    fn handle_scroll_wheel(
        &mut self,
        event: &ScrollEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // tmux owns the scrollback (the pane is drawn on tmux's alternate screen, so
        // the local grid has no history). Forward the wheel to tmux as SGR mouse
        // reports; with `mouse on` it scrolls the pane in copy-mode, 5 lines per
        // report, and leaves copy-mode again at the bottom.
        let reports = match event.delta {
            ScrollDelta::Lines(p) => {
                self.scroll_remainder = 0.0;
                if p.y == 0.0 { 0 } else { p.y.signum() as i32 }
            }
            ScrollDelta::Pixels(p) => {
                let per_report = 5.0 * self.line_height_px();
                self.scroll_remainder += f32::from(p.y);
                let n = (self.scroll_remainder / per_report).trunc();
                self.scroll_remainder -= n * per_report;
                n as i32
            }
        };
        if reports != 0 {
            // Clear any local scrollback offset so the live tmux view is shown.
            if let Ok(mut guard) = self.term.lock() {
                guard.scroll_display(Scroll::Bottom);
            }
            let seq: &[u8] = if reports > 0 {
                b"\x1b[<64;1;1M"
            } else {
                b"\x1b[<65;1;1M"
            };
            self.write_bytes(&seq.repeat(reports.unsigned_abs().min(10) as usize));
            cx.notify();
        }
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ks = &event.keystroke;
        // Font zoom: Cmd/Ctrl + / - / 0
        if ks.modifiers.secondary(cx) && !ks.modifiers.alt {
            match ks.key.as_str() {
                "=" | "+" => {
                    self.font_size_px = (self.font_size_px + 1.0).clamp(9.0, 22.0);
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
                "-" | "_" => {
                    self.font_size_px = (self.font_size_px - 1.0).clamp(9.0, 22.0);
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
                "0" => {
                    self.font_size_px = DEFAULT_FONT_PX;
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
                _ => {}
            }
        }

        // Copy/paste chord: Cmd on macOS; Ctrl+Shift elsewhere, since plain Ctrl+C/V
        // belong to the program running in the terminal.
        let copy_paste_chord = if cfg!(target_os = "macos") {
            ks.modifiers.platform
        } else {
            ks.modifiers.control && ks.modifiers.shift && !ks.modifiers.alt
        };

        // Copy
        if copy_paste_chord && ks.key.eq_ignore_ascii_case("c") {
            self.copy_selected_or_visible(cx);
            cx.stop_propagation();
            return;
        }

        // Paste (honors bracketed paste mode when enabled by shell/TUI)
        if copy_paste_chord && ks.key.eq_ignore_ascii_case("v") {
            if let Some(item) = cx.read_from_clipboard()
                && let Some(text) = item.text()
            {
                let bracketed = self
                    .term
                    .lock()
                    .map(|g| g.mode().contains(TermMode::BRACKETED_PASTE))
                    .unwrap_or(false);
                if bracketed {
                    self.write_bytes(b"\x1b[200~");
                    self.write_bytes(text.as_bytes());
                    self.write_bytes(b"\x1b[201~");
                } else {
                    self.write_bytes(text.as_bytes());
                }
            }
            cx.stop_propagation();
            return;
        }

        // Off macOS the app's shortcuts share the Ctrl key with the terminal, so
        // Ctrl+Shift+letter is left to bubble up to them instead of becoming a
        // control byte (as in other Linux terminals).
        if !cfg!(target_os = "macos") && ks.modifiers.control && ks.modifiers.shift {
            return;
        }

        // Typing jumps back to live bottom of scrollback
        if let Ok(mut guard) = self.term.lock()
            && guard.grid().display_offset() > 0
        {
            guard.scroll_display(Scroll::Bottom);
        }
        self.selection_start_row = None;
        self.selection_end_row = None;

        if ks.modifiers.control {
            // Single-character Ctrl combinations (letters and control punctuation)
            if ks.key.len() == 1
                && let Some(ch) = ks.key.chars().next()
            {
                let lower = ch.to_ascii_lowercase();
                let ctrl_byte = match lower {
                    'a'..='z' => Some((lower as u8) - b'a' + 1),
                    '@' => Some(0x00),
                    '[' => Some(0x1b),
                    '\\' => Some(0x1c),
                    ']' => Some(0x1d),
                    '^' => Some(0x1e),
                    '_' => Some(0x1f),
                    _ => None,
                };
                if let Some(byte) = ctrl_byte {
                    self.write_bytes(&[byte]);
                    cx.stop_propagation();
                    return;
                }
            }
            let ctrl_seq: Option<&[u8]> = match ks.key.as_str() {
                "left" => Some(b"\x1b[1;5D"),
                "right" => Some(b"\x1b[1;5C"),
                "up" => Some(b"\x1b[1;5A"),
                "down" => Some(b"\x1b[1;5B"),
                "home" => Some(b"\x1b[1;5H"),
                "end" => Some(b"\x1b[1;5F"),
                "delete" => Some(b"\x1b[3;5~"),
                "backspace" => Some(b"\x17"),
                "space" => Some(b"\x00"),
                _ => None,
            };
            if let Some(bytes) = ctrl_seq {
                self.write_bytes(bytes);
                cx.stop_propagation();
                return;
            }
        }

        let seq: Option<&[u8]> = match ks.key.as_str() {
            "enter" => Some(b"\r"),
            "backspace" => Some(b"\x7f"),
            "tab" if ks.modifiers.shift => Some(b"\x1b[Z"),
            "tab" => Some(b"\t"),
            "escape" => Some(b"\x1b"),
            "up" => Some(b"\x1b[A"),
            "down" => Some(b"\x1b[B"),
            "right" => Some(b"\x1b[C"),
            "left" => Some(b"\x1b[D"),
            "home" => Some(b"\x1b[H"),
            "end" => Some(b"\x1b[F"),
            "pageup" => Some(b"\x1b[5~"),
            "pagedown" => Some(b"\x1b[6~"),
            "delete" => Some(b"\x1b[3~"),
            "f1" => Some(b"\x1bOP"),
            "f2" => Some(b"\x1bOQ"),
            "f3" => Some(b"\x1bOR"),
            "f4" => Some(b"\x1bOS"),
            "f5" => Some(b"\x1b[15~"),
            "f6" => Some(b"\x1b[17~"),
            "f7" => Some(b"\x1b[18~"),
            "f8" => Some(b"\x1b[19~"),
            "f9" => Some(b"\x1b[20~"),
            "f10" => Some(b"\x1b[21~"),
            "f11" => Some(b"\x1b[23~"),
            "f12" => Some(b"\x1b[24~"),
            "space" => Some(b" "),
            _ => None,
        };

        if let Some(bytes) = seq {
            self.write_bytes(bytes);
            cx.stop_propagation();
        } else if ks.modifiers.alt
            && !ks.modifiers.control
            && !ks.modifiers.platform
            && ks.key.len() == 1
        {
            let mut buf = vec![0x1b];
            buf.extend_from_slice(ks.key.as_bytes());
            self.write_bytes(&buf);
            cx.stop_propagation();
        } else if let Some(ch) = &ks.key_char
            && !ks.modifiers.platform
            && !ks.modifiers.control
        {
            self.write_bytes(ch.as_bytes());
            cx.stop_propagation();
        }
    }

    fn snapshot_rows(&self) -> (Vec<Vec<TermSpan>>, usize) {
        let guard = self.term.lock().unwrap_or_else(|e| e.into_inner());
        let show_cursor = guard.mode().contains(TermMode::SHOW_CURSOR);
        let grid = guard.grid();
        let display_offset = grid.display_offset();
        let cursor = grid.cursor.point;
        let cursor_row = cursor.line.0;
        let cursor_col = cursor.column.0;
        let max_rows = (self.rows as usize).min(grid.screen_lines());
        let max_cols = (self.cols as usize).min(grid.columns());

        let mut rows = Vec::with_capacity(max_rows);
        for row in 0..(max_rows as i32) {
            let line_idx = Line(row - display_offset as i32);
            let mut spans: Vec<TermSpan> = Vec::new();
            for col in 0..max_cols {
                let cell = &grid[line_idx][Column(col)];
                if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                    continue;
                }
                let c = if cell.c == '\0' { ' ' } else { cell.c };
                let is_cursor =
                    show_cursor && display_offset == 0 && row == cursor_row && col == cursor_col;
                let inverse = cell.flags.contains(Flags::INVERSE);

                let (fg, bg) = if is_cursor {
                    (self.palette.bg(), Some(self.palette.accent()))
                } else if inverse {
                    (
                        map_ansi_bg(cell.bg, &self.palette).unwrap_or_else(|| self.palette.bg()),
                        Some(map_ansi_fg(cell.fg, &self.palette)),
                    )
                } else {
                    (
                        map_ansi_fg(cell.fg, &self.palette),
                        map_ansi_bg(cell.bg, &self.palette),
                    )
                };

                let style = SpanStyle {
                    fg,
                    bg,
                    bold: cell.flags.contains(Flags::BOLD),
                    dim: cell.flags.contains(Flags::DIM),
                    is_cursor,
                };

                if let Some(last) = spans.last_mut()
                    && last.style == style
                {
                    last.text.push(c);
                    continue;
                }
                let mut text = String::with_capacity(16);
                text.push(c);
                spans.push(TermSpan { text, style });
            }

            while let Some(last) = spans.last() {
                if last.style.bg.is_none()
                    && !last.style.is_cursor
                    && last.text.bytes().all(|b| b == b' ')
                {
                    spans.pop();
                } else {
                    break;
                }
            }
            rows.push(spans);
        }
        (rows, display_offset)
    }
}

impl Render for TmuxTerminal {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (rows, display_offset) = self.snapshot_rows();
        let is_disconnected = self.disconnected.load(Ordering::Relaxed);
        let inst_id = self.instance_id;
        let focus_handle = self.focus_handle.clone();
        let sel_range = match (self.selection_start_row, self.selection_end_row) {
            (Some(a), Some(b)) => Some(a.min(b)..=a.max(b)),
            _ => None,
        };

        let line_h = self.line_height_px();
        let font_px = self.font_size_px;

        div()
            .id(SharedString::from(format!("tmux-terminal-{inst_id}")))
            .track_focus(&focus_handle)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    window.focus(&this.focus_handle, cx);
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| {
                    this.selecting = false;
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| {
                    this.selecting = false;
                }),
            )
            .on_scroll(cx.listener(Self::handle_scroll_wheel))
            .on_key_down(cx.listener(Self::handle_key_down))
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(self.palette.bg())
            .px_3()
            .py_2()
            .font_family(crate::ui::mono())
            .text_size(px(font_px))
            .overflow_hidden()
            .when(is_disconnected, |el| {
                el.child(
                    div()
                        .id(SharedString::from(format!("term-disc-{inst_id}")))
                        .mb_1()
                        .px_2p5()
                        .py_0p5()
                        .rounded_md()
                        .bg(self.palette.soft(self.palette.red()))
                        .text_xs()
                        .text_color(self.palette.red())
                        .child("Terminal connection closed — re-select the session or reopen the panel to reconnect"),
                )
            })
            .when(display_offset > 0, |el| {
                el.child(
                    div()
                        .id(SharedString::from(format!("scroll-bottom-pill-{inst_id}")))
                        .mb_1()
                        .px_2p5()
                        .py_0p5()
                        .rounded_md()
                        .bg(self.palette.accent_soft())
                        .text_xs()
                        .text_color(self.palette.accent_fg())
                        .cursor_pointer()
                        .child(format!(
                            "Scrollback (+{display_offset} lines) — Click to jump to bottom"
                        ))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.scroll_bottom(cx);
                        })),
                )
            })
            .children(rows.into_iter().enumerate().map(|(row_idx, spans)| {
                let is_selected = sel_range
                    .as_ref()
                    .map(|r| r.contains(&row_idx))
                    .unwrap_or(false);
                div()
                    .id(SharedString::from(format!("trow-{inst_id}-{row_idx}")))
                    .h(px(line_h))
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .whitespace_nowrap()
                    .when(is_selected, |el| el.bg(self.palette.selection()))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            window.focus(&this.focus_handle, cx);
                            this.selecting = true;
                            this.selection_start_row = Some(row_idx);
                            this.selection_end_row = Some(row_idx);
                            cx.notify();
                        }),
                    )
                    .on_mouse_move(cx.listener(move |this, _, _, cx| {
                        if this.selecting && this.selection_end_row != Some(row_idx) {
                            this.selection_end_row = Some(row_idx);
                            cx.notify();
                        }
                    }))
                    .children(if spans.is_empty() {
                        vec![div().child(" ").into_any_element()]
                    } else {
                        spans
                            .into_iter()
                            .map(|span| {
                                div()
                                    .text_color(span.style.fg)
                                    .when_some(span.style.bg, |el, bg| el.bg(bg))
                                    .when(span.style.bold, |el| el.font_weight(FontWeight::BOLD))
                                    .when(span.style.dim, |el| el.opacity(0.65))
                                    .child(span.text)
                                    .into_any_element()
                            })
                            .collect()
                    })
            }))
    }
}

fn map_ansi_fg(color: Color, p: &ThemePalette) -> Rgba {
    match color {
        Color::Spec(c) => rgb(((c.r as u32) << 16) | ((c.g as u32) << 8) | (c.b as u32)),
        Color::Named(named) => map_named(named, true, p),
        Color::Indexed(idx) => map_indexed(idx, p),
    }
}

fn map_ansi_bg(color: Color, p: &ThemePalette) -> Option<Rgba> {
    match color {
        Color::Named(NamedColor::Background) => None,
        Color::Spec(c) => Some(rgb(((c.r as u32) << 16)
            | ((c.g as u32) << 8)
            | (c.b as u32))),
        Color::Named(named) => Some(map_named(named, false, p)),
        Color::Indexed(idx) => Some(map_indexed(idx, p)),
    }
}

fn map_named(named: NamedColor, is_fg: bool, p: &ThemePalette) -> Rgba {
    match named {
        NamedColor::Black => p.surface(),
        NamedColor::Red | NamedColor::BrightRed => p.red(),
        NamedColor::Green | NamedColor::BrightGreen => p.green(),
        NamedColor::Yellow | NamedColor::BrightYellow => p.yellow(),
        NamedColor::Blue | NamedColor::BrightBlue => p.accent(),
        NamedColor::Magenta | NamedColor::BrightMagenta => p.purple(),
        NamedColor::Cyan | NamedColor::BrightCyan => rgb(p.cyan),
        NamedColor::White | NamedColor::BrightWhite => p.text(),
        NamedColor::BrightBlack | NamedColor::DimForeground => p.text_muted(),
        NamedColor::Foreground | NamedColor::BrightForeground => p.text(),
        NamedColor::Background => {
            if is_fg {
                p.text()
            } else {
                p.bg()
            }
        }
        _ => p.text(),
    }
}

fn map_indexed(idx: u8, p: &ThemePalette) -> Rgba {
    match idx {
        0 => p.surface(),
        1 | 9 => p.red(),
        2 | 10 => p.green(),
        3 | 11 => p.yellow(),
        4 | 12 => p.accent(),
        5 | 13 => p.purple(),
        6 | 14 => rgb(p.cyan),
        7 | 15 => p.text(),
        8 => p.text_muted(),
        16..=231 => {
            let n = idx - 16;
            let r = (n / 36) % 6;
            let g = (n / 6) % 6;
            let b = n % 6;
            let scale = |v: u8| if v == 0 { 0u32 } else { 55 + v as u32 * 40 };
            rgb((scale(r) << 16) | (scale(g) << 8) | scale(b))
        }
        232..=255 => {
            let v = 8 + (idx - 232) as u32 * 10;
            rgb((v << 16) | (v << 8) | v)
        }
    }
}
