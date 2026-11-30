use alacritty_terminal::event::VoidListener;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::{Config as TermConfig, Term};
use alacritty_terminal::vte::ansi::{Color, NamedColor, Processor};
use clanman_protocol::TMUX_SOCKET_NAME;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};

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

/// Interactive GPU-rendered terminal view attached to a live `tmux -L clanman` session.
pub struct TmuxTerminal {
    tmux_session: String,
    term: Arc<Mutex<Term<VoidListener>>>,
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    _master: Arc<Mutex<Box<dyn MasterPty + Send>>>,
    focus_handle: FocusHandle,
    cols: u16,
    rows: u16,
}

impl TmuxTerminal {
    pub fn attach(tmux_session: String, cx: &mut Context<Self>) -> anyhow::Result<Self> {
        let cols: u16 = 110;
        let rows: u16 = 34;

        let pty_system = native_pty_system();
        let pair = pty_system.openpty(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        })?;

        let mut cmd = CommandBuilder::new("tmux");
        cmd.args([
            "-L",
            TMUX_SOCKET_NAME,
            "attach-session",
            "-t",
            &tmux_session,
        ]);
        cmd.env("TERM", "xterm-256color");

        let _child = pair.slave.spawn_command(cmd)?;
        drop(pair.slave);

        let mut reader = pair.master.try_clone_reader()?;
        let writer = pair.master.take_writer()?;

        let size = SimpleSize {
            cols: cols as usize,
            rows: rows as usize,
        };
        let term = Arc::new(Mutex::new(Term::new(
            TermConfig::default(),
            &size,
            VoidListener,
        )));

        let term_reader = term.clone();
        let (notify_tx, mut notify_rx) = tokio::sync::mpsc::unbounded_channel::<()>();

        std::thread::spawn(move || {
            let mut parser: Processor = Processor::new();
            let mut buf = [0u8; 4096];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if let Ok(mut guard) = term_reader.lock() {
                            parser.advance(&mut *guard, &buf[..n]);
                        }
                        let _ = notify_tx.send(());
                    }
                }
            }
        });

        cx.spawn(async move |this, cx| {
            while notify_rx.recv().await.is_some() {
                // Drain burst updates to batch redraws smoothly
                while notify_rx.try_recv().is_ok() {}
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        })
        .detach();

        Ok(Self {
            tmux_session,
            term,
            writer: Arc::new(Mutex::new(writer)),
            _master: Arc::new(Mutex::new(pair.master)),
            focus_handle: cx.focus_handle(),
            cols,
            rows,
        })
    }

    pub fn tmux_session(&self) -> &str {
        &self.tmux_session
    }

    pub fn write_bytes(&self, bytes: &[u8]) {
        if let Ok(mut w) = self.writer.lock() {
            let _ = w.write_all(bytes);
            let _ = w.flush();
        }
    }

    fn handle_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let ks = &event.keystroke;
        if ks.modifiers.control {
            if let Some(ch) = ks.key.chars().next() {
                let lower = ch.to_ascii_lowercase();
                if lower.is_ascii_alphabetic() {
                    let ctrl_byte = (lower as u8) - b'a' + 1;
                    self.write_bytes(&[ctrl_byte]);
                    cx.stop_propagation();
                    return;
                }
            }
        }

        let seq: Option<&[u8]> = match ks.key.as_str() {
            "enter" => Some(b"\r"),
            "backspace" => Some(b"\x7f"),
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
            "space" => Some(b" "),
            _ => None,
        };

        if let Some(bytes) = seq {
            self.write_bytes(bytes);
            cx.stop_propagation();
        } else if let Some(ch) = &ks.key_char {
            if !ks.modifiers.platform && !ks.modifiers.control {
                self.write_bytes(ch.as_bytes());
                cx.stop_propagation();
            }
        }
    }

    fn snapshot_lines(&self) -> (Vec<(String, Rgba)>, usize, usize) {
        let guard = self.term.lock().unwrap();
        let grid = guard.grid();
        let cursor = grid.cursor.point;
        let mut lines = Vec::with_capacity(self.rows as usize);

        for row in 0..(self.rows as i32) {
            let mut text = String::with_capacity(self.cols as usize);
            let mut row_color = rgb(0xd4d4d8);
            for col in 0..(self.cols as usize) {
                let cell = &grid[Line(row)][Column(col)];
                let c = cell.c;
                text.push(if c == '\0' { ' ' } else { c });
                if c != ' ' && c != '\0' {
                    row_color = map_ansi_color(cell.fg);
                }
            }
            let trimmed = text.trim_end().to_string();
            lines.push((trimmed, row_color));
        }

        (lines, cursor.line.0.max(0) as usize, cursor.column.0)
    }
}

impl Render for TmuxTerminal {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (lines, cursor_row, _cursor_col) = self.snapshot_lines();
        let focus_handle = self.focus_handle.clone();

        div()
            .id("tmux-terminal")
            .track_focus(&focus_handle)
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                window.focus(&this.focus_handle, cx);
            }))
            .on_key_down(cx.listener(Self::handle_key_down))
            .flex()
            .flex_col()
            .size_full()
            .bg(rgb(0x0b0d12))
            .p_3()
            .font_family("Menlo")
            .text_xs()
            .overflow_hidden()
            .children(lines.into_iter().enumerate().map(|(idx, (line, color))| {
                let is_cursor_row = idx == cursor_row;
                div()
                    .h(px(17.0))
                    .w_full()
                    .whitespace_nowrap()
                    .text_color(color)
                    .when(is_cursor_row, |el| el.bg(rgb(0x161b26)))
                    .child(if line.is_empty() {
                        " ".to_string()
                    } else {
                        line
                    })
            }))
    }
}

fn map_ansi_color(color: Color) -> Rgba {
    match color {
        Color::Spec(c) => rgb(((c.r as u32) << 16) | ((c.g as u32) << 8) | (c.b as u32)),
        Color::Named(named) => match named {
            NamedColor::Black => rgb(0x52525b),
            NamedColor::Red | NamedColor::BrightRed => rgb(0xf87171),
            NamedColor::Green | NamedColor::BrightGreen => rgb(0x4ade80),
            NamedColor::Yellow | NamedColor::BrightYellow => rgb(0xfacc15),
            NamedColor::Blue | NamedColor::BrightBlue => rgb(0x60a5fa),
            NamedColor::Magenta | NamedColor::BrightMagenta => rgb(0xc084fc),
            NamedColor::Cyan | NamedColor::BrightCyan => rgb(0x22d3ee),
            NamedColor::White | NamedColor::BrightWhite | NamedColor::Foreground => rgb(0xe4e4e7),
            _ => rgb(0xd4d4d8),
        },
        Color::Indexed(idx) => match idx {
            1 | 9 => rgb(0xf87171),
            2 | 10 => rgb(0x4ade80),
            3 | 11 => rgb(0xfacc15),
            4 | 12 => rgb(0x60a5fa),
            5 | 13 => rgb(0xc084fc),
            6 | 14 => rgb(0x22d3ee),
            _ => rgb(0xe4e4e7),
        },
    }
}
