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
    /// 그린 쪽. `img`가 없으면 그리지 않았거나(화면에서 벗어난 요청) 그리지 못한 것.
    /// 화면에 올릴 그림 모양으로 바꾸는 일까지 이 스레드에서 끝내 둡니다 (화면 스레드가 멈칫하지 않게).
    Page {
        page: usize,
        px_w: u32,
        invert: bool,
        img: Option<egui::ColorImage>,
    },
    Failed(String),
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

pub fn spawn(path: PathBuf, lib: PathBuf, slot: CtxSlot) -> PdfHandle {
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

        let n_pages = sizes_len;
        while let Ok(first) = req_rx.recv() {
            // 밀린 요청을 모아 최신 것부터 처리
            let mut reqs = vec![first];
            while let Ok(r) = req_rx.try_recv() {
                reqs.push(r);
            }
            reqs.reverse();
            reqs.sort_by_key(|r| r.page);
            reqs.dedup_by_key(|r| r.page);
            for r in reqs {
                if r.page >= n_pages {
                    continue;
                }
                let skip = |msg_tx: &Sender<PdfMsg>| {
                    let _ = msg_tx.send(PdfMsg::Page {
                        page: r.page,
                        px_w: 0,
                        invert: r.invert,
                        img: None,
                    });
                };
                let (a, b) = *wanted2.lock().unwrap();
                if r.page + 1 < a || r.page > b + 1 {
                    skip(&msg_tx);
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
                    Ok((w, h, mut rgba)) if w > 0 && rgba.len() == w * h * 4 => {
                        if r.invert {
                            for px in rgba.chunks_exact_mut(4) {
                                px[0] = 255 - px[0];
                                px[1] = 255 - px[1];
                                px[2] = 255 - px[2];
                            }
                        }
                        // PDFium은 흰 바탕 위에 불투명하게 그리므로 투명도 계산 없이 그대로 옮깁니다.
                        let img = egui::ColorImage::from_rgba_premultiplied([w, h], &rgba);
                        let _ = msg_tx.send(PdfMsg::Page {
                            page: r.page,
                            px_w: r.px_w,
                            invert: r.invert,
                            img: Some(img),
                        });
                    }
                    _ => skip(&msg_tx),
                }
                wake(&slot);
            }
        }
    });
    PdfHandle { tx, rx, wanted }
}
