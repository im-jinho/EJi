//! 별도 스레드에서 PDF 전체를 메모리로 읽은 뒤 PDFium으로 필요한 쪽을 그립니다.
use eframe::egui;
use pdfium_render::prelude::*;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

pub struct PdfReq {
    pub page: usize,
    pub px_w: u32,
    pub invert: bool,
}
pub enum PdfMsg {
    Opened {
        sizes: Vec<(f32, f32)>,
        toc: Vec<(String, u8, usize)>,
    },
    Page {
        page: usize,
        px_w: u32,
        invert: bool,
        w: usize,
        h: usize,
        rgba: Vec<u8>,
    },
    Failed(String),
    /// 쪽의 글자 (QR 표시용)
    #[expect(dead_code, reason = "QR 표시용: 화면 쪽은 아직 연결 안 됨")]
    Text {
        page: usize,
        text: String,
    },
}
pub type CtxSlot = Arc<Mutex<Option<egui::Context>>>;

pub struct PdfHandle {
    pub tx: Sender<PdfReq>,
    pub rx: Receiver<PdfMsg>,
    /// 지금 화면에 필요한 쪽 범위. 범위를 벗어난 오래된 요청은 건너뜁니다.
    pub wanted: Arc<Mutex<(usize, usize)>>,
}

// ---------- PDF 엔진 ----------
// PDFium은 프로세스에서 한 번만 불러올 수 있습니다. 예전에는 PDF를 열 때마다 새로 불러오려다
// 두 번째 PDF부터 '이미 불러옴' 오류가 났고, 그게 'pdfium.dll이 없다'는 문구로 보였습니다.
// 이제 한 번 불러온 엔진을 계속 씁니다.
struct Engine(Pdfium);
// thread_safe 기능에서 PDFium 호출은 라이브러리 안의 전역 잠금으로 차례차례 실행됩니다.
unsafe impl Sync for Engine {}
unsafe impl Send for Engine {}
static ENGINE: OnceLock<Result<Engine, String>> = OnceLock::new();

#[cfg(eji_embed_pdfium)]
static EMBEDDED_DLL: &[u8] = include_bytes!(env!("EJI_PDFIUM_DLL"));

/// 실행 파일 옆에 dll이 없으면 exe 안에 넣어 둔 것을 데이터 폴더에 한 번 풀어 씁니다.
fn resolve(lib: &Path) -> Result<PathBuf, String> {
    if lib.is_file() {
        return Ok(lib.to_path_buf());
    }
    #[cfg(eji_embed_pdfium)]
    {
        let dir = crate::store::cache_dir()
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(std::env::temp_dir);
        let out = dir.join(format!("pdfium-{}.dll", EMBEDDED_DLL.len()));
        if std::fs::metadata(&out).map(|m| m.len() as usize).ok() != Some(EMBEDDED_DLL.len()) {
            let _ = std::fs::create_dir_all(&dir);
            let tmp = out.with_extension(format!("tmp{}", std::process::id()));
            std::fs::write(&tmp, EMBEDDED_DLL)
                .map_err(|e| format!("PDF 엔진을 풀어 놓지 못했습니다 ({e})"))?;
            if std::fs::rename(&tmp, &out).is_err() {
                let _ = std::fs::remove_file(&tmp); // 다른 창이 먼저 풀어 놓은 경우
            }
        }
        return Ok(out);
    }
    #[allow(unreachable_code)]
    Err(format!(
        "PDF 엔진 파일을 찾을 수 없습니다: {}\n(zip 안에서 바로 실행했다면, 압축을 모두 푼 뒤 실행하세요)",
        lib.display()
    ))
}

fn engine(lib: &Path) -> Result<&'static Pdfium, String> {
    let e = ENGINE.get_or_init(|| {
        let path = resolve(lib)?;
        Pdfium::bind_to_library(&path)
            .map(|b| Engine(Pdfium::new(b)))
            .map_err(|e| format!("PDF 엔진을 불러오지 못했습니다 ({e:?})"))
    });
    match e {
        Ok(e) => Ok(&e.0),
        Err(m) => Err(m.clone()),
    }
}

/// 앱이 뜰 때 미리 엔진을 불러 둡니다 (서재에서 PDF를 열 때 기다림을 줄임).
pub fn preload(lib: PathBuf) {
    std::thread::spawn(move || {
        let _ = engine(&lib);
    });
}

fn wake(slot: &CtxSlot) {
    if let Some(ctx) = slot.lock().unwrap().as_ref() {
        ctx.request_repaint();
    }
}

pub fn spawn(path: PathBuf, lib: PathBuf, slot: CtxSlot, thumb: Option<PathBuf>) -> PdfHandle {
    let (tx, req_rx) = channel::<PdfReq>();
    let (msg_tx, rx) = channel::<PdfMsg>();
    let wanted = Arc::new(Mutex::new((0usize, 3usize)));
    let wanted2 = wanted.clone();
    std::thread::spawn(move || {
        crate::slow();
        let fail = |m: String| {
            let _ = msg_tx.send(PdfMsg::Failed(m));
            wake(&slot);
        };
        let pdfium = match engine(&lib) {
            Ok(p) => p,
            Err(m) => return fail(m),
        };
        // 예전 빠른 보기처럼 파일을 한 번에 통째로 읽어 메모리에서 엽니다.
        // (네트워크 드라이브에서 조각조각 읽는 것보다 빠르고, 읽기 실수로 깨질 일이 없습니다)
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) => return fail(format!("파일을 열 수 없습니다 ({e})")),
        };
        let doc = match pdfium.load_pdf_from_byte_vec(bytes, None) {
            Ok(d) => d,
            Err(PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::PasswordError)) => {
                return fail("암호가 걸린 PDF는 열 수 없습니다".into());
            }
            Err(e) => return fail(format!("PDF를 열 수 없습니다 ({e:?})")),
        };
        let sizes: Vec<(f32, f32)> = match doc.pages().page_sizes() {
            Ok(v) => v
                .iter()
                .map(|r| (r.width().value.max(1.0), r.height().value.max(1.0)))
                .collect(),
            Err(e) => return fail(format!("PDF 쪽 정보를 읽을 수 없습니다 ({e:?})")),
        };
        if sizes.is_empty() {
            return fail("쪽이 없는 PDF입니다".into());
        }
        let mut toc = Vec::new();
        for bm in doc.bookmarks().iter().take(5000) {
            let Some(title) = bm.title() else { continue };
            let Some(page) = bm.destination().and_then(|d| d.page_index().ok()) else {
                continue;
            };
            let mut depth = 0u8;
            let mut p = bm.parent();
            while let Some(x) = p {
                depth = depth.saturating_add(1);
                if depth > 8 {
                    break;
                }
                p = x.parent();
            }
            toc.push((title, depth, page as usize));
        }
        let sizes_len = sizes.len();
        let _ = msg_tx.send(PdfMsg::Opened { sizes, toc });
        wake(&slot);

        let mut thumb = thumb;
        let n_pages = sizes_len;
        loop {
            let first = match req_rx.recv_timeout(std::time::Duration::from_millis(1500)) {
                Ok(r) => r,
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                Err(_) => {
                    // 한가할 때 서재에 보일 표지(첫 쪽)를 작게 저장
                    if let Some(out) = thumb.take() {
                        if let Ok(page) = doc.pages().get(0) {
                            if let Ok(bmp) = page
                                .render_with_config(&PdfRenderConfig::new().set_target_width(300))
                            {
                                if let Some(dir) = out.parent() {
                                    let _ = std::fs::create_dir_all(dir);
                                }
                                let _ = image::save_buffer(
                                    &out,
                                    &bmp.as_rgba_bytes(),
                                    bmp.width() as u32,
                                    bmp.height() as u32,
                                    image::ColorType::Rgba8,
                                );
                            }
                        }
                    }
                    continue;
                }
            };
            // 밀린 요청을 모아 최신 것부터 처리
            let mut reqs = vec![first];
            while let Ok(r) = req_rx.try_recv() {
                reqs.push(r);
            }
            reqs.reverse();
            reqs.sort_by_key(|r| (r.page, r.px_w == 0));
            reqs.dedup_by_key(|r| (r.page, r.px_w == 0));
            for r in reqs {
                if r.page >= n_pages {
                    continue;
                }
                if r.px_w == 0 {
                    // 폭 0은 그리기가 아니라 글자 요청
                    let text = doc
                        .pages()
                        .get(r.page as i32)
                        .and_then(|p| Ok(p.text()?.all()))
                        .unwrap_or_default();
                    let _ = msg_tx.send(PdfMsg::Text { page: r.page, text });
                    wake(&slot);
                    continue;
                }
                let (a, b) = *wanted2.lock().unwrap();
                if r.page + 1 < a || r.page > b + 1 {
                    let _ = msg_tx.send(PdfMsg::Page {
                        page: r.page,
                        px_w: 0,
                        invert: r.invert,
                        w: 0,
                        h: 0,
                        rgba: Vec::new(),
                    });
                    continue;
                }
                let rendered = doc.pages().get(r.page as i32).and_then(|page| {
                    let bmp = page.render_with_config(
                        &PdfRenderConfig::new().set_target_width(r.px_w as i32),
                    )?;
                    Ok((
                        bmp.width() as usize,
                        bmp.height() as usize,
                        bmp.as_rgba_bytes(),
                    ))
                });
                match rendered {
                    Ok((w, h, mut rgba)) => {
                        if r.invert {
                            for px in rgba.chunks_exact_mut(4) {
                                px[0] = 255 - px[0];
                                px[1] = 255 - px[1];
                                px[2] = 255 - px[2];
                            }
                        }
                        let _ = msg_tx.send(PdfMsg::Page {
                            page: r.page,
                            px_w: r.px_w,
                            invert: r.invert,
                            w,
                            h,
                            rgba,
                        });
                    }
                    Err(_) => {
                        let _ = msg_tx.send(PdfMsg::Page {
                            page: r.page,
                            px_w: 0,
                            invert: r.invert,
                            w: 0,
                            h: 0,
                            rgba: Vec::new(),
                        });
                    }
                }
                wake(&slot);
            }
        }
    });
    PdfHandle { tx, rx, wanted }
}
