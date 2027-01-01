use crate::process::{Cancel, Job, Result};
use egui::{Align2, Color32, Event, FontId, Key, Modifiers, Rect, Sense, Ui, vec2};
use portable_pty::{CommandBuilder, PtySize, native_pty_system};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, Weak,
        mpsc::{self, Receiver, SyncSender},
    },
    thread,
    time::Duration,
};
use vt100::{Color, MouseProtocolEncoding as Encoding, MouseProtocolMode as Mouse, Parser, Screen};

type Point = (u16, u16);
type Shared = Arc<Mutex<Parser<Replies>>>;
type Input = Weak<SyncSender<Vec<u8>>>;
const HISTORY: usize = 2048;
const WHITE: Color32 = Color32::from_rgb(223, 229, 236);
const BLACK: Color32 = Color32::from_rgb(17, 20, 26);

struct Replies {
    tx: Input,
    style: u16,
}
impl vt100::Callbacks for Replies {
    fn unhandled_csi(
        &mut self,
        screen: &mut Screen,
        prefix: Option<u8>,
        _: Option<u8>,
        args: &[&[u16]],
        op: char,
    ) {
        let n = args.first().and_then(|v| v.first()).copied().unwrap_or(0);
        let bytes = match (prefix, n, op) {
            (Some(b' '), _, 'q') => {
                self.style = n;
                return;
            }
            (None, 6, 'n') => {
                let (r, c) = screen.cursor_position();
                format!("\x1b[{};{}R", r + 1, c + 1).into_bytes()
            }
            (None, 5, 'n') => b"\x1b[0n".to_vec(),
            (None, 0, 'c') => b"\x1b[?1;2c".to_vec(),
            _ => return,
        };
        if let Some(tx) = self.tx.upgrade() {
            let _ = tx.try_send(bytes);
        }
    }
}

struct Session {
    state: Shared,
    sender: Arc<SyncSender<Vec<u8>>>,
    input: Receiver<Vec<u8>>,
    resize: Receiver<Point>,
    ctx: egui::Context,
}
impl Session {
    fn run(self, root: PathBuf, command: Vec<String>, cancel: Cancel) -> Result<String> {
        let pair = native_pty_system()
            .openpty(PtySize::default())
            .map_err(|e| e.to_string())?;
        let mut cmd = CommandBuilder::new(&command[0]);
        cmd.args(&command[1..]);
        cmd.cwd(root);
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        let mut reader = pair.master.try_clone_reader().map_err(|e| e.to_string())?;
        let mut writer = pair.master.take_writer().map_err(|e| e.to_string())?;
        cancel.check()?;
        let mut child = pair.slave.spawn_command(cmd).map_err(|e| e.to_string())?;
        drop(pair.slave);
        // Only the live session owns the input channel. Drop it before the
        // master on every exit so the writer can close even with scrollback
        // and the parser still visible in a finished tab.
        let _sender = self.sender;
        let state = self.state;
        let ctx = self.ctx;
        thread::spawn(move || {
            let mut block = [0; 8192];
            loop {
                match reader.read(&mut block) {
                    Ok(0) => break,
                    Ok(n) => {
                        if let Ok(mut vt) = state.lock() {
                            vt.process(&block[..n]);
                        } else {
                            break;
                        }
                        ctx.request_repaint_after(Duration::from_millis(8));
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                };
            }
        });
        thread::spawn(move || {
            while let Ok(bytes) = self.input.recv() {
                if writer
                    .write_all(&bytes)
                    .and_then(|_| writer.flush())
                    .is_err()
                {
                    break;
                }
            }
        });
        let mut reason = None;
        loop {
            match child.try_wait() {
                Ok(Some(status)) => return Ok(format!("Exited · {status}")),
                Err(e) => {
                    reason = Some(e.to_string());
                    break;
                }
                Ok(None) => (),
            }
            if cancel.stopped() {
                break;
            }
            match self.resize.recv_timeout(Duration::from_millis(150)) {
                Ok((rows, cols)) => {
                    if let Err(e) = pair.master.resize(PtySize {
                        rows,
                        cols,
                        ..Default::default()
                    }) {
                        reason = Some(e.to_string());
                        break;
                    }
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => (),
            }
        }
        // Signal the foreground program as well as its supervising shell.
        #[cfg(unix)]
        if let Some(fd) = pair.master.as_raw_fd() {
            // SAFETY: the master owns the fd. Only target a foreground group in
            // the spawned shell's session and never our own process group.
            unsafe {
                let group = libc::tcgetpgrp(fd);
                if group > 1
                    && group != libc::getpgrp()
                    && child
                        .process_id()
                        .is_some_and(|shell| libc::getsid(group) == shell as i32)
                {
                    libc::kill(-group, libc::SIGHUP);
                }
            }
        }
        let _ = child.kill();
        let _ = child.wait();
        Err(reason.unwrap_or_else(|| "Stopped".into()))
    }
}

struct Term {
    name: String,
    parser: Shared,
    input: Input,
    resize: SyncSender<Point>,
    job: Option<Job<String>>,
    status: String,
    selection: Option<(Point, Point)>,
    find: String,
    scroll: f32,
    pending: Option<String>,
    focus: bool,
    widget: Option<egui::Id>,
}
impl Term {
    fn open(ctx: &egui::Context, root: &Path, command: Vec<String>) -> Self {
        let (tx, input) = mpsc::sync_channel(128);
        let sender = Arc::new(tx);
        let tx = Arc::downgrade(&sender);
        let (size, resize) = mpsc::sync_channel(8);
        let parser = Arc::new(Mutex::new(Parser::new_with_callbacks(
            24,
            80,
            HISTORY,
            Replies {
                tx: tx.clone(),
                style: 0,
            },
        )));
        let session = Session {
            state: parser.clone(),
            sender,
            input,
            resize,
            ctx: ctx.clone(),
        };
        let root = root.to_owned();
        let name = command[0].clone();
        let job = Some(Job::spawn(ctx, move |stop| {
            session.run(root, command, stop)
        }));
        Self {
            name,
            parser,
            input: tx,
            resize: size,
            job,
            status: String::new(),
            selection: None,
            find: String::new(),
            pending: None,
            scroll: 0.,
            focus: true,
            widget: None,
        }
    }
    fn send(&mut self, bytes: Vec<u8>) {
        if self.job.is_none() {
            return;
        }
        let Some(input) = self.input.upgrade() else {
            return;
        };
        if bytes.len() > 256 * 1024 || input.try_send(bytes).is_err() {
            self.status = "Input queue full or paste exceeds 256 KiB".into();
        }
    }
    fn show(&mut self, ui: &mut Ui, root: &Path) -> Option<PathBuf> {
        let parser = self.parser.clone();
        let Ok(mut vt) = parser.try_lock() else {
            ui.ctx().request_repaint_after(Duration::from_millis(12));
            return None;
        };
        if let Some(done) = self.job.as_ref().and_then(Job::poll) {
            self.status = done.unwrap_or_else(|e| e);
            self.job = None;
        }
        let mut open = None;
        let style = vt.callbacks().style;
        let screen = vt.screen_mut();
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.find)
                    .hint_text("Find in terminal")
                    .desired_width(135.),
            );
            if ui
                .add_enabled(!self.find.is_empty(), egui::Button::new("Previous"))
                .clicked()
            {
                if !find_previous(screen, &self.find) {
                    self.status = "No match".into();
                } else {
                    self.status.clear();
                }
                self.selection = None;
            }
            if screen.scrollback() > 0 && ui.button("Bottom").clicked() {
                screen.set_scrollback(0);
                self.selection = None;
            }
            if ui
                .add_enabled(self.selection.is_some(), egui::Button::new("Copy"))
                .clicked()
                && let Some(sel) = self.selection
            {
                ui.ctx().copy_text(copy(screen, sel));
            }
            if self.job.is_some() && ui.button("Paste").clicked() {
                self.focus = true;
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            }
            if !self.status.is_empty() {
                ui.label(&self.status);
            }
        });
        if let Some(paste) = self.pending.take() {
            ui.horizontal_wrapped(|ui| {
                ui.label(format!(
                    "Paste {} lines into the shell?",
                    paste.lines().count()
                ))
                .on_hover_text(paste.chars().take(1024).collect::<String>());
                if ui.button("Paste lines").clicked() {
                    self.send(paste_bytes(paste, screen.bracketed_paste()));
                    self.focus = true;
                } else if !ui.button("Discard").clicked() {
                    self.pending = Some(paste);
                }
            });
        }
        let font = FontId::monospace(13.);
        let cell = vec2(ui.fonts_mut(|f| f.glyph_width(&font, 'M')).max(5.), 17.);
        let (rect, r) = ui.allocate_exact_size(
            ui.available_size().max(vec2(1., 1.)),
            Sense::click_and_drag(),
        );
        self.widget = Some(r.id);
        let columns = (rect.width() / cell.x).clamp(2., 500.) as u16;
        let rows = (rect.height() / cell.y).clamp(1., 200.) as u16;
        if (rows, columns) != screen.size() {
            if self.job.is_none() || self.resize.try_send((rows, columns)).is_ok() {
                screen.set_size(rows, columns);
                self.selection = None;
            } else {
                ui.ctx().request_repaint_after(Duration::from_millis(20));
            }
        }
        let (rows, cols) = screen.size();
        let hit = |p: egui::Pos2| -> Point {
            (
                ((p.y - rect.min.y) / cell.y).clamp(0., (rows - 1) as f32) as u16,
                ((p.x - rect.min.x) / cell.x).clamp(0., (cols - 1) as f32) as u16,
            )
        };
        if self.focus || r.clicked() || r.drag_started() {
            r.request_focus();
            self.focus = false;
        }
        let mods = ui.input(|i| i.modifiers);
        let shift = mods.shift;
        let button_flags = 8 * u8::from(mods.alt) + 16 * u8::from(mods.ctrl);
        let mouse = if shift {
            Mouse::None
        } else {
            screen.mouse_protocol_mode()
        };
        if r.hovered() {
            let dy = ui.input(|i| i.raw_scroll_delta.y);
            self.scroll += dy / cell.y;
            let n = (self.scroll as i32).clamp(-100, 100);
            self.scroll -= n as f32;
            if n != 0 {
                self.selection = None;
                if mouse != Mouse::None {
                    if let Some(pos) = r.hover_pos() {
                        for _ in 0..n.unsigned_abs().min(12) {
                            self.send(mouse_bytes(
                                screen,
                                hit(pos),
                                button_flags + if n > 0 { 64 } else { 65 },
                                false,
                            ));
                        }
                    }
                } else {
                    screen.set_scrollback(screen.scrollback().saturating_add_signed(n as isize));
                }
            }
        }
        if mouse == Mouse::None {
            if r.drag_started()
                && let Some(p) = ui.input(|i| i.pointer.press_origin())
            {
                self.selection = Some((hit(p), hit(p)));
            }
            if r.dragged()
                && let Some((_, b)) = self.selection.as_mut()
                && let Some(p) = r.interact_pointer_pos()
            {
                *b = hit(p);
            }
            if r.clicked() {
                self.selection = None;
                if ui.input(|i| i.modifiers.command)
                    && let Some(p) = r.interact_pointer_pos()
                {
                    open = path_at(screen, hit(p), root);
                }
            }
        }
        let events = ui.input(|i| i.events.clone());
        if r.has_focus() {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    r.id,
                    egui::EventFilter {
                        tab: true,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: true,
                    },
                )
            });
        }
        for e in events {
            match e {
                Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    ..
                } if mouse != Mouse::None
                    && rect.contains(pos)
                    && (pressed || mouse != Mouse::Press) =>
                {
                    let b = match button {
                        egui::PointerButton::Primary => 0,
                        egui::PointerButton::Middle => 1,
                        _ => 2,
                    };
                    self.send(mouse_bytes(screen, hit(pos), b + button_flags, !pressed));
                }
                Event::PointerMoved(pos)
                    if rect.contains(pos)
                        && matches!(mouse, Mouse::ButtonMotion | Mouse::AnyMotion) =>
                {
                    let button = ui.input(|i| {
                        if i.pointer.primary_down() {
                            0
                        } else if i.pointer.middle_down() {
                            1
                        } else if i.pointer.secondary_down() {
                            2
                        } else {
                            3
                        }
                    });
                    if button != 3 || mouse == Mouse::AnyMotion {
                        self.send(mouse_bytes(
                            screen,
                            hit(pos),
                            32 + button + button_flags,
                            false,
                        ));
                    }
                }
                _ if !r.has_focus() || self.pending.is_some() => (),
                Event::Copy if self.selection.is_some() => {
                    ui.ctx().copy_text(copy(screen, self.selection.unwrap()))
                }
                Event::Copy => self.send(vec![3]),
                Event::Cut => self.send(vec![24]),
                Event::Paste(s) => {
                    let s = s
                        .replace("\r\n", "\n")
                        .replace('\r', "\n")
                        .chars()
                        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
                        .collect::<String>();
                    if s.len() > 256 * 1024 {
                        self.status = "Paste exceeds 256 KiB".into();
                    } else if s.contains('\n') {
                        self.pending = Some(s);
                    } else {
                        self.send(paste_bytes(s, screen.bracketed_paste()));
                    }
                }
                Event::Text(s) if mods.alt && !mods.ctrl && !cfg!(target_os = "macos") => {
                    self.selection = None;
                    screen.set_scrollback(0);
                    let mut bytes = vec![27];
                    bytes.extend_from_slice(s.as_bytes());
                    self.send(bytes);
                }
                Event::Text(s) | Event::Ime(egui::ImeEvent::Commit(s)) => {
                    self.selection = None;
                    screen.set_scrollback(0);
                    self.send(s.into_bytes());
                }
                Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => {
                    if let Some(bytes) = key_bytes(key, modifiers, screen.application_cursor()) {
                        screen.set_scrollback(0);
                        self.selection = None;
                        self.send(bytes);
                    }
                }
                _ => (),
            }
        }
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 3., BLACK);
        let selection = self.selection.map(ordered);
        for row in 0..rows {
            let found = !self.find.is_empty()
                && screen
                    .contents_between(row, 0, row, cols)
                    .contains(&self.find);
            for col in 0..cols {
                let Some(glyph) = screen.cell(row, col) else {
                    continue;
                };
                if glyph.is_wide_continuation() {
                    continue;
                }
                let pos = rect.min + cell * vec2(col as f32, row as f32);
                let cell_rect = Rect::from_min_size(
                    pos,
                    cell * vec2(if glyph.is_wide() { 2. } else { 1. }, 1.),
                );
                let (mut fg, mut bg) =
                    (color(glyph.fgcolor(), WHITE), color(glyph.bgcolor(), BLACK));
                if glyph.inverse() {
                    std::mem::swap(&mut fg, &mut bg);
                }
                if found {
                    bg = Color32::from_rgb(86, 64, 18);
                }
                if selection.is_some_and(|(a, b)| (a..=b).contains(&(row, col))) {
                    bg = Color32::from_rgb(40, 81, 117);
                }
                if glyph.dim() {
                    fg = fg.gamma_multiply(0.68);
                }
                if bg != BLACK {
                    painter.rect_filled(cell_rect, 0., bg);
                }
                if glyph.has_contents() {
                    painter.text(pos, Align2::LEFT_TOP, glyph.contents(), font.clone(), fg);
                    if glyph.bold() {
                        painter.text(
                            pos + vec2(0.5, 0.),
                            Align2::LEFT_TOP,
                            glyph.contents(),
                            font.clone(),
                            fg,
                        );
                    }
                    if glyph.underline() {
                        painter.hline(cell_rect.x_range(), cell_rect.bottom() - 1., (1., fg));
                    }
                }
                if r.has_focus()
                    && !screen.hide_cursor()
                    && screen.scrollback() == 0
                    && screen.cursor_position() == (row, col)
                {
                    match style {
                        3 | 4 => {
                            painter.hline(cell_rect.x_range(), cell_rect.bottom() - 1., (2., WHITE))
                        }
                        5 | 6 => painter.vline(cell_rect.left(), cell_rect.y_range(), (2., WHITE)),
                        _ => painter.rect_filled(cell_rect, 0., WHITE.gamma_multiply(0.55)),
                    };
                }
            }
        }
        open
    }
}

fn color(c: Color, default: Color32) -> Color32 {
    const ANSI: [u32; 16] = [
        0x181b20, 0xf0727a, 0x8cd6a2, 0xead182, 0x83b6f5, 0xcba4f6, 0x7fdad4, 0xd6dbe4, 0x747e92,
        0xff9d9b, 0xb4e6a9, 0xfbe8b4, 0xa5cbfb, 0xe6c1ff, 0xa2f4e8, 0xffffff,
    ];
    match c {
        Color::Default => default,
        Color::Rgb(r, g, b) => Color32::from_rgb(r, g, b),
        Color::Idx(i @ 0..=15) => {
            let [_, r, g, b] = ANSI[i as usize].to_be_bytes();
            Color32::from_rgb(r, g, b)
        }
        Color::Idx(i @ 16..=231) => {
            let x = i - 16;
            let f = |v: u8| if v == 0 { 0 } else { 55 + 40 * v };
            Color32::from_rgb(f(x / 36), f(x / 6 % 6), f(x % 6))
        }
        Color::Idx(i) => Color32::from_gray(8 + (i - 232) * 10),
    }
}
fn ordered((a, b): (Point, Point)) -> (Point, Point) {
    (a.min(b), a.max(b))
}
fn copy(screen: &Screen, sel: (Point, Point)) -> String {
    let ((a, b), (c, d)) = ordered(sel);
    screen.contents_between(a, b, c, d + 1)
}
fn path_at(screen: &Screen, (r, c): Point, root: &Path) -> Option<PathBuf> {
    let is_word = |col| {
        screen.cell(r, col).is_some_and(|ch| {
            ch.is_wide_continuation()
                || ch.has_contents() && !ch.contents().contains(char::is_whitespace)
        })
    };
    let (mut a, mut b) = (c, c);
    while a > 0 && is_word(a - 1) {
        a -= 1;
    }
    while b < screen.size().1 && is_word(b) {
        b += 1;
    }
    let s = screen.contents_between(r, a, r, b);
    let file = s.trim_matches(['"', '\'', ',', '(', ')']);
    let file = file
        .trim_end_matches(':')
        .rsplitn(3, ':')
        .collect::<Vec<_>>();
    let mut p = file.last()?.to_string();
    for n in file.iter().rev().skip(1) {
        if n.parse::<u32>().is_ok() {
            break;
        }
        p.push(':');
        p.push_str(n);
    }
    if p.is_empty() {
        None
    } else {
        Some(root.join(p))
    }
}
fn find_previous(screen: &mut Screen, q: &str) -> bool {
    let start = screen.scrollback();
    let step = screen.size().0 as usize;
    for first in [start + step, 0] {
        let mut offset = first;
        loop {
            screen.set_scrollback(offset);
            if screen.contents().contains(q) {
                return true;
            }
            if screen.scrollback() != offset || first == 0 && offset >= start {
                break;
            }
            offset += step;
        }
    }
    screen.set_scrollback(start);
    false
}
fn paste_bytes(s: String, bracketed: bool) -> Vec<u8> {
    if bracketed {
        format!("\x1b[200~{s}\x1b[201~").into_bytes()
    } else {
        s.replace('\n', "\r").into_bytes()
    }
}
fn mouse_bytes(screen: &Screen, (r, c): Point, key: u8, up: bool) -> Vec<u8> {
    let enc = screen.mouse_protocol_encoding();
    if enc == Encoding::Sgr {
        return format!(
            "\x1b[<{key};{};{}{}",
            c + 1,
            r + 1,
            if up { 'm' } else { 'M' }
        )
        .into_bytes();
    }
    let mut out = vec![27, b'[', b'M', if up { 35 + (key & 28) } else { 32 + key }];
    for n in [c + 33, r + 33] {
        if enc == Encoding::Utf8 {
            out.extend_from_slice(
                char::from_u32(n as u32)
                    .unwrap_or(' ')
                    .encode_utf8(&mut [0; 4])
                    .as_bytes(),
            );
        } else {
            out.push(n.min(255) as u8);
        }
    }
    out
}
fn key_bytes(key: Key, m: Modifiers, app: bool) -> Option<Vec<u8>> {
    use Key::*;
    let control = |byte| Some(if m.alt { vec![27, byte] } else { vec![byte] });
    let k = key.name().as_bytes();
    if m.ctrl {
        match key {
            Space | Num2 => return control(0),
            OpenBracket | Num3 => return control(27),
            Backslash | Num4 => return control(28),
            CloseBracket | Num5 => return control(29),
            Num6 => return control(30),
            Slash | Minus | Num7 => return control(31),
            Num8 => return control(127),
            Backspace => return control(8),
            _ if k.len() == 1 && k[0].is_ascii_alphabetic() => {
                return control(k[0].to_ascii_uppercase() - 64);
            }
            _ => (),
        }
    }
    let mods = 1 + u8::from(m.shift) + 2 * u8::from(m.alt) + 4 * u8::from(m.ctrl);
    let (code, prefix) = match key {
        ArrowUp => ("A", app),
        ArrowDown => ("B", app),
        ArrowRight => ("C", app),
        ArrowLeft => ("D", app),
        Home => ("H", app),
        End => ("F", app),
        F1 => ("P", true),
        F2 => ("Q", true),
        F3 => ("R", true),
        F4 => ("S", true),
        Enter => return control(13),
        Tab if m.shift => return Some(b"\x1b[Z".to_vec()),
        Tab => return control(9),
        Escape => return control(27),
        Backspace => return control(127),
        _ => {
            let id = match key {
                Insert => 2,
                Delete => 3,
                PageUp => 5,
                PageDown => 6,
                F5 => 15,
                F6 => 17,
                F7 => 18,
                F8 => 19,
                F9 => 20,
                F10 => 21,
                F11 => 23,
                F12 => 24,
                F13 => 25,
                F14 => 26,
                F15 => 28,
                F16 => 29,
                F17 => 31,
                F18 => 32,
                F19 => 33,
                F20 => 34,
                _ => return None,
            };
            return Some(
                if mods == 1 {
                    format!("\x1b[{id}~")
                } else {
                    format!("\x1b[{id};{mods}~")
                }
                .into_bytes(),
            );
        }
    };
    Some(
        if mods != 1 {
            format!("\x1b[1;{mods}{code}")
        } else if prefix {
            format!("\x1bO{code}")
        } else {
            format!("\x1b[{code}")
        }
        .into_bytes(),
    )
}

#[derive(Default)]
pub(crate) struct Terminals {
    tabs: Vec<Term>,
    active: usize,
    split: bool,
    profile: String,
    custom: String,
    warning: String,
}
impl Terminals {
    pub fn focused(&self, ctx: &egui::Context) -> bool {
        ctx.memory(|m| {
            m.focused()
                .is_some_and(|id| self.tabs.iter().any(|t| t.widget == Some(id)))
        })
    }
    pub fn show(
        &mut self,
        ui: &mut Ui,
        root: &Path,
        profiles: &std::collections::BTreeMap<String, Vec<String>>,
    ) -> Option<PathBuf> {
        let mut close = None;
        ui.horizontal_wrapped(|ui| {
            for (n, t) in self.tabs.iter().enumerate() {
                if ui
                    .selectable_label(self.active == n, format!("{} · {}", n + 1, t.name))
                    .clicked()
                {
                    self.active = n;
                }
            }
            egui::ComboBox::from_id_salt("shell")
                .selected_text(if self.profile.is_empty() {
                    "System shell"
                } else {
                    &self.profile
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.profile, String::new(), "System shell");
                    let builtins: &[&str] = if cfg!(windows) {
                        &[
                            "pwsh.exe",
                            "powershell.exe",
                            "cmd.exe",
                            "wsl.exe",
                            "bash.exe",
                        ]
                    } else {
                        &["bash", "zsh", "fish", "sh", "pwsh"]
                    };
                    for p in builtins
                        .iter()
                        .copied()
                        .chain(profiles.keys().map(String::as_str))
                        .chain(["Custom"])
                    {
                        ui.selectable_value(&mut self.profile, p.to_owned(), p);
                    }
                });
            if self.profile == "Custom" {
                ui.add(
                    egui::TextEdit::singleline(&mut self.custom)
                        .desired_width(160.)
                        .hint_text("program args…"),
                );
            }
            if ui
                .add_enabled(self.tabs.len() < 8, egui::Button::new("+ Shell"))
                .clicked()
            {
                let cmd = if self.profile.is_empty() {
                    vec![if cfg!(windows) {
                        "powershell.exe".to_string()
                    } else {
                        std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_owned())
                    }]
                } else if self.profile == "Custom" {
                    shlex::split(&self.custom).unwrap_or_default()
                } else {
                    profiles
                        .get(&self.profile)
                        .cloned()
                        .unwrap_or_else(|| vec![self.profile.clone()])
                };
                if cmd.first().is_none_or(String::is_empty) {
                    self.warning = "Enter a valid program".into();
                } else {
                    self.warning.clear();
                    self.active = self.tabs.len();
                    self.tabs.push(Term::open(ui.ctx(), root, cmd));
                }
            }
            if self.tabs.len() > 1 {
                ui.toggle_value(&mut self.split, "Split");
            }
            if !self.tabs.is_empty()
                && ui
                    .button("Close shell")
                    .on_hover_text("Stops the active shell and closes its terminal")
                    .clicked()
            {
                close = Some(self.active);
            }
            if !self.warning.is_empty() {
                ui.label(&self.warning);
            }
        });
        if let Some(n) = close {
            self.tabs.remove(n);
            self.active = self.active.min(self.tabs.len().saturating_sub(1));
        }
        if self.tabs.is_empty() {
            ui.weak(format!("Open a shell in {}. Shift-drag to select during mouse reporting. Ctrl-click a path to open.",root.display()));
            return None;
        }
        if self.split && self.tabs.len() > 1 {
            let right = (self.active + 1) % self.tabs.len();
            ui.columns(2, |cols| {
                let a = cols[0]
                    .push_id(self.active, |ui| self.tabs[self.active].show(ui, root))
                    .inner;
                let b = cols[1]
                    .push_id(right, |ui| self.tabs[right].show(ui, root))
                    .inner;
                a.or(b)
            })
        } else {
            ui.push_id(self.active, |ui| self.tabs[self.active].show(ui, root))
                .inner
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn screen_protocol() {
        let mut vt = Parser::new(5, 40, 40);
        vt.process(b"\x1b[38;2;1;2;3mabc\x1b[?2004h\x1b[?1002h\x1b[?1006h");
        assert_eq!(
            vt.screen().cell(0, 1).unwrap().fgcolor(),
            Color::Rgb(1, 2, 3)
        );
        assert_eq!(copy(vt.screen(), ((0, 2), (0, 0))), "abc");
        assert_eq!(
            paste_bytes("é".into(), vt.screen().bracketed_paste()),
            "\x1b[200~é\x1b[201~".as_bytes()
        );
        assert_eq!(mouse_bytes(vt.screen(), (1, 2), 0, false), b"\x1b[<0;3;2M");
        vt.process(b"\x1b[?1049hALT");
        assert!(vt.screen().alternate_screen());
        vt.process(b"\x1b[?1049l");
        assert_eq!(vt.screen().contents(), "abc");
        for _ in 0..15 {
            vt.process(b"\r\ntest");
        }
        assert!(find_previous(vt.screen_mut(), "abc"));
        assert_eq!(key_bytes(Key::C, Modifiers::CTRL, false).unwrap(), vec![3]);
    }
    #[cfg(unix)]
    #[test]
    fn shell_accepts_input_and_resizes() {
        use std::time::Instant;
        let ctx = egui::Context::default();
        let mut t = Term::open(&ctx, Path::new("."), vec!["/bin/sh".into(), "-i".into()]);
        t.resize.send((28, 101)).unwrap();
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(6) {
            t.send(b"stty size; printf '\\141\\142\\143\\n'\r".to_vec());
            thread::sleep(Duration::from_millis(100));
            let contents = t.parser.lock().unwrap().screen().contents();
            if contents.contains("28 101") && contents.contains("abc") {
                t.send(b"exit 7\r".to_vec());
                let end = Instant::now();
                loop {
                    if let Some(result) = t.job.as_ref().unwrap().poll() {
                        assert!(result.unwrap().contains('7'));
                        assert!(
                            t.input.upgrade().is_none(),
                            "exited tab kept its input open"
                        );
                        return;
                    }
                    assert!(end.elapsed() < Duration::from_secs(4));
                    thread::sleep(Duration::from_millis(30));
                }
            }
        }
        panic!(
            "No response from shell: {:?}",
            t.job.as_ref().unwrap().poll()
        );
    }
}

#[cfg(all(test, unix))]
mod applications {
    use super::*;
    #[test]
    #[ignore = "requires vi with Vim-compatible -u NONE and -i NONE"]
    fn full_screen_vi_edits_and_exits() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("example.txt");
        std::fs::write(&file, "initial\n").unwrap();
        let ctx = egui::Context::default();
        let mut term = Term::open(
            &ctx,
            root.path(),
            ["vi", "-u", "NONE", "-i", "NONE", "example.txt"]
                .map(String::from)
                .to_vec(),
        );
        let deadline = std::time::Instant::now() + Duration::from_secs(8);
        loop {
            if term
                .parser
                .lock()
                .unwrap()
                .screen()
                .contents()
                .contains("initial")
            {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "vi did not render the file"
            );
            thread::sleep(Duration::from_millis(40));
        }
        term.send(b"ggA-edited\x1b:wq\r".to_vec());
        loop {
            if let Some(done) = term.job.as_ref().unwrap().poll() {
                done.unwrap();
                break;
            }
            assert!(std::time::Instant::now() < deadline, "vi did not exit");
            thread::sleep(Duration::from_millis(40));
        }
        assert_eq!(std::fs::read_to_string(file).unwrap(), "initial-edited\n");
    }
}

#[cfg(test)]
mod protocol_tests {
    use super::*;
    #[test]
    fn key_sequences_preserve_modifiers() {
        for (key, mods, app, want) in [
            (Key::F1, Modifiers::SHIFT, false, b"\x1b[1;2P".as_slice()),
            (Key::F8, Modifiers::ALT, false, b"\x1b[19;3~"),
            (
                Key::PageDown,
                Modifiers::CTRL | Modifiers::SHIFT,
                false,
                b"\x1b[6;6~",
            ),
            (Key::ArrowLeft, Modifiers::NONE, true, b"\x1bOD"),
            (Key::ArrowUp, Modifiers::CTRL, true, b"\x1b[1;5A"),
            (Key::Space, Modifiers::CTRL, false, b"\x00"),
            (Key::Backslash, Modifiers::CTRL, false, b"\x1c"),
            (Key::D, Modifiers::CTRL, false, b"\x04"),
            (Key::W, Modifiers::CTRL | Modifiers::ALT, false, b"\x1b\x17"),
        ] {
            assert_eq!(key_bytes(key, mods, app).as_deref(), Some(want));
        }
    }
    #[test]
    fn cursor_queries_and_cjk_with_fragmented_sequences() {
        let (tx, rx) = mpsc::sync_channel(16);
        let sender = Arc::new(tx);
        let mut vt = Parser::new_with_callbacks(
            8,
            300,
            10,
            Replies {
                tx: Arc::downgrade(&sender),
                style: 0,
            },
        );
        for byte in "猫e\u{301}\x1b[6n\x1b[5n\x1b[5 q".as_bytes() {
            vt.process(&[*byte]);
        }
        assert_eq!(vt.screen().cursor_position(), (0, 3));
        assert!(vt.screen().cell(0, 1).unwrap().is_wide_continuation());
        assert_eq!(vt.screen().cell(0, 2).unwrap().contents(), "e\u{301}");
        assert_eq!(rx.try_recv().unwrap(), b"\x1b[1;4R");
        assert_eq!(rx.try_recv().unwrap(), b"\x1b[0n");
        assert_eq!(vt.callbacks().style, 5);
        for shape in 0..=6 {
            vt.process(format!("\x1b[{shape} q").as_bytes());
            assert_eq!(vt.callbacks().style, shape);
        }
        vt.process(b"\x1b[?1003h\x1b[?1006h");
        assert_eq!(
            mouse_bytes(vt.screen(), (1, 250), 50, false),
            b"\x1b[<50;251;2M"
        );
        assert_eq!(
            mouse_bytes(vt.screen(), (7, 250), 17, true),
            b"\x1b[<17;251;8m"
        );
    }
    #[cfg(unix)]
    #[test]
    #[ignore = "requires bash, zsh and fish"]
    fn shell_profiles_use_a_real_tty() {
        let ctx = egui::Context::default();
        for (name, args) in [
            ("bash", vec!["--noprofile", "--norc"]),
            ("zsh", vec!["-f"]),
            ("fish", vec!["--no-config"]),
        ] {
            let mut cmd = vec![name.to_owned()];
            cmd.extend(args.into_iter().map(String::from));
            cmd.extend([
                "-c".into(),
                "test -t 0 && test -t 1 && printf 'SIGIL-PTY-猫'".into(),
            ]);
            let t = Term::open(&ctx, Path::new("."), cmd);
            let start = std::time::Instant::now();
            let mut exit = None;
            loop {
                if exit.is_none() {
                    exit = t.job.as_ref().unwrap().poll();
                }
                let output = t.parser.lock().unwrap().screen().contents();
                if let Some(Ok(_)) = exit
                    && output.contains("SIGIL-PTY-猫")
                {
                    break;
                }
                assert!(
                    start.elapsed() < Duration::from_secs(8),
                    "{name}: {output:?}, {exit:?}"
                );
                thread::sleep(Duration::from_millis(20));
            }
        }
    }

    #[test]
    #[ignore = "uses installed platform shells in real native PTYs"]
    fn interactive_platform_profiles() {
        let ctx = egui::Context::default();
        let work = tempfile::tempdir().unwrap();
        let cwd = work.path();
        #[cfg(windows)]
        std::fs::write(cwd.join("probe.cmd"),b"@echo off\r\necho INPUT-READY\r\nset /p item=\r\nset /a answer=item+2 >nul\r\necho SIGIL-ANSWER-%answer%\r\n>answer.txt echo %answer%\r\nexit /b 0\r\n").unwrap();
        #[cfg(windows)]
        let profiles = [
            vec!["cmd.exe", "/D", "/Q", "/C", "probe.cmd"],
            vec![
                "powershell.exe",
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                concat!(
                    "$ErrorActionPreference='Stop'; [Console]::WriteLine('INPUT-READY'); ",
                    "while ([Console]::WindowWidth -ne 92) { [Threading.Thread]::Sleep(20) }; ",
                    "[Console]::WriteLine('RESIZE-READY'); $n = [int][Console]::ReadLine() + 2; ",
                    "[IO.File]::WriteAllText([IO.Path]::Combine($PWD.Path,'answer.txt'), [string]$n); ",
                    "[Console]::WriteLine('SIGIL-ANSWER-' + $n); exit 0"
                ),
            ],
        ];
        #[cfg(not(windows))]
        let profiles = {
            let probe = "test -t 0 && test -t 1 || exit 1; echo INPUT-READY; read -r n; echo SIGIL-ANSWER-$((n+2)); echo $((n+2)) > answer.txt";
            #[cfg(target_os = "macos")]
            {
                [
                    vec!["/bin/bash", "--noprofile", "--norc", "-c", probe],
                    vec!["/bin/zsh", "-f", "-c", probe],
                ]
            }
            #[cfg(not(target_os = "macos"))]
            {
                [vec!["/bin/bash", "--noprofile", "--norc", "-c", probe]]
            }
        };
        for profile in profiles {
            let name = profile[0];
            let mut term = Term::open(&ctx, cwd, profile.into_iter().map(String::from).collect());
            let deadline = std::time::Instant::now() + Duration::from_secs(30);
            let mut resized = false;
            let mut sent = false;
            let mut exit = None;
            loop {
                let screen = term.parser.lock().unwrap().screen().contents();
                if !resized && screen.contains("INPUT-READY") {
                    term.resize.try_send((25, 92)).unwrap();
                    resized = true;
                }
                if resized && !sent && (name != "powershell.exe" || screen.contains("RESIZE-READY"))
                {
                    term.send(b"40\r".to_vec());
                    sent = true;
                }
                if exit.is_none() {
                    exit = term.job.as_ref().unwrap().poll()
                }
                if let Some(ref result) = exit {
                    let status = result.as_ref().unwrap_or_else(|e| panic!("{name} · {e}"));
                    assert!(status.ends_with("Success"), "{name} {status} · {screen:?}");
                    assert!(term.input.upgrade().is_none(), "{name} input still open");
                    if sent && screen.contains("SIGIL-ANSWER-42") {
                        break;
                    }
                }
                assert!(
                    std::time::Instant::now() < deadline,
                    "{name} · {screen:?} · {exit:?} · resized={resized} sent={sent} open={}",
                    term.input.upgrade().is_some()
                );
                thread::sleep(Duration::from_millis(25));
            }
            let output = cwd.join("answer.txt");
            assert_eq!(std::fs::read_to_string(&output).unwrap().trim(), "42");
            std::fs::remove_file(output).unwrap();
        }
    }
}
