//! 이지: EPUB·PDF·TXT·MD를 바로 띄워 보고 Esc로 닫는 빠른 보기.
//! EPUB은 S 키로 원본 서식(WebView2) 보기로 바꿀 수 있습니다.
#![windows_subsystem = "windows"]

mod css;
mod flow;
mod md;
mod pdf;
mod store;
mod view;
mod web;

use eframe::egui::{
    self, Align2, Color32, FontFamily, FontId, Key, Pos2, Rect, Sense, TextureOptions, Vec2,
    ViewportCommand,
};
use flow::FlowDoc;
use pdf::{CtxSlot, PdfHandle, PdfMsg};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use store::{Pos, State};
use view::{FlowView, PAD_BOT, PAD_SIDE, PAD_TOP, PdfView, Sty, spinner};

/// 앱 이름은 여기 한 곳에서 정합니다.
const APP_NAME: &str = "이지";

struct Theme {
    name: &'static str,
    bg: Color32,
    fg: Color32,
    muted: Color32,
    dark: bool,
}
const THEMES: [Theme; 4] = [
    Theme {
        name: "밝게",
        bg: Color32::from_rgb(255, 255, 255),
        fg: Color32::from_rgb(28, 28, 28),
        muted: Color32::from_rgb(125, 125, 130),
        dark: false,
    },
    Theme {
        name: "세피아",
        bg: Color32::from_rgb(245, 236, 217),
        fg: Color32::from_rgb(59, 47, 32),
        muted: Color32::from_rgb(138, 122, 98),
        dark: false,
    },
    Theme {
        name: "어둡게",
        bg: Color32::from_rgb(30, 31, 34),
        fg: Color32::from_rgb(212, 212, 212),
        muted: Color32::from_rgb(141, 143, 150),
        dark: true,
    },
    Theme {
        name: "검정",
        bg: Color32::from_rgb(0, 0, 0),
        fg: Color32::from_rgb(184, 184, 184),
        muted: Color32::from_rgb(119, 119, 119),
        dark: true,
    },
];
const VIEWS: [&str; 3] = ["스크롤", "한 쪽", "두 쪽"];
/// 아래쪽 스크롤 막대(책 전체 위치) 높이
const SEEK_H: f32 = 22.0;
const HELP: &[(&str, &str)] = &[
    ("→ ← Space PageDown/Up", "한 화면씩 넘기기"),
    ("↑ ↓ / 휠", "조금씩 움직이기"),
    ("Home / End", "처음 / 끝"),
    (
        "1  2  3  (또는 V)",
        "보기: 스크롤 / 한 쪽(높이 맞춤) / 두 쪽",
    ),
    ("S", "EPUB 원본 서식(웹뷰) ↔ 빠른 보기"),
    ("+  −  0", "글자 크기·확대"),
    ("T", "목차"),
    ("D", "테마"),
    ("Backspace", "링크로 이동한 뒤 돌아가기"),
    ("F", "고딕 ↔ 명조 (빠른 보기)"),
    (
        "끌기 · Ctrl+C",
        "빠른 보기에서 글 고르기 · 복사 (Esc나 누르기로 풀기)",
    ),
    ("I", "어두운 테마에서 PDF 색 반전"),
    ("F11", "전체화면"),
    ("Ctrl+O", "파일 열기"),
    ("Esc", "닫기"),
    ("아래 막대", "누르거나 끌어서 책 전체에서 원하는 위치로"),
];

enum Content {
    /// 파일 없이 켰을 때: 안내만
    Library,
    Loading,
    Error(String),
    Flow(FlowView),
    Pdf(PdfView),
    /// EPUB 원본 서식 보기 (웹뷰)
    Web(web::WebBook),
}

#[derive(Clone, Copy, PartialEq)]
enum Act {
    Next,
    Prev,
    Up,
    Down,
    Home,
    End,
    Bigger,
    Smaller,
    ResetSize,
    Theme,
    Font,
    Invert,
    Toc,
    Help,
    Fullscreen,
    Open,
    Close,
    View(u8),
    CycleView,
    Styled,
    Back,
    ClickLink,
    Bar,
    Copy,
}

enum Step {
    Wait(f64),
    Goto(f32),
    Do(Act),
    TocJump(usize),
    Shot(PathBuf),
    Sel(Pos2, Pos2),
    Quit,
}

struct App {
    ahead: Option<view::Ahead>,
    /// 원본 서식으로 바꿀 때 보관해 둔 같은 책의 빠른 보기. 돌아올 때 파일을 다시 읽고 조판하지 않고 그대로 씁니다.
    stash: Option<FlowView>,
    /// 원본 서식 보기용 웹뷰 설정(데이터 폴더). 한 번 만들어 계속 씁니다.
    web_ctx: Option<wry::WebContext>,
    /// 원본 서식 보기를 쓸 수 없으면 단순 보기로
    web_off: bool,
    bar_h: f32,
    notice: Option<String>,
    t0: Instant,
    state: State,
    slot: CtxSlot,
    path: Option<PathBuf>,
    key: String,
    title: String,
    content: Content,
    flow_rx: Option<Receiver<(Result<FlowDoc, String>, bool)>>,
    /// TXT 앞부분만 먼저 보여 주는 중
    preview: bool,
    pdf_wait: Option<PdfHandle>,
    load_at: Instant,
    load_info: String,
    label: String,
    pill: String,
    pill_at: f64,
    show_toc: bool,
    show_help: bool,
    bar_hold: bool,
    fullscreen: bool,
    /// 창이 지금 최대화돼 있는지 (최대화 크기를 보통 크기로 저장하지 않게)
    maximized: bool,
    dirty_at: Option<f64>,
    timed: bool,
    win: Vec2,
    /// 창 왼쪽 위 위치 (최대화·전체화면이 아닐 때만 갱신)
    win_pos: Option<Pos2>,
    wheel_acc: f32,
    queued: Vec<Act>,
    script: Vec<Step>,
    wait_until: f64,
    shot_busy: Arc<AtomicBool>,
}

fn pdfium_path() -> PathBuf {
    if let Some(p) = std::env::var_os("EJI_PDFIUM") {
        return PathBuf::from(p);
    }
    let dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_default();
    dir.join(if cfg!(windows) {
        "pdfium.dll"
    } else if cfg!(target_os = "macos") {
        "libpdfium.dylib"
    } else {
        "libpdfium.so"
    })
}

/// 점검용: 느린 드라이브 흉내 (EJI_SLOW_MS)
pub fn slow() {
    if let Some(ms) = std::env::var("EJI_SLOW_MS")
        .ok()
        .and_then(|v| v.parse().ok())
    {
        std::thread::sleep(Duration::from_millis(ms));
    }
}

impl App {
    /// 파일 열기를 시작합니다. 읽기와 해석은 별도 스레드에서 하므로 창은 바로 뜹니다.
    /// 새 책을 엽니다. 마지막 설정과 상관없이 EPUB은 늘 단순 보기(빠른 보기)로 엽니다.
    fn open(&mut self, path: PathBuf) {
        self.state.settings.styled = false;
        self.reopen(path);
    }
    /// 같은 책을 그 자리에서 다시 엽니다 (원본 서식 ↔ 단순 보기 전환 등). 서식 설정은 그대로 둡니다.
    fn reopen(&mut self, path: PathBuf) {
        self.save_pos();
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let same = store::book_key(&path) == self.key;
        // 원본 서식에서 보던 자리 (보관한 빠른 보기로 돌아올 때 맞춤)
        let left_web = matches!(self.content, Content::Web(_));
        let web_at = match &self.content {
            Content::Web(w) if w.ready => Some((w.s, w.sf)),
            _ => None,
        };
        // 같은 책을 빠른 보기 → 원본 서식으로 바꿀 때는 빠른 보기(조판·그림·미리 읽기 일꾼)를 보관해 둡니다.
        // 보관한 것은 원본 서식에서 바로 돌아올 때만 씁니다.
        let to_web = ext == "epub" && self.state.settings.styled && !self.web_off;
        let keep = same && to_web && matches!(&self.content, Content::Flow(v) if v.epub);
        let back = (same && left_web).then(|| self.stash.take()).flatten();
        self.stash = None;
        if keep {
            if let Content::Flow(v) = std::mem::replace(&mut self.content, Content::Loading) {
                self.stash = Some(v);
            }
        }
        self.key = store::book_key(&path);
        self.title = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.flow_rx = None;
        self.pdf_wait = None;
        self.show_toc = false;
        self.show_help = false;
        self.preview = false;
        self.timed = false;
        self.path = Some(path.clone());
        self.label.clear();
        if !matches!(ext.as_str(), "epub" | "pdf" | "txt" | "md" | "markdown") {
            self.content = Content::Error("EPUB·PDF·TXT·MD 파일만 열 수 있습니다".into());
            return;
        }
        self.content = Content::Loading;
        self.load_at = Instant::now();
        let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        self.load_info = if size >= 1 << 20 {
            format!("{} · {:.0}MB", self.title, size as f64 / 1048576.0)
        } else {
            self.title.clone()
        };

        // 읽던 자리 기억용 기록. 다른 창에서 이 책을 읽었을 수 있으니 파일의 최신 기록을 먼저 받아옵니다.
        self.state.refresh();
        self.state.touch(&self.key);
        let book = self.state.books.entry(self.key.clone()).or_default();
        book.path = path.to_string_lossy().into_owned();
        if book.title.is_empty() {
            book.title = self.title.clone();
        }
        book.kind = ext.clone();
        book.t = store::now();
        let src = path;

        if ext == "pdf" {
            self.pdf_wait = Some(pdf::spawn(src, pdfium_path(), self.slot.clone()));
            return;
        }
        // EPUB 원본 서식: 웹뷰로 책의 HTML·CSS를 그대로 그립니다. 빠른 보기(단순 보기)는 아래 자체 조판.
        if ext == "epub" && self.state.settings.styled && !self.web_off {
            match web::available() {
                Ok(()) => {
                    let p = self.state.pos.get(&self.key).copied().unwrap_or_default();
                    let cfi = self
                        .state
                        .books
                        .get(&self.key)
                        .map(|b| b.cfi.clone())
                        .unwrap_or_default();
                    let start = if !cfi.is_empty() {
                        serde_json::json!({ "cfi": cfi })
                    } else {
                        serde_json::json!({ "s": p.s, "sf": p.sf })
                    };
                    self.content = Content::Web(web::WebBook::new(src.clone(), start));
                    return;
                }
                Err(e) => {
                    self.web_off = true;
                    self.notice = Some(format!(
                        "원본 서식 보기를 쓸 수 없어 단순 보기로 엽니다 ({e})"
                    ));
                }
            }
        }
        // 원본 서식에서 빠른 보기로 돌아옴: 보관해 둔 빠른 보기를 원본 서식에서 보던 자리로 옮겨 씁니다 (파일 읽기 없음).
        if let Some(mut v) = back.filter(|_| ext == "epub") {
            if let Some((s, sf)) = web_at {
                v.goto_section_frac(s, sf);
            }
            self.content = Content::Flow(v);
            return;
        }
        let (tx, rx) = channel();
        let slot = self.slot.clone();
        self.flow_rx = Some(rx);
        let start = self.state.pos.get(&self.key).map_or(0, |p| p.s);
        let ahead = (ext == "epub").then(|| {
            let (ask_tx, ask_rx) = channel();
            let (got_tx, got_rx) = channel();
            self.ahead = Some(view::Ahead {
                ask: ask_tx,
                got: got_rx,
                asked: HashSet::new(),
            });
            (ask_rx, got_tx)
        });
        std::thread::spawn(move || {
            slow();
            let wake = || {
                if let Some(ctx) = slot.lock().unwrap().as_ref() {
                    ctx.request_repaint();
                }
            };
            if ext == "epub" {
                // 첫 화면에 쓸 장과 그림은 여기서 미리 읽고 풀어 둡니다. (화면 스레드가 드라이브를 기다리며 멈추지 않게)
                let doc = FlowDoc::from_epub(&src).map(|mut d| {
                    d.prepare(start);
                    d
                });
                let ok = doc.is_ok();
                let _ = tx.send((doc, false));
                wake();
                // 이어서 다음 장들을 뒤에서 미리 읽는 일꾼이 됩니다.
                if let (true, Some((ask, got))) = (ok, ahead) {
                    if let Ok(mut d) = FlowDoc::from_epub(&src) {
                        // 쌓인 부탁은 가장 최근 것부터 (스크롤 막대를 빨리 끌면 마지막 자리가 먼저 오게)
                        let mut queue: Vec<usize> = Vec::new();
                        loop {
                            if queue.is_empty() {
                                match ask.recv() {
                                    Ok(s) => queue.push(s),
                                    Err(_) => break,
                                }
                            }
                            while let Ok(s) = ask.try_recv() {
                                queue.retain(|x| *x != s);
                                queue.push(s);
                            }
                            let Some(s) = queue.pop() else { continue };
                            if let Some(p) = d.export(s) {
                                if got.send(p).is_err() {
                                    break;
                                }
                                // 화면이 쉬고 있어도 바로 다시 그리게
                                wake();
                            }
                        }
                    }
                }
                return;
            }
            // MD: 통째로 읽어 서식을 입힙니다 (문서 안의 그림도 여기서 미리 풂).
            if matches!(ext.as_str(), "md" | "markdown") {
                use std::io::Read;
                let doc = store::open_raw(&src)
                    .and_then(|mut f| {
                        let mut b = Vec::new();
                        f.read_to_end(&mut b).map(|_| b)
                    })
                    .map(|b| FlowDoc::from_markdown(&b, &src))
                    .map_err(|e| format!("파일을 읽을 수 없습니다: {e}"));
                let _ = tx.send((doc, false));
                wake();
                return;
            }
            // TXT: 큰 파일은 앞부분을 먼저 보여 주고, 나머지를 이어서 읽습니다.
            use std::io::Read;
            let result = (|| -> std::io::Result<Vec<u8>> {
                let mut f = store::open_raw(&src)?;
                let len = f.len();
                let mut bytes = Vec::with_capacity(len as usize + 1);
                if len > 768 * 1024 {
                    f.by_ref().take(256 * 1024).read_to_end(&mut bytes)?;
                    let utf16 =
                        bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]);
                    if let Some(cut) = bytes.iter().rposition(|c| *c == b'\n').filter(|_| !utf16) {
                        let _ = tx.send((Ok(FlowDoc::from_txt(&bytes[..cut])), true));
                        wake();
                    }
                }
                f.read_to_end(&mut bytes)?;
                Ok(bytes)
            })();
            let _ = tx.send((
                result
                    .map(|b| FlowDoc::from_txt(&b))
                    .map_err(|e| format!("파일을 읽을 수 없습니다: {e}")),
                false,
            ));
            wake();
        });
    }
    fn poll(&mut self) {
        if let Some(rx) = &self.flow_rx {
            if let Ok((r, partial)) = rx.try_recv() {
                if !partial {
                    self.flow_rx = None;
                }
                // 앞부분 미리 보기 중에 이미 읽기 시작했다면 그 자리를 유지합니다.
                let moved = match &self.content {
                    Content::Flow(v) if self.preview && (v.b > 0 || v.off > 0.0) => Some(v.pos()),
                    _ => None,
                };
                self.preview = partial;
                self.content = match r {
                    Ok(doc) => {
                        if !doc.title.is_empty() {
                            self.title = doc.title.clone();
                            if let Some(b) = self.state.books.get_mut(&self.key) {
                                b.title = self.title.clone();
                            }
                        }
                        let mut v = FlowView::new(
                            doc,
                            moved.or_else(|| self.state.pos.get(&self.key).copied()),
                        );
                        if let Some(a) = self.ahead.take() {
                            v.set_ahead(a);
                        }
                        Content::Flow(v)
                    }
                    Err(e) => Content::Error(e),
                };
            }
        }
        if let Some(h) = &self.pdf_wait {
            match h.rx.try_recv() {
                Ok(PdfMsg::Opened { sizes, toc }) => {
                    let p = self.state.pos.get(&self.key).copied().unwrap_or_default();
                    let page = p.s.min(sizes.len() - 1);
                    let h = self.pdf_wait.take().unwrap();
                    self.content =
                        Content::Pdf(PdfView::new(h, sizes, toc, page, p.f.clamp(0.0, 1.0)));
                }
                Ok(PdfMsg::Failed(e)) => {
                    self.pdf_wait = None;
                    self.content = Content::Error(e);
                }
                _ => {}
            }
        }
    }
    fn cur_pos(&self) -> Option<Pos> {
        match &self.content {
            Content::Flow(v) => Some(v.pos()),
            Content::Pdf(v) => Some(Pos {
                s: v.page,
                b: 0,
                f: v.frac,
                t: store::now(),
                sf: 0.0,
            }),
            Content::Web(w) if w.ready => Some(Pos {
                s: w.s,
                b: 0,
                f: 0.0,
                t: store::now(),
                sf: w.sf,
            }),
            _ => None,
        }
    }
    fn save_pos(&mut self) {
        if self.preview {
            return;
        }
        let frac = match &mut self.content {
            Content::Flow(v) => v.fraction(),
            Content::Pdf(v) => v.fraction(),
            Content::Web(w) if w.ready => w.fraction(),
            _ => return,
        };
        self.state.touch(&self.key);
        if let Some(p) = self.cur_pos() {
            self.state.pos.insert(self.key.clone(), p);
        }
        let cfi = match &self.content {
            Content::Web(w) => Some(w.cfi.clone()),
            Content::Flow(v) if v.epub => Some(String::new()),
            _ => None,
        };
        if let Some(b) = self.state.books.get_mut(&self.key) {
            b.frac = frac;
            if let Some(c) = cfi {
                b.cfi = c;
            }
        }
    }
    fn save(&mut self) {
        self.save_pos();
        if !self.fullscreen {
            self.state.settings.maximized = self.maximized;
            if !self.maximized && self.win.x > 0.0 {
                self.state.settings.win_w = self.win.x;
                self.state.settings.win_h = self.win.y;
            }
            if let Some(p) = self.win_pos.filter(|_| !self.maximized) {
                self.state.settings.win_x = Some(p.x);
                self.state.settings.win_y = Some(p.y);
            }
        }
        self.state.save();
        self.dirty_at = None;
    }
    fn say(&mut self, text: impl Into<String>, now: f64) {
        self.pill = text.into();
        self.pill_at = now;
    }
    /// 파일 없이 켰을 때의 안내 화면
    fn library(&mut self, ui: &mut egui::Ui, th: &Theme) {
        ui.add_space((self.win.y * 0.3).max(40.0));
        ui.vertical_centered(|ui| {
            ui.label(
                egui::RichText::new(APP_NAME)
                    .size(26.0)
                    .strong()
                    .color(th.fg),
            );
            ui.add_space(8.0);
            ui.label(
                egui::RichText::new(
                    "EPUB·PDF·TXT·MD 파일을 이 창에 끌어다 놓거나 Ctrl+O를 누르세요.",
                )
                .color(th.muted),
            );
            ui.add_space(10.0);
            if ui.button("파일 열기  Ctrl+O").clicked() {
                self.queued.push(Act::Open);
            }
            if ui.button("단축키  F1").clicked() {
                self.queued.push(Act::Help);
            }
        });
    }

    /// 마우스를 화면 위쪽에 대면 나오는 도구 막대
    fn bar(&mut self, ctx: &egui::Context, th: &Theme) -> f32 {
        let set = self.state.settings.clone();
        let epub = matches!(&self.content, Content::Flow(v) if v.epub)
            || matches!(self.content, Content::Web(_));
        let pdf = matches!(self.content, Content::Pdf(_));
        let web = matches!(self.content, Content::Web(_));
        let mut q = Vec::new();
        let label = self.label.clone();
        let r = egui::Area::new(egui::Id::unique("bar"))
            .order(egui::Order::Foreground)
            .fixed_pos(Pos2::ZERO)
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(th.bg.gamma_multiply(0.97))
                    .inner_margin(egui::Margin::symmetric(10, 7))
                    .stroke(egui::Stroke::new(1.0, th.muted.gamma_multiply(0.3)))
                    .show(ui, |ui| {
                        ui.set_width(self.win.x - 20.0);
                        ui.horizontal_wrapped(|ui| {
                            if ui.button("목차").on_hover_text("T").clicked() {
                                q.push(Act::Toc);
                            }
                            ui.separator();
                            for (i, name) in VIEWS.iter().enumerate() {
                                if ui
                                    .selectable_label(set.view as usize == i, *name)
                                    .on_hover_text(
                                        [
                                            "1 · 이어서 스크롤",
                                            "2 · 화면 높이에 맞춰 한 쪽씩",
                                            "3 · 책처럼 두 쪽씩",
                                        ][i],
                                    )
                                    .clicked()
                                {
                                    q.push(Act::View(i as u8));
                                }
                            }
                            ui.separator();
                            if epub
                                && ui
                                    .selectable_label(set.styled, "원본 서식")
                                    .on_hover_text("S · 웹뷰로 책의 서식 그대로. 끄면 빠른 보기")
                                    .clicked()
                            {
                                q.push(Act::Styled);
                            }
                            if ui.button(if pdf { "축소" } else { "가−" }).clicked() {
                                q.push(Act::Smaller);
                            }
                            if ui.button(if pdf { "확대" } else { "가+" }).clicked() {
                                q.push(Act::Bigger);
                            }
                            if ui
                                .button(format!("테마: {}", th.name))
                                .on_hover_text("D")
                                .clicked()
                            {
                                q.push(Act::Theme);
                            }
                            if !pdf
                                && !web
                                && ui
                                    .button(if set.serif { "명조" } else { "고딕" })
                                    .on_hover_text("F")
                                    .clicked()
                            {
                                q.push(Act::Font);
                            }
                            ui.separator();
                            if ui.button("?").on_hover_text("F1 · 단축키").clicked() {
                                q.push(Act::Help);
                            }
                            if web && !label.is_empty() {
                                ui.separator();
                                ui.label(egui::RichText::new(&label).color(th.muted));
                            }
                        });
                    });
            });
        if !q.is_empty() {
            self.queued.extend(q);
            ctx.request_repaint();
        }
        r.response.rect.height()
    }
}

/// 이미 읽은 글꼴 파일: (파일, 글꼴 번호) → 내용. 같은 파일을 여러 이름으로 쓸 때 한 번만 읽고 함께 씁니다
/// (명조 모드에서 맑은 고딕이 메뉴용과 "본문과 다른 글꼴"로 두 번 읽히던 것).
type FontFiles = std::collections::HashMap<(String, u32), Arc<egui::FontData>>;
fn load_font(seen: &mut FontFiles, cands: &[(&str, u32)]) -> Option<Arc<egui::FontData>> {
    let win = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    cands.iter().find_map(|(p, idx)| {
        let key = (p.to_string(), *idx);
        if let Some(d) = seen.get(&key) {
            return Some(d.clone());
        }
        let path = if cfg!(windows) {
            format!("{win}\\Fonts\\{p}")
        } else {
            p.to_string()
        };
        let mut d = egui::FontData::from_owned(std::fs::read(path).ok()?);
        d.index = *idx;
        let d = Arc::new(d);
        seen.insert(key, d.clone());
        Some(d)
    })
}
fn set_fonts(ctx: &egui::Context, serif: bool) {
    let (body, bold): (&[(&str, u32)], &[(&str, u32)]) = if cfg!(windows) {
        if serif {
            (
                &[("batang.ttc", 0), ("malgun.ttf", 0)],
                &[("malgunbd.ttf", 0)],
            )
        } else {
            (
                &[("malgun.ttf", 0), ("gulim.ttc", 0)],
                &[("malgunbd.ttf", 0)],
            )
        }
    } else if serif {
        (
            &[
                ("/System/Library/Fonts/Supplemental/AppleMyungjo.ttf", 0),
                ("/System/Library/Fonts/AppleSDGothicNeo.ttc", 0),
            ],
            &[("/System/Library/Fonts/AppleSDGothicNeo.ttc", 6)],
        )
    } else {
        (
            &[
                ("/System/Library/Fonts/AppleSDGothicNeo.ttc", 0),
                ("/System/Library/Fonts/Supplemental/AppleGothic.ttf", 0),
            ],
            &[("/System/Library/Fonts/AppleSDGothicNeo.ttc", 6)],
        )
    };
    let mut seen = FontFiles::new();
    let mut defs = egui::FontDefinitions::default();
    let fallback = defs
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let mut body_list = fallback.clone();
    let mut bold_list = fallback.clone();
    if let Some(d) = load_font(&mut seen, body) {
        defs.font_data.insert("body".into(), d);
        body_list.insert(0, "body".into());
        bold_list.insert(0, "body".into());
    }
    if let Some(d) = load_font(&mut seen, bold) {
        defs.font_data.insert("bold".into(), d);
        bold_list.insert(0, "bold".into());
    }
    // 메뉴·목차 글자는 항상 고딕
    let mut ui_list = fallback;
    if serif {
        if let Some(d) = load_font(
            &mut seen,
            if cfg!(windows) {
                &[("malgun.ttf", 0)]
            } else {
                &[("/System/Library/Fonts/AppleSDGothicNeo.ttc", 0)]
            },
        ) {
            defs.font_data.insert("ui".into(), d);
            ui_list.insert(0, "ui".into());
        }
    } else {
        ui_list = body_list.clone();
    }
    // 본문과 다른 글꼴(책이 제목·상자 등에 본문과 다른 글꼴을 지정한 부분): 본문이 명조면 고딕, 고딕이면 명조
    let mut alt_list = body_list.clone();
    let alt: &[(&str, u32)] = if cfg!(windows) {
        if serif {
            &[("malgun.ttf", 0)]
        } else {
            &[("batang.ttc", 0)]
        }
    } else if serif {
        &[("/System/Library/Fonts/AppleSDGothicNeo.ttc", 0)]
    } else {
        &[("/System/Library/Fonts/Supplemental/AppleMyungjo.ttf", 0)]
    };
    if let Some(d) = load_font(&mut seen, alt) {
        defs.font_data.insert("alt".into(), d);
        alt_list.insert(0, "alt".into());
    }
    // 고정폭 글꼴(코드 등)에 한글이 없으므로 본문 글꼴로 이어 받기
    if defs.font_data.contains_key("body") {
        defs.families
            .entry(FontFamily::Monospace)
            .or_default()
            .push("body".into());
    }
    // 본문 글꼴에 없는 기호(◦ ❖ ✓ ☞ 등)는 기호 글꼴로. 맨 뒤에 두어 다른 글자에는 영향 없음
    if let Some(d) = load_font(
        &mut seen,
        if cfg!(windows) {
            &[("seguisym.ttf", 0)]
        } else {
            &[("/System/Library/Fonts/Apple Symbols.ttf", 0)]
        },
    ) {
        defs.font_data.insert("sym".into(), d);
        for l in [&mut body_list, &mut bold_list, &mut ui_list, &mut alt_list] {
            l.push("sym".into());
        }
        defs.families
            .entry(FontFamily::Monospace)
            .or_default()
            .push("sym".into());
    }
    defs.families.insert(FontFamily::Proportional, ui_list);
    defs.families
        .insert(FontFamily::Name("body".into()), body_list);
    defs.families
        .insert(FontFamily::Name("bold".into()), bold_list);
    defs.families
        .insert(FontFamily::Name("alt".into()), alt_list);
    ctx.set_fonts(defs);
}

impl eframe::App for App {
    fn clear_color(&self, _v: &egui::Visuals) -> [f32; 4] {
        THEMES[self.state.settings.theme % 4]
            .bg
            .to_normalized_gamma_f32()
    }
    fn on_exit(&mut self) {
        self.save();
    }
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let f0 = Instant::now();
        let ctx = ui.ctx().clone();
        self.poll();
        let now = ctx.input(|i| i.time);
        if let Some(n) = self.notice.take() {
            self.say(n, now);
        }

        // ----- 입력 -----
        let mut acts: Vec<Act> = std::mem::take(&mut self.queued);
        let typing = ctx.egui_wants_keyboard_input();
        let (wheel, dropped, moved, win, hover) = ctx.input(|i| {
            let m = i.modifiers;
            let cmd = m.ctrl || m.command;
            // Ctrl+C: egui가 복사 이벤트로 바꿔 주기도 하고 키로 오기도 함
            if !typing
                && (i.events.iter().any(|e| matches!(e, egui::Event::Copy))
                    || (cmd && i.key_pressed(Key::C)))
            {
                acts.push(Act::Copy);
            }
            let mut k = |key: Key, a: Act| {
                if i.key_pressed(key) {
                    acts.push(a);
                }
            };
            if cmd {
                k(Key::O, Act::Open);
                k(Key::W, Act::Close);
            } else if typing {
                k(Key::Escape, Act::Close);
            } else {
                k(Key::Escape, Act::Close);
                k(Key::ArrowRight, Act::Next);
                k(Key::PageDown, Act::Next);
                k(Key::ArrowLeft, Act::Prev);
                k(Key::PageUp, Act::Prev);
                k(Key::ArrowDown, Act::Down);
                k(Key::ArrowUp, Act::Up);
                k(Key::Home, Act::Home);
                k(Key::End, Act::End);
                k(Key::Plus, Act::Bigger);
                k(Key::Equals, Act::Bigger);
                k(Key::Minus, Act::Smaller);
                k(Key::Num0, Act::ResetSize);
                k(Key::Num1, Act::View(0));
                k(Key::Num2, Act::View(1));
                k(Key::Num3, Act::View(2));
                k(Key::V, Act::CycleView);
                k(Key::S, Act::Styled);
                k(Key::Backspace, Act::Back);
                k(Key::D, Act::Theme);
                k(Key::F, Act::Font);
                k(Key::I, Act::Invert);
                k(Key::T, Act::Toc);
                k(Key::F1, Act::Help);
                k(Key::Questionmark, Act::Help);
                k(Key::F11, Act::Fullscreen);
                if i.key_pressed(Key::Space) {
                    acts.push(if m.shift { Act::Prev } else { Act::Next });
                }
            }
            let dropped = i
                .raw
                .dropped_files
                .first()
                .map(|f| f.path().to_path_buf())
                .filter(|p| !p.as_os_str().is_empty());
            (
                i.smooth_scroll_delta.y,
                dropped,
                i.pointer.delta() != Vec2::ZERO,
                i.content_rect().size(),
                i.pointer.hover_pos(),
            )
        });
        self.win = win;
        if let Some(r) = ctx.input(|i| i.viewport().outer_rect) {
            // 최대화·최소화·전체화면 중의 위치는 기억하지 않음 (되돌렸을 때의 자리를 지킴)
            let min = ctx.input(|i| i.viewport().minimized).unwrap_or(false);
            if !self.maximized && !self.fullscreen && !min {
                self.win_pos = Some(r.min);
            }
        }
        if let Some(m) = ctx.input(|i| i.viewport().maximized) {
            self.maximized = m;
        }
        if let Some(p) = dropped {
            self.open(p);
        }
        if moved {
            self.pill_at = self.pill_at.max(now - 1.2);
        }

        // ----- 자동 점검용 스크립트 -----
        let ready = (matches!(
            self.content,
            Content::Flow(_) | Content::Pdf(_) | Content::Error(_) | Content::Library
        ) && !self.preview)
            || matches!(&self.content, Content::Web(w) if w.ready)
            || std::env::var_os("EJI_SLOW_MS").is_some();
        let mut jump: Option<f32> = None;
        let mut toc_jump: Option<usize> = None;
        if !self.script.is_empty() {
            ctx.request_repaint();
            if ready && now >= self.wait_until && !self.shot_busy.load(Ordering::Relaxed) {
                match self.script.remove(0) {
                    Step::Wait(s) => self.wait_until = now + s,
                    Step::Goto(f) => jump = Some(f),
                    Step::Do(a) => acts.push(a),
                    Step::TocJump(i) => toc_jump = Some(i),
                    Step::Shot(path) => {
                        self.shot_busy.store(true, Ordering::Relaxed);
                        let busy = self.shot_busy.clone();
                        ctx.send_viewport_cmd(ViewportCommand::Screenshot(
                            egui::ScreenshotCallback::new(move |img| {
                                let bytes: Vec<u8> =
                                    img.pixels().iter().flat_map(|c| c.to_array()).collect();
                                let _ = image::save_buffer(
                                    &path,
                                    &bytes,
                                    img.resolution()[0] as u32,
                                    img.resolution()[1] as u32,
                                    image::ColorType::Rgba8,
                                );
                                busy.store(false, Ordering::Relaxed);
                            }),
                        ));
                    }
                    Step::Sel(a, z) => {
                        if let Content::Flow(v) = &mut self.content {
                            v.sel = v.mark_at(a).zip(v.mark_at(z));
                        }
                    }
                    Step::Quit => ctx.send_viewport_cmd(ViewportCommand::Close),
                }
            }
        }

        // ----- 내용과 무관한 동작 -----
        let mut reopen = None;
        let has_doc = matches!(
            self.content,
            Content::Flow(_) | Content::Pdf(_) | Content::Web(_)
        );
        for a in acts.clone() {
            let s = &mut self.state.settings;
            match a {
                Act::Close => {
                    if matches!(&self.content, Content::Flow(v) if v.sel.is_some()) {
                        if let Content::Flow(v) = &mut self.content {
                            v.sel = None;
                        }
                    } else if self.show_toc || self.show_help {
                        self.show_toc = false;
                        self.show_help = false;
                    } else if self.fullscreen {
                        self.fullscreen = false;
                        ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
                    } else {
                        // 저장은 창이 닫힐 때 on_exit에서 한 번만 합니다.
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                }
                Act::Theme => {
                    s.theme = (s.theme + 1) % 4;
                    let n = THEMES[s.theme].name;
                    self.say(format!("테마: {n}"), now);
                    self.dirty_at = Some(now);
                }
                Act::Font => {
                    s.serif = !s.serif;
                    set_fonts(&ctx, s.serif);
                    let n = if s.serif { "명조" } else { "고딕" };
                    self.say(format!("글꼴: {n}"), now);
                    self.dirty_at = Some(now);
                }
                Act::Invert => {
                    s.invert = !s.invert;
                    self.dirty_at = Some(now);
                }
                Act::View(_) | Act::CycleView => {
                    s.view = match a {
                        Act::View(v) => v.min(2),
                        _ => (s.view + 1) % 3,
                    };
                    let n = VIEWS[s.view as usize];
                    self.say(format!("보기: {n}"), now);
                    self.dirty_at = Some(now);
                }
                Act::Styled => {
                    s.styled = !s.styled;
                    let n = if s.styled {
                        "원본 서식"
                    } else {
                        "빠른 보기"
                    };
                    self.say(format!("EPUB: {n}"), now);
                    self.dirty_at = Some(now);
                    // 원본 서식은 웹뷰, 단순 보기는 자체 조판이라 같은 자리에서 다시 엽니다.
                    if matches!(&self.content, Content::Web(_))
                        || matches!(&self.content, Content::Flow(v) if v.epub)
                    {
                        reopen = self.path.clone();
                    }
                }
                Act::Bar => self.bar_hold = !self.bar_hold,
                Act::Toc if has_doc => {
                    self.show_toc = !self.show_toc;
                    self.show_help = false;
                }
                Act::Help => {
                    self.show_help = !self.show_help;
                    self.show_toc = false;
                }
                Act::Fullscreen => {
                    self.fullscreen = !self.fullscreen;
                    ctx.send_viewport_cmd(ViewportCommand::Fullscreen(self.fullscreen));
                }
                Act::Open => {
                    if let Some(p) = rfd::FileDialog::new()
                        .add_filter("전자책·문서", &["epub", "pdf", "txt", "md", "markdown"])
                        .pick_file()
                    {
                        self.open(p);
                    }
                }
                Act::Bigger | Act::Smaller | Act::ResetSize => {
                    let d = if a == Act::Bigger { 1.0 } else { -1.0 };
                    if matches!(self.content, Content::Pdf(_)) {
                        s.pdf_zoom = if a == Act::ResetSize {
                            1.0
                        } else {
                            (s.pdf_zoom * 1.1f32.powf(d)).clamp(0.4, 4.0)
                        };
                        let z = (s.pdf_zoom * 100.0).round();
                        self.say(format!("확대 {z}%"), now);
                    } else {
                        s.font_size = if a == Act::ResetSize {
                            19.0
                        } else {
                            (s.font_size + d * 1.5).clamp(11.0, 48.0)
                        };
                        let z = s.font_size;
                        self.say(format!("글자 크기 {z}"), now);
                    }
                    self.dirty_at = Some(now);
                }
                _ => {}
            }
        }
        if let Some(p) = reopen {
            self.reopen(p);
        }
        let th = &THEMES[self.state.settings.theme % 4];
        if ctx.global_style().visuals.dark_mode != th.dark {
            ctx.set_visuals(if th.dark {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            });
        }
        let overlay = self.show_toc || self.show_help;
        let set = self.state.settings.clone();
        let in_lib = matches!(self.content, Content::Library);
        let paged = set.view != 0;
        // 쪽 단위 보기에서는 휠도 한 화면씩
        let mut wheel_nav = None;
        if paged && wheel != 0.0 && !overlay {
            self.wheel_acc += wheel;
            if self.wheel_acc.abs() > 45.0 {
                wheel_nav = Some(if self.wheel_acc < 0.0 {
                    Act::Next
                } else {
                    Act::Prev
                });
                self.wheel_acc = 0.0;
            }
        }
        let mut relabel = false;
        let mut web_fail: Option<String> = None;

        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(th.bg).inner_margin(if in_lib { 22.0 } else { 0.0 })).show(ui, |ui| {
            if in_lib {
                return self.library(ui, th);
            }
            let full = ui.max_rect();
            // 문서가 열려 있으면 맨 아래 한 줄은 스크롤 막대 자리로 비워 둡니다. (원본 서식 웹뷰도 그 위까지만)
            let seek_on = matches!(self.content, Content::Flow(_) | Content::Pdf(_) | Content::Web(_));
            let rect = if seek_on { Rect::from_min_max(full.min, Pos2::new(full.right(), full.bottom() - SEEK_H)) } else { full };
            let resp = ui.interact(rect, ui.scope_id().with("stage"), Sense::click_and_drag());
            let mut click = if overlay { None } else { resp.clicked().then(|| resp.interact_pointer_pos()).flatten() };
            // 빠른 보기: 끌어서 글 고르기. 고른 글이 있을 때 누르면 고르기만 풀고 쪽은 넘기지 않음
            if let Content::Flow(v) = &mut self.content {
                if click.is_some() && v.sel.take().is_some() {
                    click = None;
                }
                if !overlay && resp.drag_started() {
                    let m = ui.input(|i| i.pointer.press_origin()).and_then(|p| v.mark_at(p));
                    v.sel = m.map(|m| (m, m));
                }
                if !overlay && resp.dragged() {
                    let m = resp.interact_pointer_pos().and_then(|p| v.mark_at(p));
                    if let (Some(m), Some(sel)) = (m, v.sel.as_mut()) {
                        sel.1 = m;
                    }
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
                }
            }
            // 아래쪽 스크롤 막대: 늘 보이고, 누르거나 끌면 책 전체에서 그 위치로 이동
            let bar = Rect::from_min_max(Pos2::new(full.left(), full.bottom() - SEEK_H), full.right_bottom());
            let track = bar.shrink2(Vec2::new(16.0, 0.0));
            let seek_at = |x: f32| ((x - track.left()) / track.width().max(1.0)).clamp(0.0, 1.0);
            let bar_resp = seek_on.then(|| ui.interact(bar, ui.scope_id().with("seek"), Sense::click_and_drag()));
            if let Some(br) = bar_resp.as_ref().filter(|_| !overlay) {
                // 끄는 동안 마우스가 움직였을 때만 이동 (원본 서식 보기에 같은 명령을 매 화면 보내지 않게)
                if br.clicked() || br.drag_started() || (br.dragged() && br.drag_delta().x != 0.0) {
                    if let Some(p) = br.interact_pointer_pos() {
                        jump = Some(seek_at(p.x));
                    }
                }
            }
            // 막대 위 장 구분 눈금(0~1)과 PDF 쪽 수
            let mut ticks: Vec<f32> = Vec::new();
            let mut pages = 0usize;
            let mut page_click = None;
            // 링크를 누른 경우는 쪽 넘김 대신 링크로 이동
            let mut link_hit = None;
            if let Content::Flow(v) = &self.content {
                link_hit = click.and_then(|p| v.link_at(p));
                if acts.contains(&Act::ClickLink) {
                    link_hit = v.first_link_pos().and_then(|p| v.link_at(p));
                }
            }
            let mut said: Option<&str> = None;
            if let Some(p) = click.filter(|p| !bar.contains(*p) && link_hit.is_none()) {
                let x = (p.x - rect.left()) / rect.width();
                if x < 0.22 { page_click = Some(Act::Prev); } else if x > 0.78 { page_click = Some(Act::Next); }
            }
            let nav: Vec<Act> = acts.iter().copied().chain(page_click).chain(wheel_nav).filter(|a| matches!(a, Act::Next | Act::Prev | Act::Up | Act::Down | Act::Home | Act::End)).collect();
            let mut frac = 0.0;
            let mut label = String::new();

            match &mut self.content {
                Content::Flow(v) => {
                    let two = set.view == 2 && rect.width() >= 760.0;
                    let gap = (set.font_size * 3.0).round();
                    let col_w = if two {
                        ((rect.width() - 2.0 * PAD_SIDE - gap) / 2.0).clamp(160.0, (set.font_size * 36.0).max(420.0)).floor()
                    } else {
                        (rect.width() - 2.0 * PAD_SIDE).clamp(160.0, (set.font_size * 42.0).max(520.0)).floor()
                    };
                    let key = (col_w as u64) << 40 | ((set.font_size * 10.0) as u64) << 24 | (set.theme as u64) << 20 | (set.view as u64) << 16 | (set.serif as u64) << 8 | (set.line_height * 10.0) as u64;
                    let key = key ^ ((rect.height() as u64 * paged as u64) << 52);
                    let sty = Sty {
                        col_w, ncols: if two { 2 } else { 1 }, gap, col_h: (rect.height() - PAD_TOP - PAD_BOT).max(80.0), vh: rect.height(), font: set.font_size, lh: set.line_height,
                        fg: th.fg, muted: th.muted, dark: th.dark, styled: true, paged, body: FontFamily::Name("body".into()), bold: FontFamily::Name("bold".into()), alt: FontFamily::Name("alt".into()), serif: set.serif, key,
                        link: if th.dark { Color32::from_rgb(130, 175, 255) } else { Color32::from_rgb(30, 90, 200) },
                    };
                    v.sync(ui, &sty);
                    let before = (v.s, v.b, v.off);
                    if let Some(f) = jump { v.goto_fraction(f); }
                    if let Some(i) = toc_jump.filter(|i| *i < v.doc.toc.len()) { v.goto_toc(i); }
                    if let Some((href, s)) = &link_hit {
                        said = Some(if v.follow(href, *s) { "링크로 이동 · Backspace로 돌아가기" } else { "책 안에서 찾을 수 없는 링크" });
                    }
                    if acts.contains(&Act::Back) && v.go_back() {
                        said = Some("돌아감");
                    }
                    v.sync(ui, &sty);
                    if !overlay && wheel != 0.0 && !paged { v.scroll_by(ui, &sty, -wheel); }
                    for a in &nav {
                        match a {
                            Act::Next => v.next_page(ui, &sty),
                            Act::Prev => v.prev_page(ui, &sty),
                            Act::Down => { v.scroll_by(ui, &sty, sty.font * sty.lh * 3.0); if paged { v.snap(ui, &sty); } }
                            Act::Up => { v.scroll_by(ui, &sty, -sty.font * sty.lh * 3.0); if paged { v.snap(ui, &sty); } }
                            Act::Home => v.goto_fraction(0.0),
                            Act::End => v.goto_end(ui, &sty),
                            _ => {}
                        }
                    }
                    if acts.contains(&Act::Copy) {
                        let t = v.sel_text(ui, &sty);
                        if t.is_empty() {
                            said = Some("복사할 글을 끌어서 고르세요");
                        } else {
                            said = Some(if set_clipboard(&t) { "복사했습니다" } else { "클립보드에 넣지 못했습니다" });
                        }
                    }
                    v.draw(ui, rect, &sty);
                    if !overlay && hover.is_some_and(|hp| rect.contains(hp) && v.link_at(hp).is_some()) {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    // 링크로 이동한 뒤: 왼쪽 아래에 돌아가기 단추
                    if !v.back.is_empty() && !overlay {
                        let br = Rect::from_min_size(Pos2::new(rect.left() + 14.0, rect.bottom() - 40.0), Vec2::new(104.0, 28.0));
                        if ui.put(br, egui::Button::new("← 돌아가기").corner_radius(14)).on_hover_text("Backspace").clicked() && v.go_back() {
                            said = Some("돌아감");
                        }
                    }
                    frac = v.fraction();
                    if v.doc.total > 0 {
                        ticks = v.doc.toc.iter().filter(|t| t.depth == 0).filter_map(|t| v.doc.cum.get(t.sec)).map(|c| *c as f32 / v.doc.total as f32).collect();
                    }
                    if before != (v.s, v.b, v.off) { relabel = true; }
                    let ch = v.chapter();
                    label = if ch.is_empty() { format!("{:.0}%", frac * 100.0) } else { format!("{ch} · {:.0}%", frac * 100.0) };
                }
                Content::Pdf(v) => {
                    while let Ok(m) = v.h.rx.try_recv() {
                        if let PdfMsg::Page { page, px_w, invert, img } = m {
                            v.pending.remove(&page);
                            if let Some(img) = img {
                                let tex = ctx.load_texture(format!("p{page}"), img, TextureOptions::LINEAR);
                                v.tex.insert(page, (tex, px_w, invert));
                            }
                        }
                    }
                    let before = (v.page, v.frac);
                    v.layout(rect.width(), rect.height(), set.pdf_zoom, set.view);
                    if let Some(f) = jump { v.goto_fraction(f); }
                    if let Some(i) = toc_jump.filter(|i| *i < v.toc.len()) { v.goto_page(v.toc[i].2, 0.0); }
                    if !overlay && wheel != 0.0 && !paged { v.set_scroll(v.scroll() - wheel); }
                    for a in &nav {
                        let y = v.scroll();
                        match a {
                            Act::Next => v.step(1),
                            Act::Prev => v.step(-1),
                            Act::Down => v.set_scroll(y + 70.0),
                            Act::Up => v.set_scroll(y - 70.0),
                            Act::Home => v.goto_fraction(0.0),
                            Act::End => v.goto_fraction(1.0),
                            _ => {}
                        }
                    }
                    v.draw(ui, rect, set.invert && th.dark, now);
                    frac = v.fraction();
                    pages = v.sizes.len();
                    if pages > 1 {
                        ticks = v.toc.iter().filter(|t| t.1 == 0).map(|t| t.2 as f32 / (pages - 1) as f32).collect();
                    }
                    if before != (v.page, v.frac) { relabel = true; }
                    let ch = v.chapter();
                    let pl = v.page_label();
                    label = if ch.is_empty() { pl } else { format!("{ch} · {pl}") };
                }
                Content::Web(w) => {
                    let area = Rect::from_min_max(Pos2::new(rect.left(), rect.top() + self.bar_h), rect.right_bottom());
                    let cfg = serde_json::json!({
                        "view": set.view, "bg": hex(th.bg), "fg": hex(th.fg), "muted": hex(th.muted), "dark": th.dark,
                        "size": (set.font_size / 19.0 * 100.0).round(), "lh": set.line_height,
                    });
                    if !w.built() && w.failed.is_none() {
                        let wctx = self.web_ctx.get_or_insert_with(|| wry::WebContext::new(Some(store::cache_dir().parent().map(Path::to_path_buf).unwrap_or_default().join("webview"))));
                        if let Err(e) = w.build(frame, wctx, area, cfg.clone(), [th.bg.r(), th.bg.g(), th.bg.b()], self.slot.clone()) {
                            web_fail = Some(e);
                        }
                    }
                    w.set_cfg(&cfg);
                    w.place(area, !overlay);
                    let before = w.cfi.clone();
                    for m in w.poll() {
                        match m {
                            web::Msg::Key(k) => if let Some(a) = act_by_name(&k) { self.queued.push(a); ctx.request_repaint(); },
                            web::Msg::Meta(t) => if !t.trim().is_empty() {
                                self.title = t.trim().to_string();
                                if let Some(b) = self.state.books.get_mut(&self.key) { b.title = self.title.clone(); }
                                ctx.send_viewport_cmd(ViewportCommand::Title(format!("{} - {APP_NAME}", self.title)));
                            },
                        }
                    }
                    if let Some(f) = jump { w.js(&format!("eji.fraction({f})")); }
                    if let Some(t) = toc_jump.and_then(|i| w.toc.get(i)) { w.js(&format!("eji.href({})", web::q(&t.2))); }
                    for a in &nav {
                        w.js(match a { Act::Next => "eji.next()", Act::Prev => "eji.prev()", Act::Down => "eji.down()", Act::Up => "eji.up()", Act::Home => "eji.home()", Act::End => "eji.end()", _ => continue });
                    }
                    if !w.built() {
                        if let Some(e) = &w.failed {
                            ui.painter().text(rect.center(), Align2::CENTER_CENTER, e.as_str(), FontId::proportional(15.0), th.fg);
                        } else {
                            spinner(ui.painter(), area.center(), 20.0, th.muted, now);
                            ctx.request_repaint();
                        }
                    }
                    frac = w.fraction();
                    if before != w.cfi { relabel = true; }
                    label = if w.label.is_empty() { format!("{:.0}%", frac * 100.0) } else { format!("{} · {:.0}%", w.label, frac * 100.0) };
                }
                Content::Loading => {
                    // 잠깐이면 아무것도 띄우지 않고, 오래 걸리면 돌아가는 표시와 파일 이름을 보여 줍니다.
                    if self.load_at.elapsed() > Duration::from_millis(150) {
                        spinner(ui.painter(), rect.center() - Vec2::new(0.0, 26.0), 20.0, th.muted, now);
                        ui.painter().text(rect.center() + Vec2::new(0.0, 22.0), Align2::CENTER_CENTER, "여는 중…", FontId::proportional(16.0), th.fg);
                        ui.painter().text(rect.center() + Vec2::new(0.0, 48.0), Align2::CENTER_CENTER, &self.load_info, FontId::proportional(13.0), th.muted);
                    }
                    ctx.request_repaint();
                }
                Content::Error(e) => { ui.painter().text(rect.center(), Align2::CENTER_CENTER, e.as_str(), FontId::proportional(16.0), th.fg); }
                Content::Library => {}
            }
            if !label.is_empty() { self.label = label.clone(); }
            if relabel { self.pill = label; self.pill_at = now; self.dirty_at.get_or_insert(now); }
            if let Some(m) = said { self.say(m, now); }

            // 큰 TXT의 나머지를 읽는 동안
            if self.preview {
                spinner(ui.painter(), Pos2::new(rect.left() + 26.0, rect.bottom() - 26.0), 8.0, th.muted, now);
                ui.painter().text(Pos2::new(rect.left() + 42.0, rect.bottom() - 26.0), Align2::LEFT_CENTER, "나머지 읽는 중…", FontId::proportional(12.5), th.muted);
                ctx.request_repaint();
            }
            // 아래쪽 스크롤 막대
            if let Some(br) = &bar_resp {
                let p = ui.painter();
                p.rect_filled(bar, 0.0, th.bg);
                p.line_segment([bar.left_top(), bar.right_top()], egui::Stroke::new(1.0, th.muted.gamma_multiply(0.18)));
                let cy = bar.center().y;
                let line = Rect::from_min_max(Pos2::new(track.left(), cy - 2.0), Pos2::new(track.right(), cy + 2.0));
                p.rect_filled(line, 2.0, th.muted.gamma_multiply(0.22));
                let x = track.left() + track.width() * frac;
                p.rect_filled(Rect::from_min_max(line.min, Pos2::new(x, line.max.y)), 2.0, th.muted.gamma_multiply(0.55));
                // 장 구분 눈금 (너무 촘촘하면 생략)
                if (ticks.len() as f32) < track.width() / 6.0 {
                    for t in ticks.iter().filter(|t| **t > 0.0 && **t < 1.0) {
                        let tx = (track.left() + track.width() * t).round() + 0.5;
                        p.line_segment([Pos2::new(tx, cy - 5.0), Pos2::new(tx, cy + 5.0)], egui::Stroke::new(1.0, th.muted.gamma_multiply(0.45)));
                    }
                }
                let active = !overlay && (br.hovered() || br.dragged());
                let d = if active { 15.0 } else { 11.0 };
                p.rect_filled(Rect::from_center_size(Pos2::new(x, cy), Vec2::splat(d)), d / 2.0, if active { th.fg } else { th.muted });
                if active {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                // 가리키는 곳 미리 보기 (끄는 중이면 지금 자리). 원본 서식 웹뷰 위에는 그릴 수 없어 빠른 보기·PDF에서만.
                let web_now = matches!(self.content, Content::Web(_));
                if active && !web_now {
                    if let Some(hp) = br.hover_pos().or(br.interact_pointer_pos()) {
                        let text = if br.dragged() && !self.label.is_empty() {
                            self.label.clone()
                        } else if pages > 0 {
                            format!("{} / {}쪽", (seek_at(hp.x) * (pages - 1) as f32).round() as usize + 1, pages)
                        } else {
                            format!("{:.0}%", seek_at(hp.x) * 100.0)
                        };
                        let g = p.layout_no_wrap(text, FontId::proportional(12.5), th.fg);
                        let size = g.size() + Vec2::new(16.0, 8.0);
                        let left = (hp.x - size.x / 2.0).clamp(full.left() + 6.0, full.right() - size.x - 6.0);
                        let r = Rect::from_min_size(Pos2::new(left, bar.top() - size.y - 6.0), size);
                        p.rect_filled(r, 10.0, th.bg.gamma_multiply(0.96));
                        p.rect_stroke(r, 10.0, egui::Stroke::new(1.0, th.muted.gamma_multiply(0.4)), egui::StrokeKind::Inside);
                        p.galley(r.min + Vec2::new(8.0, 4.0), g, th.fg);
                    }
                }
            }
            // 스크롤 막대를 끄는 동안에는 막대 위 미리 보기가 같은 내용을 보여 주므로 숨깁니다.
            let seeking = bar_resp.as_ref().is_some_and(|b| b.dragged());
            if !self.pill.is_empty() && now - self.pill_at < 1.8 && !seeking {
                let font = FontId::proportional(12.5);
                let g = ui.painter().layout_no_wrap(self.pill.clone(), font, th.muted);
                let size = g.size() + Vec2::new(20.0, 8.0);
                let r = Rect::from_min_size(Pos2::new(rect.right() - size.x - 14.0, rect.bottom() - size.y - 14.0), size);
                ui.painter().rect_filled(r, 12.0, th.bg.gamma_multiply(0.92));
                ui.painter().rect_stroke(r, 12.0, egui::Stroke::new(1.0, th.muted.gamma_multiply(0.4)), egui::StrokeKind::Inside);
                ui.painter().galley(r.min + Vec2::new(10.0, 4.0), g, th.muted);
                ctx.request_repaint_after(Duration::from_millis(300));
            }
        });

        // 웹뷰를 만들지 못했으면 단순 보기로 다시 엽니다.
        if let Some(e) = web_fail {
            self.web_off = true;
            self.notice = Some(format!("{e} · 단순 보기로 엽니다"));
            if let Some(p) = self.path.clone() {
                self.open(p);
            }
            ctx.request_repaint();
        }

        // ----- 위쪽 도구 막대 (원본 서식 보기에서는 늘 보임: 웹뷰 위에는 앱이 그릴 수 없음) -----
        let has_doc = matches!(
            self.content,
            Content::Flow(_) | Content::Pdf(_) | Content::Web(_)
        );
        let web = matches!(self.content, Content::Web(_));
        if has_doc && !overlay && (web || self.bar_hold || hover.is_some_and(|p| p.y < 46.0)) {
            let h = self.bar(&ctx, th);
            if web && (h - self.bar_h).abs() > 0.5 && h > 10.0 {
                self.bar_h = h;
                ctx.request_repaint();
            }
        }

        // ----- 목차 / 도움말 -----
        if self.show_toc {
            let items: Vec<(String, u8)> = match &self.content {
                Content::Flow(v) => v
                    .doc
                    .toc
                    .iter()
                    .map(|t| (t.label.clone(), t.depth))
                    .collect(),
                Content::Pdf(v) => v.toc.iter().map(|t| (t.0.clone(), t.1)).collect(),
                Content::Web(w) => w.toc.iter().map(|t| (t.0.clone(), t.1)).collect(),
                _ => Vec::new(),
            };
            let max_h = (self.win.y * 0.7).max(160.0);
            let mut picked = None;
            egui::Window::new("목차")
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
                .show(&ctx, |ui| {
                    ui.set_width((self.win.x * 0.6).clamp(260.0, 520.0));
                    egui::ScrollArea::vertical()
                        .max_height(max_h)
                        .show(ui, |ui| {
                            if items.is_empty() {
                                ui.label("이 문서에는 목차가 없습니다.");
                            }
                            for (i, (label, depth)) in items.iter().enumerate() {
                                ui.horizontal(|ui| {
                                    ui.add_space(*depth as f32 * 14.0);
                                    if ui.selectable_label(false, label).clicked() {
                                        picked = Some(i);
                                    }
                                });
                            }
                        });
                });
            if let Some(i) = picked {
                self.show_toc = false;
                match &mut self.content {
                    Content::Flow(v) => v.goto_toc(i),
                    Content::Web(w) => {
                        if let Some(t) = w.toc.get(i) {
                            w.js(&format!("eji.href({})", web::q(&t.2)))
                        }
                    }
                    Content::Pdf(v) => v.goto_page(v.toc[i].2, 0.0),
                    _ => {}
                }
                self.pill_at = now;
                self.dirty_at.get_or_insert(now);
                ctx.request_repaint();
            }
        }
        if self.show_help {
            egui::Window::new("단축키").collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(&ctx, |ui| {
                egui::Grid::new("help").num_columns(2).spacing([24.0, 6.0]).show(ui, |ui| {
                    for (k, d) in HELP {
                        ui.label(egui::RichText::new(*k).strong());
                        ui.label(*d);
                        ui.end_row();
                    }
                });
                ui.add_space(4.0);
                ui.label(egui::RichText::new("마우스를 화면 맨 위에 대면 도구 막대가 나옵니다. 맨 아래 막대로 책 전체를 이동합니다.").color(th.muted));
            });
        }

        // ----- 마무리 -----
        if !self.timed
            && (matches!(
                self.content,
                Content::Flow(_) | Content::Pdf(_) | Content::Error(_)
            ) || matches!(&self.content, Content::Web(w) if w.ready))
        {
            self.timed = true;
            ctx.send_viewport_cmd(ViewportCommand::Title(format!(
                "{} - {APP_NAME}",
                self.title
            )));
            if std::env::var_os("EJI_TIMING").is_some() {
                eprintln!(
                    "[timing] 문서 표시까지 {} ms (이번 열기 {} ms) · {}",
                    self.t0.elapsed().as_millis(),
                    self.load_at.elapsed().as_millis(),
                    store::io_report()
                );
            }
        }
        // 측정용: 한 번 그리는 데 0.2초 넘게 걸리면(화면이 멈춘 것) 알려 줍니다.
        let ft = f0.elapsed().as_millis();
        if ft > 200 && std::env::var_os("EJI_TIMING").is_some() {
            eprintln!(
                "[timing] 화면 멈춤 {ft} ms (시작 후 {} ms)",
                self.t0.elapsed().as_millis()
            );
        }
        if let Some(t) = self.dirty_at {
            if now - t > 1.5 {
                self.save();
            } else {
                ctx.request_repaint_after(Duration::from_millis(600));
            }
        }
    }
}

/// 키 이름 → 동작 (점검용 스크립트와 원본 서식 보기의 키 입력이 함께 씀)
fn act_by_name(k: &str) -> Option<Act> {
    Some(match k {
        "next" => Act::Next,
        "prev" => Act::Prev,
        "up" => Act::Up,
        "down" => Act::Down,
        "home" => Act::Home,
        "end" => Act::End,
        "bigger" => Act::Bigger,
        "smaller" => Act::Smaller,
        "reset" => Act::ResetSize,
        "theme" => Act::Theme,
        "font" => Act::Font,
        "invert" => Act::Invert,
        "toc" => Act::Toc,
        "help" => Act::Help,
        "styled" => Act::Styled,
        "back" => Act::Back,
        "clicklink" => Act::ClickLink,
        "bar" => Act::Bar,
        "esc" => Act::Close,
        "close" => Act::Close,
        "open" => Act::Open,
        "full" => Act::Fullscreen,
        "view0" => Act::View(0),
        "view1" => Act::View(1),
        "view2" => Act::View(2),
        "cycle" => Act::CycleView,
        "copy" => Act::Copy,
        _ => return None,
    })
}
/// 글을 클립보드에 넣습니다. (eframe의 클립보드 기능은 꺼 두었으므로 Windows API를 직접 씁니다)
#[cfg(windows)]
fn set_clipboard(text: &str) -> bool {
    use core::ffi::c_void;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn OpenClipboard(owner: *mut c_void) -> i32;
        fn EmptyClipboard() -> i32;
        fn SetClipboardData(format: u32, mem: *mut c_void) -> *mut c_void;
        fn CloseClipboard() -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalAlloc(flags: u32, bytes: usize) -> *mut c_void;
        fn GlobalLock(mem: *mut c_void) -> *mut c_void;
        fn GlobalUnlock(mem: *mut c_void) -> i32;
        fn GlobalFree(mem: *mut c_void) -> *mut c_void;
    }
    const CF_UNICODETEXT: u32 = 13;
    const GMEM_MOVEABLE: u32 = 2;
    // 다른 프로그램이 잠깐 클립보드를 쥐고 있을 수 있어 몇 번 다시 시도
    // SAFETY: 인자 없음(창 없이 연결)
    if !(0..10).any(|i| {
        if i > 0 {
            std::thread::sleep(Duration::from_millis(10));
        }
        unsafe { OpenClipboard(std::ptr::null_mut()) != 0 }
    }) {
        return false;
    }
    let w: Vec<u16> = text
        .replace("\r\n", "\n")
        .replace('\n', "\r\n")
        .encode_utf16()
        .chain(Some(0))
        .collect();
    // SAFETY: 클립보드를 연 상태. 할당한 메모리에 w 길이만큼만 쓰고, 넘긴 뒤에는 시스템 소유
    unsafe {
        let mut ok = false;
        if EmptyClipboard() != 0 {
            let mem = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2);
            if !mem.is_null() {
                let p = GlobalLock(mem) as *mut u16;
                if !p.is_null() {
                    std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
                    GlobalUnlock(mem);
                    ok = !SetClipboardData(CF_UNICODETEXT, mem).is_null();
                }
                if !ok {
                    GlobalFree(mem);
                }
            }
        }
        CloseClipboard();
        ok
    }
}
#[cfg(not(windows))]
fn set_clipboard(_text: &str) -> bool {
    false
}
fn hex(c: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

fn parse_script(s: &str) -> Vec<Step> {
    s.split(';')
        .filter_map(|part| {
            let (cmd, arg) = part.trim().split_once(':').unwrap_or((part.trim(), ""));
            Some(match cmd {
                "wait" => Step::Wait(arg.parse::<f64>().ok()? / 1000.0),
                "goto" => Step::Goto(arg.parse().ok()?),
                "toc" => Step::TocJump(arg.parse().ok()?),
                "view" => Step::Do(Act::View(arg.parse().ok()?)),
                "shot" => Step::Shot(PathBuf::from(arg)),
                "quit" => Step::Quit,
                "key" => Step::Do(act_by_name(arg)?),
                // 점검용: 화면의 두 점 사이 글 고르기 "sel:x1,y1,x2,y2"
                "sel" => {
                    let v: Vec<f32> = arg
                        .split(',')
                        .filter_map(|x| x.trim().parse().ok())
                        .collect();
                    if v.len() != 4 {
                        return None;
                    }
                    Step::Sel(Pos2::new(v[0], v[1]), Pos2::new(v[2], v[3]))
                }
                _ => return None,
            })
        })
        .collect()
}

#[cfg(windows)]
mod assoc;

/// 주 모니터에서 작업 표시줄을 뺀 영역의 크기 (egui 단위: 논리 픽셀)
#[cfg(windows)]
fn work_area() -> Option<(f32, f32)> {
    #[repr(C)]
    struct RectI {
        l: i32,
        t: i32,
        r: i32,
        b: i32,
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SystemParametersInfoW(
            action: u32,
            param: u32,
            pv: *mut core::ffi::c_void,
            win_ini: u32,
        ) -> i32;
        fn GetDpiForSystem() -> u32;
    }
    const SPI_GETWORKAREA: u32 = 0x0030;
    let mut r = RectI {
        l: 0,
        t: 0,
        r: 0,
        b: 0,
    };
    // SAFETY: r은 RECT와 같은 배치이고, 호출 동안 살아 있습니다.
    let ok = unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut r as *mut RectI).cast(), 0) };
    if ok == 0 || r.r <= r.l || r.b <= r.t {
        return None;
    }
    // SAFETY: 인자 없는 조회 함수
    let dpi = unsafe { GetDpiForSystem() }.max(96) as f32;
    let k = 96.0 / dpi;
    Some(((r.r - r.l) as f32 * k, (r.b - r.t) as f32 * k))
}
#[cfg(not(windows))]
fn work_area() -> Option<(f32, f32)> {
    None
}

/// 저장해 둔 창 위치가 지금 연결된 모니터들 안에 있는지 (모니터를 뺀 뒤 창이 화면 밖에 뜨지 않게).
/// 창 제목 줄 왼쪽 부분이 어느 모니터의 작업 영역 안에 들어오면 됨.
#[cfg(windows)]
fn on_screen(x: f32, y: f32) -> bool {
    #[repr(C)]
    struct Pt {
        x: i32,
        y: i32,
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MonitorFromPoint(pt: Pt, flags: u32) -> *mut core::ffi::c_void;
        fn GetDpiForSystem() -> u32;
    }
    const MONITOR_DEFAULTTONULL: u32 = 0;
    // SAFETY: 인자 없는 조회 함수
    let k = unsafe { GetDpiForSystem() }.max(96) as f32 / 96.0;
    // 제목 줄 안쪽의 두 점 (왼쪽 끝 근처, 조금 오른쪽)이 모두 어떤 모니터 위에 있어야 함
    [(x + 40.0, y + 12.0), (x + 160.0, y + 12.0)]
        .iter()
        .all(|(px, py)| {
            let pt = Pt {
                x: (px * k) as i32,
                y: (py * k) as i32,
            };
            // SAFETY: 값으로 넘기는 점 하나, 돌려받은 핸들은 null 여부만 봄
            !unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONULL) }.is_null()
        })
}
#[cfg(not(windows))]
fn on_screen(_x: f32, _y: f32) -> bool {
    true
}

/// 창·작업 표시줄 아이콘
fn app_icon() -> egui::IconData {
    let img = image::load_from_memory(include_bytes!("../assets/icons/Eji-256.png"))
        .map(|i| i.to_rgba8());
    match img {
        Ok(i) => egui::IconData {
            width: i.width(),
            height: i.height(),
            rgba: i.into_raw(),
        },
        Err(_) => egui::IconData::default(),
    }
}

fn main() {
    let t0 = Instant::now();
    let mut file = None;
    let mut script = Vec::new();
    let mut args = std::env::args_os().skip(1);
    while let Some(a) = args.next() {
        if a == "--unregister" {
            #[cfg(windows)]
            assoc::remove();
            return;
        } else if a == "--register" {
            #[cfg(windows)]
            {
                assoc::remove();
                assoc::ensure();
            }
            return;
        } else if a == "--script" {
            script = parse_script(&args.next().unwrap_or_default().to_string_lossy());
        } else if file.is_none() {
            file = Some(PathBuf::from(a));
        }
    }
    // 파일 연결(아이콘) 등록은 창이 뜨는 데 영향이 없게 따로 처리합니다.
    #[cfg(windows)]
    std::thread::spawn(|| {
        assoc::ensure();
    });
    // 파일 없이 켰을 때만 PDF 엔진을 미리 불러 둡니다.
    if file.is_none() {
        pdf::preload(pdfium_path());
    }
    let state = State::load();
    let slot: CtxSlot = Arc::new(Mutex::new(None));
    let mut app = App {
        t0,
        state,
        slot: slot.clone(),
        path: None,
        key: String::new(),
        title: APP_NAME.into(),
        content: Content::Library,
        flow_rx: None,
        preview: false,
        pdf_wait: None,
        ahead: None,
        stash: None,
        web_ctx: None,
        web_off: false,
        bar_h: 40.0,
        notice: None,
        load_at: t0,
        load_info: String::new(),
        label: String::new(),
        pill: String::new(),
        pill_at: 0.0,
        show_toc: false,
        show_help: false,
        bar_hold: false,
        fullscreen: false,
        maximized: false,
        dirty_at: None,
        timed: false,
        win: Vec2::ZERO,
        win_pos: None,
        wheel_acc: 0.0,
        queued: Vec::new(),
        script,
        wait_until: 0.0,
        shot_busy: Arc::new(AtomicBool::new(false)),
    };
    // 창을 만드는 동안 파일 읽기를 먼저 시작합니다.
    if let Some(p) = file {
        app.open(p);
    }
    app.maximized = app.state.settings.maximized;
    let set = &app.state.settings;
    let serif = set.serif;
    let title = if app.path.is_some() {
        format!("{} - {APP_NAME}", app.title)
    } else {
        APP_NAME.to_string()
    };
    // 마지막 창 크기로 열되, 화면(작업 표시줄 뺀 영역)보다 크면 그 안에 맞춥니다.
    let (max_w, max_h) = work_area().map_or((4000.0, 4000.0), |(w, h)| (w - 16.0, h - 48.0));
    let (w, h) = (
        set.win_w.min(max_w).clamp(420.0, 4000.0),
        set.win_h.min(max_h).clamp(320.0, 4000.0),
    );
    // 마지막 창 위치로. 처음이거나 그 자리가 지금 연결된 모니터 밖이면 화면 가운데.
    let mut vp = egui::ViewportBuilder::default()
        .with_title(title)
        .with_inner_size([w, h])
        .with_maximized(set.maximized)
        .with_min_inner_size([420.0, 320.0])
        .with_drag_and_drop(true)
        .with_icon(app_icon());
    let saved = set.win_x.zip(set.win_y).filter(|(x, y)| on_screen(*x, *y));
    if let Some((x, y)) = saved {
        vp = vp.with_position([x, y]);
    }
    let options = eframe::NativeOptions {
        viewport: vp,
        centered: saved.is_none(),
        ..Default::default()
    };
    let _ = eframe::run_native(
        store::APP_ID,
        options,
        Box::new(move |cc| {
            set_fonts(&cc.egui_ctx, serif);
            *slot.lock().unwrap() = Some(cc.egui_ctx.clone());
            Ok(Box::new(app))
        }),
    );
}
