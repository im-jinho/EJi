//! EPUB 원본 서식 보기. 창 안에 웹뷰(Windows: WebView2, macOS: WKWebView)를 띄우고
//! epub.js가 책의 HTML·CSS를 그대로 그립니다. 빠른 보기(단순 보기)는 이 모듈을 쓰지 않습니다.
//!
//! 책 파일은 통째로 읽지 않습니다. 웹뷰가 `eji://.../book/<경로>`를 요청하면
//! 별도 스레드가 zip 안에서 그 파일 하나만 꺼내 건넵니다.

use crate::pdf::CtxSlot;
use eframe::egui::Rect;
use serde_json::{Value, json};
use std::borrow::Cow;
use std::io::Read;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Mutex, OnceLock};
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::http::{Request, Response};
use wry::{RequestAsyncResponder, WebContext, WebView, WebViewBuilder};

const READER_HTML: &str = include_str!("../assets/web/reader.html");
const READER_JS: &str = include_str!("../assets/web/reader.js");
#[cfg(eji_embed_epubjs)]
const EPUB_JS: &str = include_str!("../assets/web/epub.min.js");
#[cfg(not(eji_embed_epubjs))]
const EPUB_JS: &str = "";

/// 웹뷰 안에서 쓰는 주소의 앞부분
pub fn base_url() -> &'static str {
    if cfg!(windows) {
        "http://eji.localhost/"
    } else {
        "eji://localhost/"
    }
}

// ---------- 웹뷰를 쓸 수 있는지 ----------

/// MSVC 빌드는 webview2-com-sys가 로더를 정적으로 링크하므로(WebView2LoaderStatic.lib) dll이 필요 없습니다.
#[cfg(all(windows, not(target_env = "msvc")))]
mod loader {
    //! llvm-mingw 빌드: WebView2Loader.dll은 필요할 때만 불러옵니다(지연 로딩). 그래서 빠른 보기나 PDF만 볼 때는
    //! 이 dll이 없어도 이지가 뜹니다. 실행 파일 옆에 없으면 exe 안에 넣어 둔 것을 풀어 씁니다.
    use std::path::{Path, PathBuf};

    #[cfg(target_arch = "aarch64")]
    static EMBEDDED: &[u8] = include_bytes!("../assets/WebView2Loader-arm64.dll");
    #[cfg(not(target_arch = "aarch64"))]
    static EMBEDDED: &[u8] = &[];

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryW(name: *const u16) -> *mut core::ffi::c_void;
    }

    fn load(path: &Path) -> bool {
        use std::os::windows::ffi::OsStrExt;
        let w: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        !unsafe { LoadLibraryW(w.as_ptr()) }.is_null()
    }

    pub fn ensure() -> Result<(), String> {
        let beside = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("WebView2Loader.dll")));
        if let Some(p) = beside.filter(|p| p.is_file()) {
            if load(&p) {
                return Ok(());
            }
        }
        if EMBEDDED.is_empty() {
            return Err("WebView2Loader.dll이 없습니다".into());
        }
        // 이름이 꼭 WebView2Loader.dll이어야 지연 로딩이 이 파일을 찾습니다.
        let dir: PathBuf = crate::store::cache_dir()
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(std::env::temp_dir)
            .join(format!("wv2-{}", EMBEDDED.len()));
        let out = dir.join("WebView2Loader.dll");
        if std::fs::metadata(&out).map(|m| m.len() as usize).ok() != Some(EMBEDDED.len()) {
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let tmp = dir.join(format!("tmp{}", std::process::id()));
            std::fs::write(&tmp, EMBEDDED).map_err(|e| e.to_string())?;
            if std::fs::rename(&tmp, &out).is_err() {
                let _ = std::fs::remove_file(&tmp);
            }
        }
        if load(&out) {
            Ok(())
        } else {
            Err("WebView2Loader.dll을 불러오지 못했습니다".into())
        }
    }
}

/// 원본 서식 보기를 쓸 수 있는지. 안 되면 이유를 돌려주고, 앱은 자체 조판으로 보여 줍니다.
pub fn available() -> Result<(), String> {
    if !cfg!(eji_embed_epubjs) {
        return Err("이 빌드에는 원본 서식용 epub.js가 포함되지 않았습니다".into());
    }
    static OK: OnceLock<Result<(), String>> = OnceLock::new();
    OK.get_or_init(|| {
        #[cfg(all(windows, not(target_env = "msvc")))]
        loader::ensure()?;
        wry::webview_version()
            .map(|_| ())
            .map_err(|e| format!("WebView2 런타임을 찾지 못했습니다 ({e})"))
    })
    .clone()
}

// ---------- 책 파일 건네주기 ----------

fn mime(path: &str) -> &'static str {
    let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "xhtml" | "xht" => "application/xhtml+xml",
        "xml" | "opf" | "ncx" => "application/xml",
        "css" => "text/css",
        "js" => "text/javascript",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "mp3" => "audio/mpeg",
        "mp4" => "video/mp4",
        _ => "application/octet-stream",
    }
}

fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn reply(code: u16, ctype: &str, body: Vec<u8>) -> Response<Cow<'static, [u8]>> {
    Response::builder()
        .status(code)
        .header("Content-Type", ctype)
        .header("Access-Control-Allow-Origin", "*")
        .header("Cache-Control", "no-store")
        .body(Cow::Owned(body))
        .unwrap()
}

type Job = (String, RequestAsyncResponder);

/// 요청을 차례로 처리하는 스레드. zip은 처음 요청 때 열고, 목록만 읽습니다.
fn server(src: PathBuf, jobs: Receiver<Job>) {
    std::thread::spawn(move || {
        let mut zip: Option<zip::ZipArchive<crate::store::BookReader>> = None;
        let mut names: Vec<String> = Vec::new();
        for (path, res) in jobs {
            let path = decode(path.split(['?', '#']).next().unwrap_or(""));
            let path = path.trim_start_matches('/');
            let r = match path {
                "app/reader.html" => reply(
                    200,
                    "text/html; charset=utf-8",
                    READER_HTML.as_bytes().to_vec(),
                ),
                "app/reader.js" => reply(200, "text/javascript", READER_JS.as_bytes().to_vec()),
                "app/epub.min.js" => reply(200, "text/javascript", EPUB_JS.as_bytes().to_vec()),
                p if p.starts_with("book/") => {
                    let inner = &p[5..];
                    if zip.is_none() {
                        zip = crate::store::open_book(&src)
                            .ok()
                            .and_then(|f| zip::ZipArchive::new(f).ok());
                        if let Some(z) = &zip {
                            names = z
                                .file_names()
                                .filter_map(|r| r.ok().map(|c| c.into_owned()))
                                .collect();
                        }
                    }
                    let found = names
                        .iter()
                        .find(|n| n.as_str() == inner)
                        .or_else(|| names.iter().find(|n| n.eq_ignore_ascii_case(inner)))
                        .cloned();
                    match (zip.as_mut(), found) {
                        (Some(z), Some(name)) => {
                            let mut body = Vec::new();
                            match z.by_name(&name).map(|mut f| f.read_to_end(&mut body)) {
                                Ok(Ok(_)) => reply(200, mime(&name), body),
                                _ => reply(500, "text/plain", b"read error".to_vec()),
                            }
                        }
                        (None, _) => reply(500, "text/plain", b"cannot open book".to_vec()),
                        _ => reply(404, "text/plain", b"not found".to_vec()),
                    }
                }
                _ => reply(404, "text/plain", b"not found".to_vec()),
            };
            res.respond(r);
        }
    });
}

// ---------- 웹뷰와 주고받기 ----------

pub enum Msg {
    Key(String),
    #[expect(dead_code, reason = "QR 표시용: 화면 쪽은 아직 연결 안 됨")]
    Text(String),
    Meta(String),
}

pub struct WebBook {
    view: Option<WebView>,
    src: PathBuf,
    start: Value,
    tx: Sender<Value>,
    rx: Receiver<Value>,
    pub toc: Vec<(String, u8, String)>,
    /// 지금 자리: 장 번호, 장 안의 위치, CFI(epub.js 위치 표기)
    pub s: usize,
    pub sf: f32,
    pub cfi: String,
    n: usize,
    pub label: String,
    /// 첫 화면이 그려졌는지
    pub ready: bool,
    pub failed: Option<String>,
    bounds: [i32; 4],
    shown: bool,
    cfg: String,
}

impl WebBook {
    pub fn new(src: PathBuf, start: Value) -> Self {
        let (tx, rx) = channel();
        Self {
            view: None,
            src,
            start,
            tx,
            rx,
            toc: Vec::new(),
            s: 0,
            sf: 0.0,
            cfi: String::new(),
            n: 1,
            label: String::new(),
            ready: false,
            failed: None,
            bounds: [0; 4],
            shown: true,
            cfg: String::new(),
        }
    }

    pub fn built(&self) -> bool {
        self.view.is_some()
    }

    /// 아직 웹뷰가 없으면 만듭니다 (창 핸들이 필요해서 그리기 단계에서 부릅니다).
    pub fn build(
        &mut self,
        parent: &eframe::Frame,
        ctx: &mut WebContext,
        rect: Rect,
        cfg: Value,
        bg: [u8; 3],
        slot: CtxSlot,
    ) -> Result<(), String> {
        if self.view.is_some() || self.failed.is_some() {
            return Ok(());
        }
        let (jobs_tx, jobs_rx) = channel::<Job>();
        server(self.src.clone(), jobs_rx);
        let jobs_tx = Mutex::new(jobs_tx);
        let tx = self.tx.clone();
        let mut init = cfg;
        init["base"] = json!(base_url());
        init["start"] = self.start.clone();
        self.cfg.clear();
        let builder = WebViewBuilder::new_with_web_context(ctx)
            .with_url(format!("{}app/reader.html", base_url()))
            .with_initialization_script(format!("window.EJI_CFG = {init};"))
            .with_bounds(rect_of(rect))
            .with_background_color((bg[0], bg[1], bg[2], 255))
            .with_devtools(std::env::var_os("EJI_DEVTOOLS").is_some())
            .with_focused(true)
            .with_asynchronous_custom_protocol(
                "eji".into(),
                move |_id, req: Request<Vec<u8>>, res| {
                    let path = req.uri().path().to_string();
                    let _ = jobs_tx.lock().unwrap().send((path, res));
                },
            )
            .with_ipc_handler(move |req: Request<String>| {
                if let Ok(v) = serde_json::from_str::<Value>(req.body()) {
                    let _ = tx.send(v);
                    if let Some(c) = slot.lock().unwrap().as_ref() {
                        c.request_repaint();
                    }
                }
            });
        match builder.build_as_child(parent) {
            Ok(v) => {
                let _ = v.focus();
                self.view = Some(v);
                self.bounds = key_of(rect);
                Ok(())
            }
            Err(e) => {
                let m = format!("원본 서식 보기를 시작하지 못했습니다 ({e})");
                self.failed = Some(m.clone());
                Err(m)
            }
        }
    }

    /// 자리·보이기 상태를 맞춥니다.
    pub fn place(&mut self, rect: Rect, visible: bool) {
        let Some(v) = &self.view else { return };
        let k = key_of(rect);
        if k != self.bounds {
            self.bounds = k;
            let _ = v.set_bounds(rect_of(rect));
        }
        if visible != self.shown {
            self.shown = visible;
            let _ = v.set_visible(visible);
            if visible {
                let _ = v.focus();
            }
        }
    }

    pub fn js(&self, code: &str) {
        if let Some(v) = &self.view {
            let _ = v.evaluate_script(code);
        }
    }

    /// 설정(테마·글자 크기·보기 방식)이 바뀌었으면 웹뷰에 알립니다.
    pub fn set_cfg(&mut self, cfg: &Value) {
        let s = cfg.to_string();
        if self.cfg.is_empty() {
            self.cfg = s; // 처음 값은 시작할 때 넘겼음
        } else if s != self.cfg && self.view.is_some() {
            self.js(&format!("eji.set({s})"));
            self.cfg = s;
        }
    }

    /// 웹뷰에서 온 소식을 처리합니다. 앱이 할 일은 돌려줍니다.
    pub fn poll(&mut self) -> Vec<Msg> {
        let mut out = Vec::new();
        while let Ok(v) = self.rx.try_recv() {
            let st = |k: &str| v[k].as_str().unwrap_or("").to_string();
            match v["t"].as_str().unwrap_or("") {
                "loc" => {
                    self.s = v["s"].as_u64().unwrap_or(0) as usize;
                    self.sf = v["sf"].as_f64().unwrap_or(0.0) as f32;
                    self.cfi = st("cfi");
                    self.n = v["n"].as_u64().unwrap_or(1).max(1) as usize;
                    self.label = st("label");
                    self.ready = true;
                }
                "toc" => {
                    self.toc = v["toc"]
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .map(|t| {
                                    (
                                        t[0].as_str().unwrap_or("").to_string(),
                                        t[1].as_u64().unwrap_or(0) as u8,
                                        t[2].as_str().unwrap_or("").to_string(),
                                    )
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                }
                "meta" => out.push(Msg::Meta(st("title"))),
                "key" => out.push(Msg::Key(st("k"))),
                "text" => out.push(Msg::Text(st("text"))),
                "error" => {
                    self.ready = true;
                    self.failed = Some(st("m"));
                }
                _ => {}
            }
        }
        out
    }

    pub fn fraction(&self) -> f32 {
        ((self.s as f32 + self.sf) / self.n as f32).clamp(0.0, 1.0)
    }
}

fn rect_of(r: Rect) -> wry::Rect {
    wry::Rect {
        position: LogicalPosition::new(r.left() as f64, r.top() as f64).into(),
        size: LogicalSize::new(r.width().max(1.0) as f64, r.height().max(1.0) as f64).into(),
    }
}
fn key_of(r: Rect) -> [i32; 4] {
    [
        r.left() as i32,
        r.top() as i32,
        r.width() as i32,
        r.height() as i32,
    ]
}

/// JS 문자열로 안전하게
pub fn q(s: &str) -> String {
    Value::String(s.to_string()).to_string()
}
