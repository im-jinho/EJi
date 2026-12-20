//! 책을 화면에 그리는 부분: 글 문서(TXT·EPUB)와 PDF. 둘 다 스크롤 / 한 쪽 / 두 쪽 보기를 지원합니다.
use crate::css::Len;
use crate::flow::{Block, FlowDoc};
use crate::pdf::{PdfHandle, PdfReq};
use crate::store::{self, Pos};
use eframe::egui::{
    self, Align, Color32, FontFamily, FontId, Pos2, Rect, TextFormat, TextureHandle,
    TextureOptions, Vec2, text::LayoutJob,
};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// 빠른 보기 본문의 위 여백. 위쪽 도구 막대(약 40px)가 떠도 첫 줄을 가리지 않게
pub const PAD_TOP: f32 = 48.0;
/// 빠른 보기 본문의 좌우 여백(한쪽)과 쪽 보기의 아래 여백
pub const PAD_SIDE: f32 = 48.0;
pub const PAD_BOT: f32 = 40.0;
/// 끌어서 고른 글의 한쪽 끝: (장, 문단, 문단 안 글자 위치). 문서 기준이라 넘기거나 스크롤해도 유지됩니다.
pub type Mark = (usize, usize, usize);

/// 돌아가는 로딩 표시
pub fn spinner(p: &egui::Painter, c: Pos2, r: f32, color: Color32, t: f64) {
    let a0 = (t * 4.5) as f32;
    let pts: Vec<Pos2> = (0..=28)
        .map(|i| {
            let a = a0 + i as f32 / 28.0 * 4.4;
            c + r * Vec2::new(a.cos(), a.sin())
        })
        .collect();
    p.add(egui::Shape::line(
        pts,
        egui::Stroke::new((r * 0.22).max(2.0), color),
    ));
}

// ---------- 글 문서 보기 (TXT, EPUB) ----------
#[derive(Clone)]
pub enum Laid {
    /// 조판 결과와 그릴 때의 가로 위치(단 왼쪽 기준), 바탕색 상자
    Text(Arc<egui::Galley>, f32, Option<Bx>),
    /// 그림과 크기, 오른쪽에 붙일지
    Img(egui::TextureId, Vec2, bool),
    Space,
    Rule,
    /// 아직 읽어 오는 중인 장·그림 (돌아가는 표시만 그림, 보관하지 않음)
    Wait,
}
/// 양쪽 정렬 문단의 들여쓰기 자리 글자 (한글 채움 문자, 투명하게 그림)
const INDENT_CH: char = '\u{3164}';
/// 문단 뒤에 칠할 바탕색 상자: 가로 범위(단 왼쪽 기준)와 문단 위·아래에서 칠하지 않을 높이
#[derive(Clone, Copy)]
pub struct Bx {
    /// 바탕색 (없으면 칠하지 않음)
    color: Option<Color32>,
    /// 테두리: 위·오른쪽·아래·왼쪽 (굵기, 색)
    bd: [Option<(f32, Color32)>; 4],
    x0: f32,
    x1: f32,
    top: f32,
    bot: f32,
    /// 상자의 첫·끝 문단 (위·아래 테두리를 여기서만 그림)
    first: bool,
    last: bool,
}
/// 아직 안 읽은 장으로 이동했을 때, 장이 도착하면 맞출 자리
#[derive(Clone, Copy)]
enum Pend {
    /// 장 안의 비율 (0~1)
    Frac(f32),
    /// 목차 항목 번호 (장 안의 정확한 문단은 장을 읽어야 알 수 있음)
    Toc(usize),
    /// 장의 끝 (위로 거슬러 올라가다 들어온 경우)
    End,
    /// 링크가 가리키는 자리 (`pend_anchor`의 id)
    Anchor,
}
pub struct Sty {
    pub col_w: f32,
    pub ncols: usize,
    pub gap: f32,
    /// 쪽 단위 보기에서 한 단의 높이
    pub col_h: f32,
    pub vh: f32,
    pub font: f32,
    pub lh: f32,
    pub fg: Color32,
    pub muted: Color32,
    pub dark: bool,
    /// 책 서식 따르기 (EPUB·MD). 앱에서는 늘 켬, 끄는 건 조판 벤치에서만
    pub styled: bool,
    pub paged: bool,
    pub body: FontFamily,
    pub bold: FontFamily,
    /// 본문과 다른 글꼴 (본문이 명조면 고딕, 고딕이면 명조): 책이 본문과 다르게 지정한 부분에 씀
    pub alt: FontFamily,
    /// 사용자 본문 글꼴이 명조인지 (책이 본문에 글꼴을 정하지 않은 장에서, 명조·고딕을 지정한 부분을 고를 때)
    pub serif: bool,
    /// 링크 글자색
    pub link: Color32,
    pub key: u64,
}
type At = (usize, usize, f32);

pub struct FlowView {
    pub doc: FlowDoc,
    pub s: usize,
    pub b: usize,
    pub off: f32,
    restore: Option<f32>,
    cache: HashMap<(usize, usize), (Laid, f32, f32)>, // (내용, 전체 높이, 위 여백)
    key: u64,
    tex: HashMap<String, Option<(TextureHandle, Vec2)>>,
    pub epub: bool,
    /// 다음 장들을 뒤에서 미리 읽는 일꾼
    ahead: Option<Ahead>,
    /// 아직 안 읽은 장으로 이동한 경우, 그 장과 도착하면 맞출 자리
    pending: Option<(usize, Pend)>,
    /// 그림이 안 와서 다시 받아 오게 한 장 (한 번만 부탁)
    img_asked: HashSet<usize>,
    /// 쪽 넘김 기록 (넘기기 전 자리, 넘긴 뒤 자리): 바로 앞으로 돌아갈 때 같은 쪽 묶음으로 돌아가게
    flips: Vec<(At, At)>,
    /// 앞으로 넘김 기록 (같은 방식, 다음 쪽으로 돌아갈 때)
    back_flips: Vec<(At, At)>,
    /// 링크로 이동한 자리가 아직 안 읽은 장이면, 그 장 안의 id
    pend_anchor: Option<String>,
    /// 링크로 이동하기 전 자리들 (돌아가기)
    pub back: Vec<At>,
    /// 지난 화면에 그린 글 문단들: (그린 자리, 장, 문단, 조판) → 링크 누르기
    hits: Vec<(Rect, Pos2, usize, usize, Arc<egui::Galley>)>,
    /// 끌어서 고른 글 (시작한 끝, 지금 끝)
    pub sel: Option<(Mark, Mark)>,
}
/// 다음 장을 뒤에서 미리 읽어 두는 일꾼. 책을 연 스레드가 이어서 맡습니다.
pub struct Ahead {
    pub ask: std::sync::mpsc::Sender<usize>,
    pub got: std::sync::mpsc::Receiver<crate::flow::Prepared>,
    pub asked: HashSet<usize>,
}
impl FlowView {
    /// 뒤의 일꾼을 붙입니다. 이때부터 화면 쪽은 파일을 직접 읽지 않습니다.
    pub fn set_ahead(&mut self, a: Ahead) {
        self.ahead = Some(a);
        self.doc.lazy = true;
    }
    /// 미리 읽은 장을 받아 두고, 화면에 필요한 장과 지금 장 앞뒤 장을 읽어 오게 합니다.
    /// 장이 새로 도착했으면 true (다시 그려야 함).
    fn absorb(&mut self) -> bool {
        let Some(a) = self.ahead.as_mut() else {
            return false;
        };
        let mut arrived = Vec::new();
        while let Ok(p) = a.got.try_recv() {
            arrived.push(p.s);
            self.doc.accept(p);
        }
        // 화면이 부탁한 장이 먼저, 그다음 앞뒤 장
        let want = std::mem::take(&mut self.doc.want);
        for t in want
            .into_iter()
            .chain([self.s + 1, self.s + 2, self.s.saturating_sub(1)])
        {
            if t < self.doc.sections.len() && !self.doc.loaded(t) && a.asked.insert(t) {
                let _ = a.ask.send(t);
            }
        }
        for s in &arrived {
            // "읽는 중" 자리로 잡아 둔 조판을 버리고, 이동해 둔 자리를 맞춥니다.
            self.cache.retain(|k, _| k.0 != *s);
            self.img_asked.remove(s);
            if let Some((ps, how)) = self.pending.filter(|p| p.0 == *s) {
                self.pending = None;
                if self.s == ps {
                    let n = self.doc.len(ps);
                    match how {
                        Pend::Frac(f) => {
                            self.b = ((f * n as f32) as usize).min(n.saturating_sub(1));
                            self.off = 0.0;
                        }
                        Pend::End => {
                            self.b = n.saturating_sub(1);
                            self.off = 0.0;
                        }
                        Pend::Toc(i) => {
                            if let Some(t) = self.doc.toc.get(i) {
                                self.b = t.blk.min(n.saturating_sub(1));
                                self.off = 0.0;
                            }
                        }
                        Pend::Anchor => {
                            let id = self.pend_anchor.take().unwrap_or_default();
                            self.b = self.doc.sections[ps]
                                .ids
                                .get(&id)
                                .copied()
                                .unwrap_or(0)
                                .min(n.saturating_sub(1));
                            self.off = 0.0;
                        }
                    }
                    self.restore = None;
                }
            }
        }
        !arrived.is_empty()
    }
    pub fn new(mut doc: FlowDoc, pos: Option<Pos>) -> Self {
        let mut p = pos.unwrap_or_default();
        // 원본 서식 보기에서 저장한 자리(장 안의 비율)면 문단으로 바꿉니다.
        if p.b == 0 && p.f == 0.0 && p.sf > 0.0 {
            let n = doc.len(p.s);
            p.b = ((p.sf * n as f32) as usize).min(n.saturating_sub(1));
        }
        let epub = doc.sections.first().is_some_and(|s| !s.path.is_empty());
        Self {
            doc,
            s: p.s,
            b: p.b,
            off: 0.0,
            restore: Some(p.f),
            cache: HashMap::new(),
            key: 0,
            tex: HashMap::new(),
            epub,
            ahead: None,
            pending: None,
            img_asked: HashSet::new(),
            flips: Vec::new(),
            back_flips: Vec::new(),
            pend_anchor: None,
            back: Vec::new(),
            hits: Vec::new(),
            sel: None,
        }
    }
    pub fn next(&mut self, s: usize, b: usize) -> Option<(usize, usize)> {
        if b + 1 < self.doc.len(s) {
            return Some((s, b + 1));
        }
        (s + 1..self.doc.sections.len())
            .find(|&t| self.doc.len(t) > 0)
            .map(|t| (t, 0))
    }
    fn prev(&mut self, s: usize, b: usize) -> Option<(usize, usize)> {
        if b > 0 {
            return Some((s, b - 1));
        }
        (0..s)
            .rev()
            .find(|&t| self.doc.len(t) > 0)
            .map(|t| (t, self.doc.len(t) - 1))
    }
    /// 현재 위치가 실제 문단을 가리키게 맞춥니다.
    fn valid(&mut self) {
        self.s = self.s.min(self.doc.sections.len().saturating_sub(1));
        if self.b < self.doc.len(self.s) {
            return;
        }
        self.off = 0.0;
        self.restore = None;
        let n = self.doc.len(self.s);
        if n > 0 {
            self.b = n - 1;
        } else if let Some((s, b)) = self.next(self.s, 0).or_else(|| self.prev(self.s, 0)) {
            self.s = s;
            self.b = b;
        } else {
            self.b = 0;
        }
    }
    /// 그림의 화면용 텍스처. 바깥 None은 "아직 도착 안 함"(뒤에서 읽는 중), 안쪽 None은 "그림 없음·못 읽음".
    fn image(&mut self, ui: &egui::Ui, path: &str) -> Option<Option<(egui::TextureId, Vec2)>> {
        if !self.tex.contains_key(path) {
            // 미리 풀어 둔 그림이 있으면 그것을 씁니다. 화면 쪽(lazy)은 파일을 읽지 않고 기다립니다.
            let img = match self.doc.pre.remove(path) {
                Some(p) => p,
                None if self.doc.lazy => return None,
                None => self.doc.decode_image(path),
            };
            let loaded = img.map(|rgba| {
                let size = [rgba.width() as usize, rgba.height() as usize];
                let tex = ui.ctx().load_texture(
                    path,
                    egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()),
                    TextureOptions::LINEAR,
                );
                (tex, Vec2::new(size[0] as f32, size[1] as f32))
            });
            self.tex.insert(path.to_string(), loaded);
        }
        Some(
            self.tex
                .get(path)
                .and_then(|t| t.as_ref())
                .map(|(t, s)| (t.id(), *s)),
        )
    }
    /// "읽는 중" 자리의 높이: 한 화면(쪽)을 차지해서 그 뒤가 엉뚱하게 당겨 오지 않게
    fn wait_h(sty: &Sty) -> f32 {
        if sty.paged {
            sty.col_h
        } else {
            (sty.vh - PAD_TOP).max(80.0)
        }
    }
    fn laid(&mut self, ui: &egui::Ui, sty: &Sty, s: usize, b: usize) -> (Laid, f32, f32) {
        // 글자 조판 결과(Galley)는 보관하지 않습니다. 글자 이미지가 갱신되면 옛 결과가 깨지므로
        // 매번 egui에 맡기고(내부에서 재사용됨), 그림·빈칸만 기억합니다.
        if let Some(x) = self.cache.get(&(s, b)) {
            if !matches!(x.0, Laid::Text(..)) {
                return x.clone();
            }
        }
        enum Tmp {
            Job(LayoutJob, f32, f32, f32, Option<Bx>),
            Img(String, crate::flow::ImgSz),
            Gap(f32),
            Rule,
            None,
        }
        self.doc.load_section(s);
        if self.doc.lazy && !self.doc.loaded(s) {
            // 아직 안 읽은 장: 일꾼에게 부탁해 두고(load_section) 자리만 잡습니다. 보관하지 않음.
            return (Laid::Wait, Self::wait_h(sty), 0.0);
        }
        let para_gap = self.doc.para_gap;
        let styled = sty.styled && self.doc.rich;
        let tmp = match self
            .doc
            .sections
            .get(s)
            .and_then(|x| x.blocks.as_ref())
            .and_then(|v| v.get(b))
        {
            Some(Block::Text { runs, level, st }) => {
                let mut job = LayoutJob::default();
                if styled {
                    // 책 서식: 정렬(양쪽 포함)·들여쓰기·여백·글자 크기·굵게·기울임·색·바탕색·밑줄·취소선·첨자·고정폭·자간
                    let ml = (st.ml * sty.font).min(sty.col_w * 0.3);
                    let mr = (st.mr * sty.font).min(sty.col_w * 0.2);
                    let w = sty.col_w - ml - mr;
                    job.wrap.max_width = w;
                    let dx = match st.align {
                        1 => {
                            job.halign = Align::Center;
                            ml + w / 2.0
                        }
                        2 => {
                            job.halign = Align::RIGHT;
                            ml + w
                        }
                        3 => {
                            job.justify = true;
                            ml
                        }
                        _ => ml,
                    };
                    let mut lead = if matches!(st.align, 0 | 3) {
                        (st.indent * sty.font).max(0.0)
                    } else {
                        0.0
                    };
                    // 책이 본문과 다르게 준 줄 간격만 비율로 (본문은 사용자 설정)
                    let lhv = sty.lh * if st.lh > 0.0 { st.lh } else { 1.0 };
                    if job.justify && lead > 0.0 {
                        // egui의 양쪽 정렬은 첫 줄 들여쓰기(leading_space)를 지우므로, 들여쓰기 폭만 한 투명 글자를 앞에 둡니다.
                        let w = ui.ctx().fonts_mut(|f| {
                            f.glyph_width(&FontId::new(100.0, sty.body.clone()), INDENT_CH)
                        }) / 100.0;
                        if w > 0.2 {
                            let sz = lead / w;
                            job.append(
                                &INDENT_CH.to_string(),
                                0.0,
                                TextFormat {
                                    font_id: FontId::new(sz, sty.body.clone()),
                                    color: Color32::TRANSPARENT,
                                    line_height: Some(sz.min(sty.font * lhv)),
                                    ..Default::default()
                                },
                            );
                            lead = 0.0;
                        }
                    }
                    for r in runs {
                        let size = sty.font * r.size;
                        let family = if r.mono {
                            FontFamily::Monospace
                        } else if r.bold {
                            sty.bold.clone()
                        } else if match r.fam {
                            1 => true,
                            2 => !sty.serif,
                            3 => sty.serif,
                            _ => false,
                        } {
                            sty.alt.clone()
                        } else {
                            sty.body.clone()
                        };
                        let size = if r.mono { size * 0.92 } else { size };
                        // 배경과 잘 구분되지 않는 글자색은 버림 (어두운 테마에서 검은 글자 등)
                        let color = r
                            .color
                            .filter(|c| {
                                let l = 0.3 * c[0] as f32 + 0.59 * c[1] as f32 + 0.11 * c[2] as f32;
                                if sty.dark { l > 110.0 } else { l < 170.0 }
                            })
                            .map_or(if r.link.is_some() { sty.link } else { sty.fg }, |c| {
                                Color32::from_rgb(c[0], c[1], c[2])
                            });
                        let line = egui::Stroke::new((size / 16.0).max(1.0), color);
                        let fmt = TextFormat {
                            font_id: FontId::new(size, family),
                            color,
                            // 첨자는 줄 높이를 늘리지 않게 본문 기준 줄 높이
                            // 책이 본문과 다르게 준 줄 간격은 비율로 (본문은 사용자 설정 그대로)
                            line_height: Some(
                                if r.va != 0 {
                                    sty.font * lhv
                                } else {
                                    size * lhv
                                }
                                .max(size * 1.05),
                            ),
                            italics: r.italic,
                            underline: if r.deco & 1 != 0 {
                                line
                            } else {
                                egui::Stroke::NONE
                            },
                            strikethrough: if r.deco & 2 != 0 {
                                line
                            } else {
                                egui::Stroke::NONE
                            },
                            valign: match r.va {
                                1 => Align::TOP,
                                -1 => Align::BOTTOM,
                                _ => Align::BOTTOM,
                            },
                            extra_letter_spacing: r.ls * size,
                            // 바탕색은 반투명하게 (어느 테마에서도 글자가 보이게)
                            background: r.bg.map_or(Color32::TRANSPARENT, |c| {
                                Color32::from_rgba_unmultiplied(
                                    c[0],
                                    c[1],
                                    c[2],
                                    if sty.dark { 70 } else { 110 },
                                )
                            }),
                            ..Default::default()
                        };
                        job.append(&r.text, lead, fmt);
                        lead = 0.0;
                    }
                    // 바탕색 상자: 밝은 상자만 (어두운 상자는 흰 글자를 전제로 하므로 밝은 테마에서 읽기 어려움)
                    // 테두리: 색이 없거나 바탕과 구분되지 않으면 흐린 글자색
                    let lum =
                        |c: [u8; 3]| 0.3 * c[0] as f32 + 0.59 * c[1] as f32 + 0.11 * c[2] as f32;
                    let bx = st.bx.and_then(|x| {
                        let color = x.bg.filter(|c| lum(*c) > 150.0).map(|c| {
                            Color32::from_rgba_unmultiplied(
                                c[0],
                                c[1],
                                c[2],
                                if sty.dark { 28 } else { 255 },
                            )
                        });
                        let mut bd = [None; 4];
                        for i in 0..4 {
                            if x.bd[i] > 0.0 {
                                let c = x.bdc[i]
                                    .filter(|c| {
                                        if sty.dark {
                                            lum(*c) > 70.0
                                        } else {
                                            lum(*c) < 235.0
                                        }
                                    })
                                    .map_or(sty.muted, |c| Color32::from_rgb(c[0], c[1], c[2]));
                                bd[i] = Some((x.bd[i].clamp(1.0, 3.0), c));
                            }
                        }
                        if color.is_none() && bd.iter().all(|b| b.is_none()) {
                            return None;
                        }
                        let pad = sty.font * if color.is_some() { 0.6 } else { 0.35 };
                        Some(Bx {
                            color,
                            bd,
                            x0: (st.bx_ml * sty.font).min(sty.col_w * 0.3),
                            x1: sty.col_w - (st.bx_mr * sty.font).min(sty.col_w * 0.2),
                            top: if st.bx_first {
                                (st.mt * sty.font - pad).max(0.0)
                            } else {
                                0.0
                            },
                            bot: if st.bx_last {
                                (st.mb * sty.font - pad).max(0.0)
                            } else {
                                0.0
                            },
                            first: st.bx_first,
                            last: st.bx_last,
                        })
                    });
                    Tmp::Job(job, st.mt * sty.font, st.mb * sty.font, dx, bx)
                } else {
                    let scale = [1.0, 1.6, 1.4, 1.25, 1.12, 1.05, 1.0][(*level as usize).min(6)];
                    let size = sty.font * scale;
                    job.wrap.max_width = sty.col_w;
                    for r in runs {
                        let family = if r.bold || *level > 0 {
                            sty.bold.clone()
                        } else {
                            sty.body.clone()
                        };
                        job.append(
                            &r.text,
                            0.0,
                            TextFormat {
                                font_id: FontId::new(size, family),
                                color: if r.link.is_some() { sty.link } else { sty.fg },
                                line_height: Some(size * sty.lh),
                                italics: r.italic,
                                ..Default::default()
                            },
                        );
                    }
                    let (top, bottom) = if *level > 0 {
                        (sty.font * 0.5, sty.font * 0.7)
                    } else {
                        (0.0, sty.font * para_gap)
                    };
                    Tmp::Job(job, top, bottom, 0.0, None)
                }
            }
            Some(Block::Image(p, sz)) => Tmp::Img(p.clone(), *sz),
            Some(Block::Gap(n)) => Tmp::Gap(*n),
            Some(Block::Rule) => Tmp::Rule,
            None => Tmp::None,
        };
        let out = match tmp {
            Tmp::Job(job, top, bottom, dx, bx) => {
                let g = ui.painter().layout_job(job);
                let h = g.size().y + top + bottom;
                (Laid::Text(g, dx, bx), h, top)
            }
            Tmp::Img(path, sz) => match self.image(ui, &path) {
                Some(Some((id, natural))) => {
                    let max_h = if sty.paged {
                        sty.col_h - sty.font
                    } else {
                        sty.vh * 0.9
                    };
                    let mut want = natural;
                    if styled {
                        // 책이 정한 크기: %는 담는 상자 너비 대비, 길이는 글자 크기 기준(글자를 키우면 같이 커짐)
                        let px = |l: Len| match l {
                            Len::Pct(p) => p * sz.wf * sty.col_w,
                            Len::Em(e) => e * sty.font,
                        };
                        if let Some(w) = sz.w.map(px) {
                            want = natural * (w / natural.x);
                        } else if let Some(Len::Em(e)) = sz.h {
                            want = natural * (e * sty.font / natural.y);
                        }
                        if let Some(m) = sz.maxw.map(px) {
                            if want.x > m {
                                want *= m / want.x;
                            }
                        }
                    }
                    let k = (sty.col_w / want.x).min(max_h / want.y).min(1.0);
                    let size = want * k;
                    (
                        Laid::Img(id, size, styled && sz.right),
                        size.y + sty.font * 0.8,
                        0.0,
                    )
                }
                Some(None) => (Laid::Space, 0.0, 0.0),
                None => {
                    // 그림이 아직 안 옴: 이 장을 다시 받아 오게 하고 자리만 잡습니다(보관하지 않음).
                    if self.img_asked.insert(s) {
                        self.doc.want.push(s);
                        if let Some(a) = self.ahead.as_mut() {
                            a.asked.remove(&s);
                        }
                    }
                    return (Laid::Wait, Self::wait_h(sty) * 0.5, 0.0);
                }
            },
            Tmp::Gap(n) => (Laid::Space, sty.font * n, 0.0),
            Tmp::Rule => (Laid::Rule, sty.font * 1.6, 0.0),
            Tmp::None => (Laid::Space, 0.0, 0.0),
        };
        if self.cache.len() > 6000 {
            self.cache.clear();
        }
        self.cache.insert((s, b), out.clone());
        out
    }
    /// 폭·글자 크기·테마가 바뀌면 조판을 버리고, 읽던 자리는 문단 안 비율로 유지합니다.
    pub fn sync(&mut self, ui: &egui::Ui, sty: &Sty) {
        if self.key != sty.key {
            if self.key != 0 && self.restore.is_none() {
                if let Some((_, h, _)) = self.cache.get(&(self.s, self.b)) {
                    self.restore = Some(if *h > 0.0 { self.off / h } else { 0.0 });
                }
            }
            self.cache.clear();
            self.key = sty.key;
        }
        self.valid();
        if let Some(f) = self.restore.take() {
            let h = self.laid(ui, sty, self.s, self.b).1;
            self.off = (f.clamp(0.0, 1.0) * h).floor();
            self.snap(ui, sty);
        }
    }
    pub fn scroll_by(&mut self, ui: &egui::Ui, sty: &Sty, dy: f32) {
        self.off += dy;
        loop {
            let h = self.laid(ui, sty, self.s, self.b).1;
            if self.off < h {
                break;
            }
            match self.next(self.s, self.b) {
                Some((s, b)) => {
                    self.off -= h;
                    self.s = s;
                    self.b = b;
                }
                None => {
                    self.off = self.off.min((h - sty.vh * 0.5).max(0.0));
                    break;
                }
            }
        }
        while self.off < 0.0 {
            match self.prev(self.s, self.b) {
                Some((s, b)) => {
                    self.s = s;
                    self.b = b;
                    self.off += self.laid(ui, sty, s, b).1;
                    // 거슬러 올라가다 아직 안 읽은 장에 들어오면, 장이 도착했을 때 그 장의 끝에 맞춥니다.
                    if self.doc.lazy && !self.doc.loaded(s) {
                        self.pending = Some((s, Pend::End));
                    }
                }
                None => self.off = 0.0,
            }
        }
    }
    /// 화면 맨 위가 줄 중간에 걸리지 않게 줄 시작에 맞춥니다.
    pub fn snap(&mut self, ui: &egui::Ui, sty: &Sty) {
        if let (Laid::Text(g, _, _), _, top) = self.laid(ui, sty, self.s, self.b) {
            // 지금 자리가 들어 있는 줄의 시작으로
            let mut ys = g.rows.iter().map(|r| top + r.rect().top());
            let first = ys.next().unwrap_or(0.0);
            self.off = ys
                .take_while(|y| *y <= self.off + 0.5)
                .last()
                .unwrap_or(first)
                .max(0.0);
            if self.off <= first {
                self.off = if self.off + 0.5 >= first { first } else { 0.0 };
            }
        }
    }
    /// `start`에서 시작해 높이 `h`에 온전히 들어가는 데까지 채웠을 때, 다음 단이 시작할 자리와
    /// 이 단에서 그 자리의 세로 위치. 문서 끝까지 다 들어가면 None.
    fn page_end(&mut self, ui: &egui::Ui, sty: &Sty, start: At, h: f32) -> Option<(At, f32)> {
        let (mut s, mut b) = (start.0, start.1);
        let mut y = -start.2;
        let mut first = true;
        loop {
            let (l, bh, top) = self.laid(ui, sty, s, b);
            // 책 서식의 쪽 보기: 새 장과 쪽 나눔 지정에서는 새 쪽으로
            if !first && self.breaks_before(sty, s, b) {
                return Some(((s, b, 0.0), y));
            }
            match &l {
                Laid::Text(g, _, _) => {
                    let min_top = if first { start.2 + 1.0 } else { -1.0 };
                    if let Some(r) = g
                        .rows
                        .iter()
                        .find(|r| y + top + r.rect().bottom() > h && top + r.rect().top() > min_top)
                    {
                        let off = top + r.rect().top();
                        return Some(((s, b, off), y + off));
                    }
                }
                Laid::Img(_, size, _) => {
                    if !first && y + size.y > h {
                        return Some(((s, b, 0.0), y));
                    }
                }
                Laid::Wait => {
                    if !first && y + bh > h {
                        return Some(((s, b, 0.0), y));
                    }
                }
                _ => {}
            }
            y += bh;
            first = false;
            match self.next(s, b) {
                Some(n) => (s, b) = n,
                None => return None,
            }
        }
    }
    fn page_geom(sty: &Sty) -> (usize, f32) {
        if sty.paged {
            (sty.ncols, sty.col_h)
        } else {
            (1, sty.vh - PAD_TOP - 6.0)
        }
    }
    pub fn next_page(&mut self, ui: &egui::Ui, sty: &Sty) {
        let (n, h) = Self::page_geom(sty);
        let cur = (self.s, self.b, self.off);
        while let Some((from, to)) = self.back_flips.pop() {
            if (to.0, to.1) == (cur.0, cur.1) && (to.2 - cur.2).abs() < 0.5 {
                (self.s, self.b, self.off) = from;
                self.flips.push((to, from));
                return;
            }
        }
        let mut p = (self.s, self.b, self.off);
        for _ in 0..n {
            match self.page_end(ui, sty, p, h) {
                Some((q, _)) => p = q,
                None => return, // 마지막 화면
            }
        }
        let from = (self.s, self.b, self.off);
        if self.flips.len() >= 64 {
            self.flips.remove(0);
        }
        self.flips.push((from, p));
        (self.s, self.b, self.off) = p;
    }
    /// 책 서식의 쪽 보기에서 이 문단 앞에서 쪽이 나뉘는지 (새 장의 시작, page-break-before)
    fn breaks_before(&self, sty: &Sty, s: usize, b: usize) -> bool {
        if !(sty.paged && sty.styled && self.doc.rich) {
            return false;
        }
        b == 0
            || matches!(self.doc.sections.get(s).and_then(|x| x.blocks.as_ref()).and_then(|v| v.get(b)), Some(Block::Text { st, .. }) if st.brk)
    }
    pub fn prev_page(&mut self, ui: &egui::Ui, sty: &Sty) {
        let (n, h) = Self::page_geom(sty);
        // 방금 다음 쪽으로 넘겨 온 자리면 넘기기 전 자리로 그대로 (두 쪽 보기에서 묶음이 어긋나지 않게)
        let cur = (self.s, self.b, self.off);
        while let Some((from, to)) = self.flips.pop() {
            if (to.0, to.1) == (cur.0, cur.1) && (to.2 - cur.2).abs() < 0.5 {
                (self.s, self.b, self.off) = from;
                self.restore = None;
                self.back_flips.push((to, from));
                return;
            }
        }
        self.prev_page_calc(ui, sty, n, h);
        let to = (self.s, self.b, self.off);
        if to != cur {
            if self.back_flips.len() >= 64 {
                self.back_flips.remove(0);
            }
            self.back_flips.push((cur, to));
        }
    }
    fn prev_page_calc(&mut self, ui: &egui::Ui, sty: &Sty, n: usize, h: f32) {
        if sty.paged && sty.styled && self.doc.rich {
            // 쪽 나눔이 있으면 "한 화면 위로"로는 쪽 경계가 어긋나므로,
            // 바로 앞의 쪽 나눔(장 시작 등)부터 앞으로 다시 쪽을 나눠 지금 쪽 바로 앞 쪽을 찾습니다.
            let cur = (self.s, self.b, self.off);
            let (mut s, mut b) = if self.off > 0.5 {
                (cur.0, cur.1)
            } else {
                match self.prev(cur.0, cur.1) {
                    Some(x) => x,
                    None => return,
                }
            };
            while !self.breaks_before(sty, s, b) {
                match self.prev(s, b) {
                    Some(x) => (s, b) = x,
                    None => break,
                }
            }
            let before = |a: At, c: At| {
                (a.0, a.1) < (c.0, c.1) || ((a.0, a.1) == (c.0, c.1) && a.2 + 0.5 < c.2)
            };
            let mut p = (s, b, 0.0);
            for _ in 0..2000 {
                let mut q = p;
                let mut end = false;
                for _ in 0..n {
                    match self.page_end(ui, sty, q, h) {
                        Some((r, _)) => q = r,
                        None => {
                            end = true;
                            break;
                        }
                    }
                }
                if end || !before(q, cur) {
                    break;
                }
                p = q;
            }
            (self.s, self.b, self.off) = p;
            self.restore = None;
            if self.doc.lazy && !self.doc.loaded(p.0) {
                self.pending = Some((p.0, Pend::End));
            }
            return;
        }
        self.scroll_by(ui, sty, -(n as f32 * h - sty.font * sty.lh * 1.2).max(40.0));
        self.snap(ui, sty);
    }
    pub fn goto_end(&mut self, ui: &egui::Ui, sty: &Sty) {
        self.goto_fraction(1.0);
        while let Some((s, b)) = self.next(self.s, self.b) {
            self.s = s;
            self.b = b;
        }
        self.off = 0.0;
        let (n, h) = Self::page_geom(sty);
        let last = self.laid(ui, sty, self.s, self.b).1;
        let back = n as f32 * h - last - sty.font;
        if back > 0.0 {
            self.scroll_by(ui, sty, -back);
            self.snap(ui, sty);
        }
    }
    fn draw_col(
        &mut self,
        ui: &egui::Ui,
        sty: &Sty,
        clip: Rect,
        x0: f32,
        mut y: f32,
        from: (usize, usize),
    ) {
        let painter = ui.painter_at(clip);
        let (mut s, mut b) = from;
        loop {
            let (l, h, top) = self.laid(ui, sty, s, b);
            if y + h > clip.top() {
                match l {
                    Laid::Text(g, dx, bx) => {
                        if let Some(bx) = bx {
                            let r = Rect::from_min_max(
                                Pos2::new(x0 + bx.x0, y + bx.top),
                                Pos2::new(x0 + bx.x1, y + h - bx.bot),
                            );
                            if let Some(c) = bx.color {
                                let round = |a: bool| {
                                    if a && bx.bd.iter().all(|b| b.is_none()) {
                                        4
                                    } else {
                                        0
                                    }
                                };
                                let cr = egui::CornerRadius {
                                    nw: round(bx.first),
                                    ne: round(bx.first),
                                    sw: round(bx.last),
                                    se: round(bx.last),
                                };
                                painter.rect_filled(r, cr, c);
                            }
                            let line = |a: Pos2, b: Pos2, (w, c): (f32, Color32)| {
                                painter.line_segment([a, b], egui::Stroke::new(w, c))
                            };
                            if let (true, Some(b)) = (bx.first, bx.bd[0]) {
                                line(r.left_top(), r.right_top(), b);
                            }
                            if let Some(b) = bx.bd[1] {
                                line(r.right_top(), r.right_bottom(), b);
                            }
                            if let (true, Some(b)) = (bx.last, bx.bd[2]) {
                                line(r.left_bottom(), r.right_bottom(), b);
                            }
                            if let Some(b) = bx.bd[3] {
                                line(r.left_top(), r.left_bottom(), b);
                            }
                        }
                        let at = Pos2::new((x0 + dx).round(), (y + top).round());
                        if let Some((lo, hi)) = self.sel_range(s, b) {
                            Self::paint_sel(
                                &painter,
                                at,
                                &g,
                                lo,
                                hi,
                                sty.link.linear_multiply(0.3),
                            );
                        }
                        // 링크를 누를 수 있게 그린 자리를 기억 (보이는 부분만)
                        if self.hits.len() < 400 {
                            self.hits.push((clip, at, s, b, g.clone()));
                        }
                        painter.galley(at, g, sty.fg)
                    }
                    Laid::Img(id, size, right) => {
                        let x = if right {
                            sty.col_w - size.x
                        } else {
                            (sty.col_w - size.x) / 2.0
                        };
                        let r = Rect::from_min_size(Pos2::new((x0 + x).round(), y.round()), size);
                        painter.image(
                            id,
                            r,
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    }
                    Laid::Rule => {
                        let cy = y + h / 2.0;
                        painter.line_segment(
                            [
                                Pos2::new(x0 + sty.col_w * 0.3, cy),
                                Pos2::new(x0 + sty.col_w * 0.7, cy),
                            ],
                            egui::Stroke::new(1.0, sty.muted),
                        );
                    }
                    Laid::Space => {}
                    Laid::Wait => {
                        // 읽어 오는 중: 보이는 부분 가운데에 돌아가는 표시
                        let vis = Rect::from_min_max(
                            Pos2::new(x0, y.max(clip.top())),
                            Pos2::new(x0 + sty.col_w, (y + h).min(clip.bottom())),
                        );
                        if vis.height() > 30.0 {
                            spinner(
                                &painter,
                                vis.center(),
                                14.0,
                                sty.muted,
                                ui.input(|i| i.time),
                            );
                        }
                        ui.ctx()
                            .request_repaint_after(std::time::Duration::from_millis(50));
                    }
                }
            }
            y += h;
            if y > clip.bottom() {
                break;
            }
            match self.next(s, b) {
                Some(n) => (s, b) = n,
                None => break,
            }
        }
    }
    pub fn draw(&mut self, ui: &egui::Ui, rect: Rect, sty: &Sty) {
        self.hits.clear();
        if self.absorb() {
            // 장이 도착해 "읽는 중" 자리가 실제 내용으로 바뀜: 자리 맞춤을 한 번 더
            self.sync(ui, sty);
        }
        let n = if sty.paged { sty.ncols } else { 1 };
        let total_w = n as f32 * sty.col_w + (n - 1) as f32 * sty.gap;
        let left = (rect.center().x - total_w / 2.0).round();
        if !sty.paged {
            return self.draw_col(
                ui,
                sty,
                rect,
                left,
                rect.top() + PAD_TOP - self.off,
                (self.s, self.b),
            );
        }
        // 쪽 단위: 줄이 잘리지 않게, 온전히 들어가는 줄까지만 그립니다.
        let top = rect.top() + PAD_TOP;
        let mut start = (self.s, self.b, self.off);
        for c in 0..n {
            let x0 = left + c as f32 * (sty.col_w + sty.gap);
            let end = self.page_end(ui, sty, start, sty.col_h);
            let bottom = top + end.map_or(sty.col_h, |e| e.1.min(sty.col_h));
            let clip = Rect::from_min_max(
                Pos2::new(x0 - sty.gap * 0.4, top),
                Pos2::new(x0 + sty.col_w + sty.gap * 0.4, bottom),
            );
            self.draw_col(ui, sty, clip, x0, top - start.2, (start.0, start.1));
            match end {
                Some((p, _)) => start = p,
                None => break,
            }
        }
        if n == 2 {
            let x = rect.center().x.round();
            ui.painter_at(rect).line_segment(
                [Pos2::new(x, top), Pos2::new(x, top + sty.col_h)],
                egui::Stroke::new(1.0, sty.muted.gamma_multiply(0.25)),
            );
        }
    }
    /// 지금 화면(쪽)에 보이는 글
    #[expect(dead_code, reason = "QR 표시용: 화면 쪽은 아직 연결 안 됨")]
    pub fn page_text(&mut self, ui: &egui::Ui, sty: &Sty) -> String {
        let (n, h) = Self::page_geom(sty);
        let start = (self.s, self.b, self.off);
        let mut end = Some(start);
        for _ in 0..n {
            end = end.and_then(|p| self.page_end(ui, sty, p, h).map(|x| x.0));
        }
        let mut out = String::new();
        let (mut s, mut b) = (start.0, start.1);
        loop {
            let last = end.is_some_and(|e| (e.0, e.1) == (s, b));
            if last && end.is_some_and(|e| e.2 <= 0.5) {
                break;
            }
            if let (Laid::Text(g, _, _), _, top) = self.laid(ui, sty, s, b) {
                let lo = if (s, b) == (start.0, start.1) {
                    start.2 - 0.5
                } else {
                    f32::MIN
                };
                let hi = if last {
                    end.map_or(f32::MAX, |e| e.2 - 0.5)
                } else {
                    f32::MAX
                };
                // 들여쓰기용 투명 글자가 있으면 글자 위치를 하나 밀어 맞춤
                let pad = g
                    .rows
                    .first()
                    .and_then(|r| r.row.glyphs.first())
                    .is_some_and(|gl| gl.chr == INDENT_CH);
                let chars: Vec<char> =
                    match self.doc.sections[s].blocks.as_ref().and_then(|v| v.get(b)) {
                        Some(Block::Text { runs, .. }) => pad
                            .then_some(INDENT_CH)
                            .into_iter()
                            .chain(runs.iter().flat_map(|r| r.text.chars()))
                            .collect(),
                        _ => Vec::new(),
                    };
                let mut at = 0;
                for r in &g.rows {
                    let n = r.row.glyphs.len() + r.ends_with_newline as usize;
                    let y = top + r.rect().top();
                    if y >= lo && y < hi {
                        out.extend(chars.iter().skip(at).take(n).filter(|c| **c != INDENT_CH));
                    }
                    at += n;
                }
                if !out.ends_with('\n') {
                    out.push('\n');
                }
            }
            if last {
                break;
            }
            match self.next(s, b) {
                Some(x) => (s, b) = x,
                None => break,
            }
        }
        out.trim().to_string()
    }
    pub fn fraction(&mut self) -> f32 {
        // 아직 안 읽은 장으로 이동해 둔 중이면, 이동하려던 자리를 보여 줍니다.
        if let Some((ps, Pend::Frac(f))) = self.pending.filter(|p| p.0 == self.s) {
            let w = self.doc.sections[ps].weight.max(1) as f32;
            return ((self.doc.cum[ps] as f32 + w * f) / self.doc.total as f32).clamp(0.0, 1.0);
        }
        let n = self.doc.len(self.s).max(1) as f32;
        let h = self.cache.get(&(self.s, self.b)).map_or(0.0, |x| x.1);
        let within = (self.b as f32
            + if h > 0.0 {
                (self.off / h).clamp(0.0, 1.0)
            } else {
                0.0
            })
            / n;
        let sec = &self.doc.sections[self.s];
        ((self.doc.cum[self.s] as f32 + sec.weight.max(1) as f32 * within) / self.doc.total as f32)
            .clamp(0.0, 1.0)
    }
    pub fn goto_fraction(&mut self, f: f32) {
        let target = (f.clamp(0.0, 1.0) as f64 * self.doc.total as f64) as u64;
        let s = self.doc.cum.iter().rposition(|c| *c <= target).unwrap_or(0);
        let n = self.doc.len(s);
        let w = self.doc.sections[s].weight.max(1) as f64;
        let within = ((target - self.doc.cum[s]) as f64 / w).clamp(0.0, 1.0);
        self.s = s;
        self.b = if n == 0 {
            0
        } else {
            ((within * n as f64) as usize).min(n - 1)
        };
        self.off = 0.0;
        self.restore = None;
        self.pending =
            (self.doc.lazy && !self.doc.loaded(s)).then_some((s, Pend::Frac(within as f32)));
        self.valid();
    }
    /// 장 `s` 안의 비율 `sf`(0~1) 자리로 갑니다. 원본 서식 보기에서 보던 자리로 돌아올 때 씁니다.
    /// 아직 읽지 않은 장이면 일꾼에게 부탁하고, 도착하면 그 비율에 맞춥니다.
    pub fn goto_section_frac(&mut self, s: usize, sf: f32) {
        let s = s.min(self.doc.sections.len().saturating_sub(1));
        let sf = sf.clamp(0.0, 1.0);
        let n = self.doc.len(s);
        self.s = s;
        self.b = if n == 0 {
            0
        } else {
            ((sf * n as f32) as usize).min(n - 1)
        };
        self.off = 0.0;
        self.restore = None;
        self.pending = (self.doc.lazy && !self.doc.loaded(s)).then_some((s, Pend::Frac(sf)));
        self.valid();
    }
    pub fn goto_toc(&mut self, i: usize) {
        let sec = self.doc.toc[i].sec;
        self.doc.load_section(sec);
        self.goto(sec, self.doc.toc[i].blk, 0.0);
        if self.doc.lazy && !self.doc.loaded(sec) {
            self.b = 0;
            self.restore = None;
            self.pending = Some((sec, Pend::Toc(i)));
        }
    }
    /// 화면의 한 점 아래에 있는 링크와 그 글이 있는 장
    /// 고른 글을 (시작, 끝) 순서로
    fn sel_ordered(&self) -> Option<(Mark, Mark)> {
        self.sel
            .map(|(a, z)| if a <= z { (a, z) } else { (z, a) })
            .filter(|(a, z)| a != z)
    }
    /// 이 문단에서 고른 글자 범위 [lo, hi)
    fn sel_range(&self, s: usize, b: usize) -> Option<(usize, usize)> {
        let (a, z) = self.sel_ordered()?;
        if (s, b) < (a.0, a.1) || (s, b) > (z.0, z.1) {
            return None;
        }
        let lo = if (s, b) == (a.0, a.1) { a.2 } else { 0 };
        let hi = if (s, b) == (z.0, z.1) {
            z.2
        } else {
            usize::MAX
        };
        (lo < hi).then_some((lo, hi))
    }
    /// 고른 글자 뒤에 줄마다 바탕을 칠합니다 (글자보다 먼저 그림).
    fn paint_sel(
        painter: &egui::Painter,
        at: Pos2,
        g: &egui::Galley,
        lo: usize,
        hi: usize,
        c: Color32,
    ) {
        let mut idx = 0usize;
        for r in &g.rows {
            let n = r.row.glyphs.len();
            let (a, z) = (lo.max(idx), hi.min(idx + n));
            if a < z {
                let x0 = r.row.glyphs[a - idx].logical_rect().left();
                let x1 = r.row.glyphs[z - 1 - idx].logical_rect().right();
                let rr = r.rect();
                painter.rect_filled(
                    Rect::from_min_max(
                        Pos2::new(at.x + r.pos.x + x0, at.y + rr.top()),
                        Pos2::new(at.x + r.pos.x + x1, at.y + rr.bottom()),
                    ),
                    0.0,
                    c,
                );
            }
            idx += n + r.ends_with_newline as usize;
        }
    }
    /// 화면의 점에 해당하는 글자 자리. 지난 화면에 그린 문단 중 같은 단에서 세로로 가장 가까운 문단을 씁니다.
    /// (이미 조판해 둔 결과에서 찾기만 하므로 다시 조판하지 않습니다.)
    pub fn mark_at(&self, p: Pos2) -> Option<Mark> {
        let mut best: Option<(f32, usize)> = None;
        for (i, h) in self.hits.iter().enumerate() {
            if p.x < h.0.left() || p.x > h.0.right() {
                continue;
            }
            let r = h.4.rect.translate(h.1.to_vec2());
            let d = if p.y < r.top() {
                r.top() - p.y
            } else if p.y > r.bottom() {
                p.y - r.bottom()
            } else {
                0.0
            };
            if best.is_none_or(|b| d < b.0) {
                best = Some((d, i));
            }
        }
        let (_, at, s, b, g) = &self.hits[best?.1];
        // 위·아래로 벗어난 점은 egui가 문단의 처음·끝으로 맞춰 줌
        Some((*s, *b, g.cursor_from_pos(p - *at).index.0))
    }
    /// 고른 글 (문단 사이는 줄 바꿈)
    pub fn sel_text(&mut self, ui: &egui::Ui, sty: &Sty) -> String {
        let Some((a, z)) = self.sel_ordered() else {
            return String::new();
        };
        let mut out = String::new();
        let mut first = true;
        let (mut s, mut b) = (a.0, a.1);
        loop {
            if let (Laid::Text(g, ..), ..) = self.laid(ui, sty, s, b) {
                let lo = if (s, b) == (a.0, a.1) { a.2 } else { 0 };
                let hi = if (s, b) == (z.0, z.1) {
                    z.2
                } else {
                    usize::MAX
                };
                if !first {
                    out.push('\n');
                }
                first = false;
                out.extend(
                    g.text()
                        .chars()
                        .skip(lo)
                        .take(hi.saturating_sub(lo))
                        .filter(|c| *c != INDENT_CH),
                );
            }
            if (s, b) >= (z.0, z.1) {
                break;
            }
            match self.next(s, b) {
                Some(n) => (s, b) = n,
                None => break,
            }
        }
        out
    }
    pub fn link_at(&self, p: Pos2) -> Option<(Arc<str>, usize)> {
        let (_, at, s, b, g) = self.hits.iter().find(|h| {
            h.0.contains(p) && Rect::from_min_size(h.1, h.4.size()).expand(3.0).contains(p)
        })?;
        let local = p - *at;
        let mut idx = 0usize;
        let mut found = None;
        for r in &g.rows {
            let rr = r.rect();
            if local.y >= rr.top() && local.y < rr.bottom() {
                found = r
                    .row
                    .glyphs
                    .iter()
                    .position(|gl| {
                        let lr = gl.logical_rect().translate(r.pos.to_vec2());
                        local.x >= lr.left() - 2.0 && local.x <= lr.right() + 2.0
                    })
                    .map(|k| idx + k);
                break;
            }
            idx += r.row.glyphs.len() + r.ends_with_newline as usize;
        }
        let mut ci = found?;
        if g.rows
            .first()
            .and_then(|r| r.row.glyphs.first())
            .is_some_and(|gl| gl.chr == INDENT_CH)
        {
            ci = ci.checked_sub(1)?;
        }
        let Some(Block::Text { runs, .. }) = self.doc.sections.get(*s)?.blocks.as_ref()?.get(*b)
        else {
            return None;
        };
        let mut n = 0;
        for r in runs {
            let c = r.text.chars().count();
            if ci < n + c {
                return r.link.clone().map(|l| (l, *s));
            }
            n += c;
        }
        None
    }
    /// 점검용: 화면에 보이는 첫 링크 글자의 가운데
    pub fn first_link_pos(&self) -> Option<Pos2> {
        for (clip, at, s, b, g) in &self.hits {
            let Some(Block::Text { runs, .. }) = self
                .doc
                .sections
                .get(*s)
                .and_then(|x| x.blocks.as_ref())
                .and_then(|v| v.get(*b))
            else {
                continue;
            };
            let pad = g
                .rows
                .first()
                .and_then(|r| r.row.glyphs.first())
                .is_some_and(|gl| gl.chr == INDENT_CH);
            let linked: Vec<bool> =
                pad.then_some(false)
                    .into_iter()
                    .chain(runs.iter().flat_map(|r| {
                        std::iter::repeat_n(r.link.is_some(), r.text.chars().count())
                    }))
                    .collect();
            let mut idx = 0;
            for r in &g.rows {
                for (k, gl) in r.row.glyphs.iter().enumerate() {
                    if linked.get(idx + k).copied().unwrap_or(false) {
                        let c = *at
                            + gl.logical_rect()
                                .translate(r.pos.to_vec2())
                                .center()
                                .to_vec2();
                        if clip.contains(c) {
                            return Some(c);
                        }
                    }
                }
                idx += r.row.glyphs.len() + r.ends_with_newline as usize;
            }
        }
        None
    }
    /// 링크를 따라 이동 (지금 자리는 돌아가기 기록에). 책 안에서 찾을 수 없는 곳이면 false.
    pub fn follow(&mut self, href: &str, from_s: usize) -> bool {
        let (file, frag) = match href.split_once('#') {
            Some((f, x)) => (f, Some(crate::flow::percent_decode(x))),
            None => (href, None),
        };
        let t = if file.is_empty() {
            from_s
        } else {
            let path = crate::flow::resolve(&self.doc.sections[from_s].path, file);
            match self.doc.sections.iter().position(|x| x.path == path) {
                Some(i) => i,
                None => return false,
            }
        };
        if self.back.len() >= 50 {
            self.back.remove(0);
        }
        self.back.push((self.s, self.b, self.off));
        self.doc.load_section(t);
        let n = self.doc.len(t);
        let b = frag
            .as_ref()
            .and_then(|f| self.doc.sections[t].ids.get(f).copied())
            .unwrap_or(0);
        (self.s, self.b, self.off) = (t, b.min(n.saturating_sub(1)), 0.0);
        self.restore = None;
        self.pending = None;
        if self.doc.lazy && !self.doc.loaded(t) {
            self.pending = Some((t, Pend::Anchor));
            self.pend_anchor = frag;
        }
        self.flips.clear();
        self.back_flips.clear();
        true
    }
    /// 링크로 이동하기 전 자리로 돌아가기
    pub fn go_back(&mut self) -> bool {
        let Some(p) = self.back.pop() else {
            return false;
        };
        (self.s, self.b, self.off) = p;
        self.restore = None;
        self.pending = None;
        self.flips.clear();
        self.back_flips.clear();
        true
    }
    pub fn goto(&mut self, s: usize, b: usize, f: f32) {
        self.s = s;
        self.b = b;
        self.off = 0.0;
        self.restore = Some(f);
    }
    pub fn chapter(&self) -> &str {
        self.doc
            .toc
            .iter()
            .rev()
            .find(|t| (t.sec, t.blk) <= (self.s, self.b))
            .map_or("", |t| t.label.as_str())
    }
    pub fn pos(&self) -> Pos {
        let h = self.cache.get(&(self.s, self.b)).map_or(0.0, |x| x.1);
        let n = self
            .doc
            .sections
            .get(self.s)
            .and_then(|x| x.blocks.as_ref())
            .map_or(1, |b| b.len().max(1));
        Pos {
            s: self.s,
            b: self.b,
            f: if h > 0.0 { self.off / h } else { 0.0 },
            t: store::now(),
            sf: self.b as f32 / n as f32,
        }
    }
}

// ---------- PDF 보기 ----------
struct Row {
    top: f32,
    h: f32,
    first: usize,
    count: usize,
}
pub struct PdfView {
    pub h: PdfHandle,
    pub sizes: Vec<(f32, f32)>,
    pub toc: Vec<(String, u8, usize)>,
    pub page: usize,
    pub frac: f32,
    pub tex: HashMap<usize, (TextureHandle, u32, bool)>,
    pub pending: HashSet<usize>,
    rows: Vec<Row>,
    /// 쪽마다 놓일 자리 (가로는 화면 가운데 기준, 세로는 문서 기준)
    prect: Vec<Rect>,
    total: f32,
    vh: f32,
    paged: bool,
}
impl PdfView {
    const GAP: f32 = 10.0;
    pub fn new(
        h: PdfHandle,
        sizes: Vec<(f32, f32)>,
        toc: Vec<(String, u8, usize)>,
        page: usize,
        frac: f32,
    ) -> Self {
        Self {
            h,
            sizes,
            toc,
            page,
            frac,
            tex: HashMap::new(),
            pending: HashSet::new(),
            rows: Vec::new(),
            prect: Vec::new(),
            total: 0.0,
            vh: 0.0,
            paged: false,
        }
    }
    /// mode: 0 스크롤(폭 맞춤), 1 한 쪽(높이 맞춤), 2 두 쪽
    pub fn layout(&mut self, avail_w: f32, vh: f32, zoom: f32, mode: u8) {
        self.vh = vh;
        self.paged = mode != 0;
        self.rows.clear();
        self.prect.clear();
        let n = self.sizes.len();
        let g = Self::GAP;
        let mut y = 0.0;
        let mut i = 0;
        while i < n {
            let count = if mode == 2 && i + 1 < n { 2 } else { 1 };
            let (w0, h0) = self.sizes[i];
            if mode == 0 {
                let w = ((avail_w - 24.0).clamp(120.0, 1100.0) * zoom).round();
                let h = (w * h0 / w0).round();
                self.prect.push(Rect::from_min_size(
                    Pos2::new(-w / 2.0, y + g / 2.0),
                    Vec2::new(w, h),
                ));
                self.rows.push(Row {
                    top: y,
                    h: h + g,
                    first: i,
                    count: 1,
                });
                y += h + g;
            } else {
                let (w1, h1) = if count == 2 {
                    self.sizes[i + 1]
                } else {
                    (0.0, 0.0)
                };
                let gutter = if count == 2 { 4.0 } else { 0.0 };
                let k = ((vh - 2.0 * g) / h0.max(h1))
                    .min((avail_w - 24.0 - gutter) / (w0 + w1))
                    .max(0.05)
                    * zoom;
                let row_h = (h0.max(h1) * k + 2.0 * g).max(vh);
                let place = |w: f32, h: f32, x: f32| {
                    Rect::from_min_size(
                        Pos2::new(x.round(), (y + (row_h - h * k) / 2.0).round()),
                        Vec2::new((w * k).round(), (h * k).round()),
                    )
                };
                if count == 2 {
                    self.prect.push(place(w0, h0, -gutter / 2.0 - w0 * k));
                    self.prect.push(place(w1, h1, gutter / 2.0));
                } else {
                    self.prect.push(place(w0, h0, -w0 * k / 2.0));
                }
                self.rows.push(Row {
                    top: y,
                    h: row_h,
                    first: i,
                    count,
                });
                y += row_h;
            }
            i += count;
        }
        self.total = y;
        self.page = self.rows[self.row_of(self.page)].first;
    }
    fn row_of(&self, page: usize) -> usize {
        self.rows
            .partition_point(|r| r.first <= page)
            .saturating_sub(1)
    }
    pub fn scroll(&self) -> f32 {
        let r = &self.rows[self.row_of(self.page)];
        r.top + self.frac * r.h
    }
    fn max_scroll(&self) -> f32 {
        (self.total - self.vh).max(0.0)
    }
    pub fn set_scroll(&mut self, y: f32) {
        let y = y.clamp(0.0, self.max_scroll());
        let i = self.rows.partition_point(|r| r.top <= y).saturating_sub(1);
        let r = &self.rows[i];
        self.page = r.first;
        self.frac = ((y - r.top) / r.h).clamp(0.0, 1.0);
    }
    /// 한 화면 앞(+1)·뒤(-1)로
    pub fn step(&mut self, dir: i32) {
        if self.paged {
            let i =
                (self.row_of(self.page) as i32 + dir).clamp(0, self.rows.len() as i32 - 1) as usize;
            self.page = self.rows[i].first;
            self.frac = 0.0;
        } else {
            self.set_scroll(self.scroll() + dir as f32 * self.vh * 0.92);
        }
    }
    pub fn goto_page(&mut self, page: usize, frac: f32) {
        self.page = self.rows[self.row_of(page.min(self.sizes.len() - 1))].first;
        self.frac = if self.paged {
            0.0
        } else {
            frac.clamp(0.0, 1.0)
        };
    }
    pub fn goto_fraction(&mut self, f: f32) {
        if self.paged {
            let i = (f.clamp(0.0, 1.0) * (self.rows.len() - 1) as f32).round() as usize;
            self.page = self.rows[i].first;
            self.frac = 0.0;
        } else {
            self.set_scroll(f * self.max_scroll());
        }
    }
    pub fn fraction(&self) -> f32 {
        if self.paged {
            return if self.rows.len() > 1 {
                self.row_of(self.page) as f32 / (self.rows.len() - 1) as f32
            } else {
                0.0
            };
        }
        (self.scroll() / self.max_scroll().max(1.0)).clamp(0.0, 1.0)
    }
    pub fn draw(&mut self, ui: &egui::Ui, rect: Rect, invert: bool, fg: Color32, time: f64) {
        let ppp = ui.ctx().pixels_per_point();
        let scroll = self.scroll();
        let painter = ui.painter_at(rect);
        let cx = rect.center().x.round();
        let first_row = self.row_of(self.page);
        let first = self.rows[first_row].first;
        let mut last = first;
        let mut waiting = false;
        let mut want: Vec<(usize, u32)> = Vec::new();
        for row in &self.rows[first_row..] {
            if rect.top() + row.top - scroll > rect.bottom() {
                break;
            }
            for i in row.first..row.first + row.count {
                last = i;
                let pr = self.prect[i];
                let r = Rect::from_min_size(
                    Pos2::new(cx + pr.left(), (rect.top() + pr.top() - scroll).round()),
                    pr.size(),
                );
                let px_w = ((pr.width() * ppp).round() as u32).clamp(64, 4200);
                let fresh = match self.tex.get(&i) {
                    Some((t, w, inv)) => {
                        painter.image(
                            t.id(),
                            r,
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            Color32::WHITE,
                        );
                        *w == px_w && *inv == invert
                    }
                    None => {
                        painter.rect_filled(
                            r,
                            0.0,
                            if invert {
                                Color32::from_gray(24)
                            } else {
                                Color32::WHITE
                            },
                        );
                        // 아직 그려지지 않은 쪽에는 로딩 표시
                        let c = r.intersect(rect).center();
                        spinner(
                            &painter,
                            c,
                            16.0,
                            if invert {
                                Color32::from_gray(150)
                            } else {
                                Color32::from_gray(120)
                            },
                            time,
                        );
                        waiting = true;
                        false
                    }
                };
                if !fresh {
                    want.push((i, px_w));
                }
            }
        }
        let _ = fg;
        // 다음 화면을 미리 그려 둡니다.
        if let Some(row) = self.rows.get(self.row_of(last) + 1) {
            for i in row.first..row.first + row.count {
                let px_w = ((self.prect[i].width() * ppp).round() as u32).clamp(64, 4200);
                if !self
                    .tex
                    .get(&i)
                    .is_some_and(|t| t.1 == px_w && t.2 == invert)
                {
                    want.push((i, px_w));
                }
            }
        }
        *self.h.wanted.lock().unwrap() = (first, last + 2);
        for (i, px_w) in want {
            if self.pending.insert(i) {
                let _ = self.h.tx.send(PdfReq {
                    page: i,
                    px_w,
                    invert,
                });
            }
        }
        self.tex.retain(|p, _| *p + 4 >= first && *p <= last + 4);
        if waiting {
            ui.ctx().request_repaint();
        }
    }
    /// 지금 화면에 보이는 쪽들
    #[expect(dead_code, reason = "QR 표시용: 화면 쪽은 아직 연결 안 됨")]
    pub fn row_pages(&self) -> Vec<usize> {
        let r = &self.rows[self.row_of(self.page)];
        (r.first..r.first + r.count).collect()
    }
    pub fn chapter(&self) -> &str {
        self.toc
            .iter()
            .rev()
            .find(|t| t.2 <= self.page)
            .map_or("", |t| t.0.as_str())
    }
    pub fn page_label(&self) -> String {
        let r = &self.rows[self.row_of(self.page)];
        if r.count == 2 {
            format!("{}–{} / {}쪽", r.first + 1, r.first + 2, self.sizes.len())
        } else {
            format!("{} / {}쪽", r.first + 1, self.sizes.len())
        }
    }
}

#[cfg(test)]
mod bench {
    use super::*;
    use std::time::Instant;
    /// 조판 비용: 서식 없이 vs 책 서식. `$env:EJI_BENCH_EPUB="a.epub;b.epub"; cargo test --release bench_ -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn bench_layout_styled() {
        let Some(list) = std::env::var_os("EJI_BENCH_EPUB") else {
            return;
        };
        let ctx = egui::Context::default();
        let mut defs = egui::FontDefinitions::default();
        let fallback = defs
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        for (name, file) in [
            ("body", "malgun.ttf"),
            ("bold", "malgunbd.ttf"),
            ("alt", "batang.ttc"),
        ] {
            if let Ok(b) = std::fs::read(format!("C:\\Windows\\Fonts\\{file}")) {
                defs.font_data
                    .insert(name.into(), Arc::new(egui::FontData::from_owned(b)));
            }
            let mut l = fallback.clone();
            l.insert(0, name.into());
            defs.families.insert(FontFamily::Name(name.into()), l);
        }
        ctx.set_fonts(defs);
        // 그리는 쪽(렌더러)이 없으므로 글꼴·그림 텍스처 변경분은 버립니다. 그냥 버리면 디버그 빌드에서 epaint가 멈춥니다.
        ctx.run_ui(Default::default(), |_| {})
            .textures_delta
            .clear();
        for path in std::env::split_paths(&list) {
            let doc = FlowDoc::from_epub(&path).unwrap();
            let mut v = FlowView::new(doc, None);
            let n = v.doc.sections.len();
            let t = Instant::now();
            for s in 0..n {
                v.doc.load_section(s);
            }
            let load_ms = t.elapsed().as_secs_f64() * 1000.0;
            let nb: usize = (0..n).map(|s| v.doc.len(s)).sum();
            // 그림은 양쪽 공통이라 미리 풀어 둠
            let mut res = [Vec::new(), Vec::new()];
            for round in 0..3 {
                for (k, styled) in [false, true].into_iter().enumerate() {
                    v.cache.clear();
                    let mut out = ctx.run_ui(Default::default(), |ui| {
                        let sty = Sty {
                            col_w: 640.0,
                            ncols: 1,
                            gap: 57.0,
                            col_h: 820.0,
                            vh: 900.0,
                            font: 19.0,
                            lh: 1.7,
                            fg: Color32::from_gray(28),
                            muted: Color32::from_gray(125),
                            dark: false,
                            styled,
                            paged: false,
                            body: FontFamily::Name("body".into()),
                            bold: FontFamily::Name("bold".into()),
                            alt: FontFamily::Name("alt".into()),
                            key: 1,
                            serif: false,
                            link: Color32::BLUE,
                        };
                        let t = Instant::now();
                        let mut h = 0.0;
                        for s in 0..n {
                            for b in 0..v.doc.len(s) {
                                h += v.laid(ui, &sty, s, b).1;
                            }
                        }
                        if round > 0 {
                            res[k].push((t.elapsed().as_secs_f64() * 1000.0, h));
                        }
                    });
                    out.textures_delta.clear();
                }
            }
            let best = |r: &Vec<(f64, f32)>| r.iter().map(|x| x.0).fold(f64::MAX, f64::min);
            eprintln!(
                "[조판] {} · 장 {n}개 · 문단 {nb}개 · 장 읽기+해석 {:.0} ms | 서식 없이 {:.0} ms (높이 {:.0}px) | 책 서식 {:.0} ms (높이 {:.0}px)",
                path.file_name().unwrap().to_string_lossy(),
                load_ms,
                best(&res[0]),
                res[0][0].1,
                best(&res[1]),
                res[1][0].1
            );
        }
    }
}
