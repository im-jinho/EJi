//! 글 문서(TXT, EPUB)를 문단 목록으로 바꾸는 부분. 브라우저 엔진 없이 직접 조판하며,
//! EPUB의 서식은 css.rs가 해석한 주요 속성만 문단에 실어 둡니다(보기 쪽에서 적용 여부를 고름).
use crate::css::{self, Decl, Elem, Len, Rule, Size};
use std::collections::HashMap;
use std::io::Read;
use std::path::Path;
use std::sync::Arc;

/// 파일을 통째로 읽지 않고, 압축 목록과 지금 필요한 장·그림만 그때그때 읽습니다.
type Zip = ZipArchive<crate::store::BookReader>;
use zip::ZipArchive;

#[derive(Clone)]
pub struct Run {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    /// 본문 글자 크기의 배수 (원본 서식)
    pub size: f32,
    pub color: Option<[u8; 3]>,
    /// 밑줄(1)·취소선(2) 비트
    pub deco: u8,
    /// 위 첨자 1, 아래 첨자 -1
    pub va: i8,
    pub mono: bool,
    /// 자간 (글자 크기의 배수)
    pub ls: f32,
    pub bg: Option<[u8; 3]>,
    /// 글꼴: 해석 중에는 책이 지정한 종류(0 없음, 1 명조, 2 고딕),
    /// 장을 다 읽은 뒤에는 0 = 본문과 같은 글꼴, 1 = 본문과 다른 글꼴(명조↔고딕),
    /// 본문에 지정이 없는 장에서는 2 = 명조 지정, 3 = 고딕 지정 (사용자 글꼴과 비교해 고름)
    pub fam: u8,
    /// 문서 안 링크 (href). 누르면 그 자리로 이동
    pub link: Option<Arc<str>>,
}
impl Run {
    pub fn plain(text: String) -> Self {
        Run {
            text,
            bold: false,
            italic: false,
            size: 1.0,
            color: None,
            deco: 0,
            va: 0,
            mono: false,
            ls: 0.0,
            bg: None,
            fam: 0,
            link: None,
        }
    }
    /// 글자 모양이 같은지 (같으면 한 덩어리로 이어 붙임)
    fn same_look(&self, o: &Run) -> bool {
        self.bold == o.bold
            && self.italic == o.italic
            && self.size == o.size
            && self.color == o.color
            && self.deco == o.deco
            && self.va == o.va
            && self.mono == o.mono
            && self.ls == o.ls
            && self.bg == o.bg
            && self.fam == o.fam
            && self.link == o.link
    }
}
/// 문단 서식 (책 서식 보기에서 씀). 길이는 글자 크기의 배수.
#[derive(Clone, Copy, Default)]
pub struct BStyle {
    /// 0 왼쪽, 1 가운데, 2 오른쪽, 3 양쪽
    pub align: u8,
    pub indent: f32,
    pub ml: f32,
    pub mr: f32,
    pub mt: f32,
    pub mb: f32,
    /// 이 문단 앞에서 쪽을 나눔 (page-break-before)
    pub brk: bool,
    /// 줄 간격 배율 (본문 줄 간격 대비, 0이면 1). 해석 중에는 자기 글자 크기 대비 줄 간격.
    pub lh: f32,
    /// 바탕색·테두리가 있는 상자 안의 문단: 상자 모양과 좌우 위치(글자 크기 배수)
    pub bx: Option<BoxSt>,
    pub bx_ml: f32,
    pub bx_mr: f32,
    /// 상자의 첫 문단·끝 문단 (위아래 여백을 칠하지 않음)
    pub bx_first: bool,
    pub bx_last: bool,
}
/// 바탕색·테두리 상자
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BoxSt {
    pub bg: Option<[u8; 3]>,
    /// 테두리 굵기(px): 위·오른쪽·아래·왼쪽
    pub bd: [f32; 4],
    pub bdc: [Option<[u8; 3]>; 4],
    /// 장 안에서 상자마다 다른 번호
    pub id: u32,
}
impl BoxSt {
    /// 왼쪽·오른쪽으로 글을 안쪽으로 들일지, 위·아래 안쪽 여백을 둘지
    pub fn inset(&self) -> [bool; 4] {
        let bg = self.bg.is_some();
        [
            bg || self.bd[0] > 0.0,
            bg || self.bd[1] > 0.0,
            bg || self.bd[2] > 0.0,
            bg || self.bd[3] > 0.0,
        ]
    }
}
/// 그림 크기 지정 (책 서식 보기에서 씀)
#[derive(Clone, Copy, Debug)]
pub struct ImgSz {
    pub w: Option<Len>,
    pub maxw: Option<Len>,
    pub h: Option<Len>,
    /// 그림을 담은 상자의 너비 (단 너비 대비)
    pub wf: f32,
    /// 오른쪽에 붙임 (text-align: right, float: right)
    pub right: bool,
}
impl Default for ImgSz {
    fn default() -> Self {
        ImgSz {
            w: None,
            maxw: None,
            h: None,
            wf: 1.0,
            right: false,
        }
    }
}
#[derive(Clone)]
pub enum Block {
    /// level 0 = 본문, 1~6 = 제목
    Text {
        runs: Vec<Run>,
        level: u8,
        st: BStyle,
    },
    /// 압축 파일 안의 그림 경로와 크기 지정
    Image(String, ImgSz),
    /// 빈 줄 (글자 크기의 배수)
    Gap(f32),
    Rule,
}
pub struct Section {
    pub blocks: Option<Vec<Block>>,
    pub ids: HashMap<String, usize>,
    pub weight: u64,
    pub path: String,
}
pub struct TocItem {
    pub label: String,
    pub depth: u8,
    pub sec: usize,
    pub frag: Option<String>,
    pub blk: usize,
}
pub struct FlowDoc {
    pub title: String,
    pub sections: Vec<Section>,
    pub toc: Vec<TocItem>,
    /// 문단 사이 간격 (글자 크기의 배수)
    pub para_gap: f32,
    pub cum: Vec<u64>,
    pub total: u64,
    /// 표지 그림 경로 (EPUB)
    #[expect(
        dead_code,
        reason = "표지 그림: 서재 썸네일용으로 읽어 두지만 아직 쓰는 곳 없음"
    )]
    pub cover: Option<String>,
    zip: Option<Zip>,
    sheets: HashMap<String, Arc<Vec<Rule>>>,
    /// 미리 풀어 둔 그림 (화면 스레드가 드라이브를 기다리지 않게)
    pub pre: HashMap<String, Option<image::RgbaImage>>,
    /// 화면 스레드 쪽 문서: 파일을 직접 읽지 않고, 필요한 장을 `want`에 적어 두면 뒤의 일꾼이 읽어 옵니다.
    /// (네트워크 드라이브에서 화면이 멈추지 않게)
    pub lazy: bool,
    /// 읽어 와야 할 장 번호 (화면 쪽이 꺼내 일꾼에게 넘김)
    pub want: Vec<usize>,
    /// 책 서식(CSS로 정한 정렬·여백·상자 등)을 따르는 문서: EPUB과 MD
    pub rich: bool,
    /// 그림을 zip이 아니라 디스크의 파일(문서 옆 폴더)에서 읽음: MD
    local: bool,
}

/// 뒤에서 미리 준비한 장 하나
pub struct Prepared {
    pub s: usize,
    pub blocks: Vec<Block>,
    pub ids: HashMap<String, usize>,
    pub images: Vec<(String, Option<image::RgbaImage>)>,
}

impl FlowDoc {
    fn finish(mut self) -> Self {
        let mut acc = 0;
        self.cum = self
            .sections
            .iter()
            .map(|s| {
                let c = acc;
                acc += s.weight.max(1);
                c
            })
            .collect();
        self.total = acc.max(1);
        self
    }

    // ---------- TXT ----------
    pub fn from_txt(bytes: &[u8]) -> Self {
        let text = decode_text(bytes);
        let mut blocks = Vec::new();
        let mut toc = Vec::new();
        for line in text.split('\n') {
            let line = line.trim_end_matches('\r');
            if line.trim().is_empty() {
                // 빈 줄이 여러 개 이어져도 한 번만
                if !matches!(blocks.last(), Some(Block::Gap(_)) | None) {
                    blocks.push(Block::Gap(0.9));
                }
                continue;
            }
            if is_heading(line) {
                toc.push(TocItem {
                    label: line.trim().to_string(),
                    depth: 0,
                    sec: 0,
                    frag: None,
                    blk: blocks.len(),
                });
            }
            blocks.push(Block::Text {
                runs: vec![Run::plain(line.replace('\t', "    "))],
                level: 0,
                st: BStyle::default(),
            });
        }
        Self {
            title: String::new(),
            sections: vec![Section {
                blocks: Some(blocks),
                ids: HashMap::new(),
                weight: bytes.len() as u64,
                path: String::new(),
            }],
            toc,
            para_gap: 0.0,
            cum: vec![],
            total: 0,
            cover: None,
            zip: None,
            sheets: HashMap::new(),
            pre: HashMap::new(),
            lazy: false,
            want: Vec::new(),
            rich: false,
            local: false,
        }
        .finish()
    }

    // ---------- Markdown ----------
    /// MD를 HTML로 바꿔 EPUB 장처럼 조판합니다. `path`는 그림의 상대 경로를 풀 기준(문서 파일 자리)입니다.
    /// 문서 안의 그림은 여기(여는 스레드)에서 미리 풀어 둡니다.
    pub fn from_markdown(bytes: &[u8], path: &Path) -> Self {
        let html = crate::md::to_html(&decode_text(bytes));
        let rules = css::parse(crate::md::CSS);
        // 그림 경로가 문서 기준 절대 경로가 되도록 문서 경로를 기준으로 (구분자는 /)
        let base = path.to_string_lossy().replace('\\', "/");
        let (blocks, ids) = html_to_blocks(&html, &base, &rules);
        // 목차: 제목 1~3단계
        let toc = blocks
            .iter()
            .enumerate()
            .filter_map(|(i, b)| match b {
                Block::Text { runs, level, .. } if (1..=3).contains(level) => Some(TocItem {
                    label: runs
                        .iter()
                        .map(|r| r.text.as_str())
                        .collect::<String>()
                        .trim()
                        .to_string(),
                    depth: level - 1,
                    sec: 0,
                    frag: None,
                    blk: i,
                }),
                _ => None,
            })
            .filter(|t| !t.label.is_empty())
            .collect();
        let mut doc = Self {
            title: String::new(),
            sections: vec![Section {
                blocks: Some(blocks),
                ids,
                weight: bytes.len() as u64,
                path: String::new(),
            }],
            toc,
            para_gap: 0.75,
            cum: vec![],
            total: 0,
            cover: None,
            zip: None,
            sheets: HashMap::new(),
            pre: HashMap::new(),
            lazy: false,
            want: Vec::new(),
            rich: true,
            local: true,
        }
        .finish();
        doc.prepare(0);
        doc
    }

    // ---------- EPUB ----------
    pub fn from_epub(path: &Path) -> Result<Self, String> {
        let file =
            crate::store::open_book(path).map_err(|e| format!("파일을 읽을 수 없습니다: {e}"))?;
        let mut zip =
            ZipArchive::new(file).map_err(|e| format!("EPUB 압축을 읽을 수 없습니다: {e}"))?;
        let container = read_str(&mut zip, "META-INF/container.xml")
            .ok_or("EPUB 구조 파일(container.xml)이 없습니다")?;
        let opf_path = tokenize(&container)
            .iter()
            .find_map(|t| match t {
                Tok::Open { name, attrs, .. } if local(name) == "rootfile" => {
                    attr(attrs, "full-path")
                }
                _ => None,
            })
            .ok_or("EPUB 목록 파일 위치를 찾지 못했습니다")?;
        let opf = read_str(&mut zip, &opf_path).ok_or("EPUB 목록 파일(opf)을 읽을 수 없습니다")?;
        if zip.index_for_name("META-INF/encryption.xml").is_some()
            && zip.index_for_name("META-INF/rights.xml").is_some()
        {
            return Err("DRM이 걸린 책은 열 수 없습니다".into());
        }

        let mut items: HashMap<String, (String, String, String)> = HashMap::new(); // id → (경로, 종류, 속성)
        let mut spine: Vec<String> = Vec::new();
        let mut title = String::new();
        let mut ncx_id = None;
        let mut cover_id = None;
        let toks = tokenize(&opf);
        let mut i = 0;
        while i < toks.len() {
            if let Tok::Open { name, attrs, .. } = &toks[i] {
                match local(name).as_str() {
                    "item" => {
                        if let (Some(id), Some(href)) = (attr(attrs, "id"), attr(attrs, "href")) {
                            items.insert(
                                id,
                                (
                                    resolve(&opf_path, &href),
                                    attr(attrs, "media-type").unwrap_or_default(),
                                    attr(attrs, "properties").unwrap_or_default(),
                                ),
                            );
                        }
                    }
                    "itemref" => {
                        if let Some(id) = attr(attrs, "idref") {
                            spine.push(id);
                        }
                    }
                    "spine" => ncx_id = attr(attrs, "toc"),
                    "meta" if attr(attrs, "name").as_deref() == Some("cover") => {
                        cover_id = attr(attrs, "content")
                    }
                    "title" if title.is_empty() => {
                        if let Some(Tok::Text(t)) = toks.get(i + 1) {
                            title = decode_entities(t).trim().to_string();
                        }
                    }
                    _ => {}
                }
            }
            i += 1;
        }

        let mut sections = Vec::new();
        let mut by_path: HashMap<String, usize> = HashMap::new();
        // 장 크기는 zip 끝의 목록에서 바로 읽습니다. (장마다 파일 머리를 읽으면 네트워크 드라이브에서 장 수만큼 왕복)
        let meta = zip.metadata();
        for id in &spine {
            let Some((path, _, _)) = items.get(id) else {
                continue;
            };
            let Some(idx) = zip.index_for_name(path) else {
                continue;
            };
            let weight = meta.entry(idx).map(|e| e.size()).unwrap_or(1);
            by_path.insert(path.clone(), sections.len());
            sections.push(Section {
                blocks: None,
                ids: HashMap::new(),
                weight,
                path: path.clone(),
            });
        }
        if sections.is_empty() {
            return Err("이 EPUB에는 읽을 본문이 없습니다".into());
        }

        // 목차: EPUB3 nav 문서, 없으면 EPUB2 ncx
        let mut toc = Vec::new();
        let nav = items
            .values()
            .find(|(_, _, props)| props.split_whitespace().any(|p| p == "nav"))
            .map(|x| x.0.clone());
        let ncx = ncx_id
            .and_then(|id| items.get(&id).map(|x| x.0.clone()))
            .or_else(|| {
                items
                    .values()
                    .find(|x| x.1 == "application/x-dtbncx+xml")
                    .map(|x| x.0.clone())
            });
        let push = |toc: &mut Vec<TocItem>, label: String, href: String, depth: u8, base: &str| {
            let (file, frag) = match href.split_once('#') {
                Some((f, g)) => (f.to_string(), Some(g.to_string())),
                None => (href.clone(), None),
            };
            let path = if file.is_empty() {
                base.to_string()
            } else {
                resolve(base, &file)
            };
            if let (Some(&sec), false) = (by_path.get(&path), label.trim().is_empty()) {
                toc.push(TocItem {
                    label: label.split_whitespace().collect::<Vec<_>>().join(" "),
                    depth,
                    sec,
                    frag,
                    blk: 0,
                });
            }
        };
        if let Some(nav_path) = nav.as_ref().filter(|p| zip.index_for_name(p).is_some()) {
            let doc = read_str(&mut zip, nav_path).unwrap_or_default();
            let (mut in_toc, mut depth, mut href, mut label) =
                (false, 0i32, None::<String>, String::new());
            for t in tokenize(&doc) {
                match t {
                    Tok::Open { name, attrs, .. } => match local(name).as_str() {
                        "nav" => {
                            in_toc = attr(attrs, "type")
                                .is_some_and(|v| v.split_whitespace().any(|x| x == "toc"))
                        }
                        "ol" if in_toc => depth += 1,
                        "a" if in_toc => {
                            href = attr(attrs, "href");
                            label.clear();
                        }
                        _ => {}
                    },
                    Tok::Close(name) => match local(name).as_str() {
                        "nav" => in_toc = false,
                        "ol" if in_toc => depth -= 1,
                        "a" => {
                            if let Some(h) = href.take() {
                                push(
                                    &mut toc,
                                    std::mem::take(&mut label),
                                    h,
                                    (depth - 1).clamp(0, 6) as u8,
                                    nav_path,
                                );
                            }
                        }
                        _ => {}
                    },
                    Tok::Text(t) if href.is_some() => label.push_str(&decode_entities(t)),
                    _ => {}
                }
            }
        }
        if toc.is_empty() {
            if let Some(ncx_path) = ncx.filter(|p| zip.index_for_name(p).is_some()) {
                let doc = read_str(&mut zip, &ncx_path).unwrap_or_default();
                let (mut depth, mut label, mut in_text) = (0i32, String::new(), false);
                for t in tokenize(&doc) {
                    match t {
                        Tok::Open { name, attrs, .. } => match local(name).as_str() {
                            "navpoint" => {
                                depth += 1;
                                label.clear();
                            }
                            "text" => {
                                in_text = true;
                                label.clear();
                            }
                            "content" if depth > 0 => {
                                if let Some(src) = attr(attrs, "src") {
                                    push(
                                        &mut toc,
                                        label.clone(),
                                        src,
                                        (depth - 1).clamp(0, 6) as u8,
                                        &ncx_path,
                                    );
                                }
                            }
                            _ => {}
                        },
                        Tok::Close(name) => match local(name).as_str() {
                            "navpoint" => depth -= 1,
                            "text" => in_text = false,
                            _ => {}
                        },
                        Tok::Text(t) if in_text => label.push_str(&decode_entities(t)),
                        _ => {}
                    }
                }
            }
        }
        let cover = items
            .values()
            .find(|v| v.2.split_whitespace().any(|p| p == "cover-image"))
            .or_else(|| cover_id.as_ref().and_then(|id| items.get(id)))
            .filter(|v| v.1.starts_with("image/"))
            .map(|v| v.0.clone());
        Ok(Self {
            title,
            sections,
            toc,
            para_gap: 0.75,
            cum: vec![],
            total: 0,
            cover,
            zip: Some(zip),
            sheets: HashMap::new(),
            pre: HashMap::new(),
            lazy: false,
            want: Vec::new(),
            rich: true,
            local: false,
        }
        .finish())
    }

    /// 구획(EPUB의 장 파일)을 처음 필요할 때 문단으로 바꿉니다.
    pub fn load_section(&mut self, s: usize) {
        if s >= self.sections.len() || self.sections[s].blocks.is_some() {
            return;
        }
        if self.lazy {
            // 화면 쪽은 읽지 않고 부탁만 해 둡니다.
            if !self.want.contains(&s) {
                self.want.push(s);
            }
            return;
        }
        let path = self.sections[s].path.clone();
        let html = self
            .zip
            .as_mut()
            .and_then(|z| read_str(z, &path))
            .unwrap_or_default();
        // 이 장이 쓰는 스타일시트(연결된 파일과 <style>)를 모읍니다. 파일은 한 번만 읽습니다.
        let mut rules: Vec<Rule> = Vec::new();
        let toks = tokenize(&html);
        for (i, t) in toks.iter().enumerate() {
            let Tok::Open { name, attrs, .. } = t else {
                continue;
            };
            match local(name).as_str() {
                "link"
                    if attr(attrs, "rel")
                        .is_some_and(|r| r.to_lowercase().contains("stylesheet")) =>
                {
                    let Some(href) = attr(attrs, "href") else {
                        continue;
                    };
                    let css_path = resolve(&path, &href);
                    if !self.sheets.contains_key(&css_path) {
                        let text = self
                            .zip
                            .as_mut()
                            .and_then(|z| read_str(z, &css_path))
                            .unwrap_or_default();
                        self.sheets
                            .insert(css_path.clone(), Arc::new(css::parse(&text)));
                    }
                    rules.extend(self.sheets[&css_path].iter().cloned());
                }
                "style" => {
                    if let Some(Tok::Text(t)) = toks.get(i + 1) {
                        rules.extend(css::parse(t));
                    }
                }
                "body" => break,
                _ => {}
            }
        }
        drop(toks);
        let (blocks, ids) = html_to_blocks(&html, &path, &rules);
        self.set_section(s, blocks, ids);
    }
    fn set_section(&mut self, s: usize, blocks: Vec<Block>, ids: HashMap<String, usize>) {
        self.sections[s].blocks = Some(blocks);
        self.sections[s].ids = ids;
        for t in self.toc.iter_mut().filter(|t| t.sec == s) {
            if let Some(b) = t.frag.as_ref().and_then(|f| self.sections[s].ids.get(f)) {
                t.blk = *b;
            }
        }
    }
    pub fn len(&mut self, s: usize) -> usize {
        self.load_section(s);
        match self.sections.get(s) {
            Some(x) => match &x.blocks {
                Some(b) => b.len(),
                // 아직 안 읽은 장은 "읽는 중" 자리 하나로 칩니다.
                None if self.lazy => 1,
                None => 0,
            },
            None => 0,
        }
    }
    /// 이 장을 이미 읽었는지
    pub fn loaded(&self, s: usize) -> bool {
        self.sections.get(s).is_some_and(|x| x.blocks.is_some())
    }
    /// 그림을 읽어 화면에 올릴 수 있게 풉니다 (너무 크면 줄임).
    pub fn decode_image(&mut self, path: &str) -> Option<image::RgbaImage> {
        let bytes = self.image_bytes(path)?;
        let img = image::load_from_memory(&bytes).ok()?;
        let img = if img.width().max(img.height()) > 2400 {
            img.thumbnail(2400, 2400)
        } else {
            img
        };
        Some(img.to_rgba8())
    }
    /// 장 하나와 그 장의 그림을 미리 준비합니다.
    pub fn prepare(&mut self, s: usize) {
        self.load_section(s);
        let paths: Vec<String> = self
            .sections
            .get(s)
            .and_then(|x| x.blocks.as_ref())
            .map(|v| {
                v.iter()
                    .filter_map(|b| match b {
                        Block::Image(p, _) => Some(p.clone()),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        for p in paths {
            if !self.pre.contains_key(&p) {
                let img = self.decode_image(&p);
                self.pre.insert(p, img);
            }
        }
    }
    /// 뒤에서 준비한 장을 넘겨줄 수 있게 꺼냅니다.
    pub fn export(&mut self, s: usize) -> Option<Prepared> {
        if s >= self.sections.len() {
            return None;
        }
        self.prepare(s);
        let blocks = self.sections[s].blocks.clone()?;
        let images = blocks
            .iter()
            .filter_map(|b| match b {
                Block::Image(p, _) => self.pre.remove(p).map(|i| (p.clone(), i)),
                _ => None,
            })
            .collect();
        Some(Prepared {
            s,
            blocks,
            ids: self.sections[s].ids.clone(),
            images,
        })
    }
    /// 뒤에서 준비한 장을 받아 둡니다. 이미 읽은 장이면 그림만.
    pub fn accept(&mut self, p: Prepared) {
        if p.s < self.sections.len() && self.sections[p.s].blocks.is_none() {
            self.set_section(p.s, p.blocks, p.ids);
        }
        self.want.retain(|s| *s != p.s);
        for (k, v) in p.images {
            self.pre.entry(k).or_insert(v);
        }
    }
    pub fn image_bytes(&mut self, path: &str) -> Option<Vec<u8>> {
        if self.lazy {
            return None; // 화면 쪽은 파일을 읽지 않음 (그림은 장과 함께 일꾼이 풀어 보냄)
        }
        if std::env::var_os("EJI_IO_TRACE").is_some() {
            eprintln!("img {path}");
        }
        if self.local {
            return std::fs::read(path).ok();
        }
        let z = self.zip.as_mut()?;
        let mut f = z.by_name(path).ok()?;
        let mut v = Vec::with_capacity(f.size() as usize);
        f.read_to_end(&mut v).ok()?;
        Some(v)
    }
}

fn read_str(zip: &mut Zip, name: &str) -> Option<String> {
    let mut f = zip.by_name(name).ok()?;
    let mut v = Vec::with_capacity(f.size() as usize);
    f.read_to_end(&mut v).ok()?;
    Some(decode_text(&v))
}

/// BOM → UTF-8 검증 → 실패하면 한글 완성형(CP949)
pub fn decode_text(bytes: &[u8]) -> String {
    if let Some((enc, bom)) = encoding_rs::Encoding::for_bom(bytes) {
        return enc
            .decode_without_bom_handling(&bytes[bom..])
            .0
            .into_owned();
    }
    match encoding_rs::UTF_8.decode_without_bom_handling_and_without_replacement(bytes) {
        Some(s) => s.into_owned(),
        None => encoding_rs::EUC_KR
            .decode_without_bom_handling(bytes)
            .0
            .into_owned(),
    }
}

/// "제1장", "3화", "Chapter 2", "프롤로그" 같은 줄인지
fn is_heading(line: &str) -> bool {
    let t = line.trim();
    if t.is_empty() || t.chars().count() > 50 {
        return false;
    }
    let low = t.to_lowercase();
    if ["프롤로그", "에필로그", "prologue", "epilogue"]
        .iter()
        .any(|k| low.starts_with(k))
    {
        return true;
    }
    let digits_then = |s: &str, marks: &str| {
        let s = s.trim_start();
        let n = s.chars().take_while(|c| c.is_ascii_digit()).count();
        n > 0
            && n <= 5
            && s[n..]
                .trim_start()
                .chars()
                .next()
                .is_some_and(|c| marks.contains(c))
    };
    if let Some(rest) = t.strip_prefix('제') {
        return digits_then(rest, "장화부편권회절");
    }
    if let Some(rest) = low.strip_prefix("chapter") {
        return rest
            .trim_start()
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_digit());
    }
    // "12화", "3장 제목" — 숫자 뒤에 바로 화/장이 오고 그다음이 끝이거나 구분 문자일 때만
    let n = t.chars().take_while(|c| c.is_ascii_digit()).count();
    if n > 0 && n <= 5 {
        let mut rest = t[n..].chars();
        if matches!(rest.next(), Some('화' | '장')) {
            return matches!(rest.next(), None | Some(' ' | '.' | ':' | '-' | '　'));
        }
    }
    false
}

// ---------- 아주 작은 XML/HTML 토크나이저 ----------
pub enum Tok<'a> {
    Open {
        name: &'a str,
        attrs: &'a str,
        selfclose: bool,
    },
    Close(&'a str),
    Text(&'a str),
}

pub fn tokenize(s: &str) -> Vec<Tok<'_>> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let Some(lt) = s[i..].find('<').map(|p| p + i) else {
            out.push(Tok::Text(&s[i..]));
            break;
        };
        if lt > i {
            out.push(Tok::Text(&s[i..lt]));
        }
        let rest = &s[lt..];
        if rest.starts_with("<!--") {
            i = rest.find("-->").map_or(b.len(), |p| lt + p + 3);
        } else if rest.starts_with("<![CDATA[") {
            let end = rest.find("]]>").map_or(b.len(), |p| lt + p);
            out.push(Tok::Text(&s[(lt + 9).min(end)..end]));
            i = (end + 3).min(b.len());
        } else if rest.starts_with("<!") || rest.starts_with("<?") {
            i = rest.find('>').map_or(b.len(), |p| lt + p + 1);
        } else {
            // 따옴표 안의 '>'는 건너뜀
            let mut j = lt + 1;
            let mut quote = 0u8;
            while j < b.len() {
                let c = b[j];
                if quote != 0 {
                    if c == quote {
                        quote = 0;
                    }
                } else if c == b'"' || c == b'\'' {
                    quote = c;
                } else if c == b'>' {
                    break;
                }
                j += 1;
            }
            let inner = &s[lt + 1..j.min(b.len())];
            i = (j + 1).min(b.len());
            if let Some(name) = inner.strip_prefix('/') {
                out.push(Tok::Close(name.trim()));
            } else if !inner.is_empty() {
                let selfclose = inner.ends_with('/');
                let inner = inner.trim_end_matches('/');
                let cut = inner
                    .find(|c: char| c.is_whitespace())
                    .unwrap_or(inner.len());
                out.push(Tok::Open {
                    name: &inner[..cut],
                    attrs: &inner[cut..],
                    selfclose,
                });
            }
        }
    }
    out
}

/// 네임스페이스 접두사를 뗀 소문자 이름 ("dc:title" → "title")
pub fn local(name: &str) -> String {
    name.rsplit(':').next().unwrap_or(name).to_ascii_lowercase()
}

/// 속성값 찾기. 접두사가 붙은 이름("xlink:href", "epub:type")도 뒷부분으로 찾습니다.
pub fn attr(attrs: &str, want: &str) -> Option<String> {
    let b = attrs.as_bytes();
    let mut i = 0;
    while i < b.len() {
        while i < b.len() && (b[i].is_ascii_whitespace() || b[i] == b'/') {
            i += 1;
        }
        let start = i;
        while i < b.len() && b[i] != b'=' && !b[i].is_ascii_whitespace() {
            i += 1;
        }
        let name = &attrs[start..i];
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= b.len() || b[i] != b'=' {
            if name.is_empty() {
                i += 1;
            }
            continue;
        }
        i += 1;
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= b.len() {
            break;
        }
        let value = if b[i] == b'"' || b[i] == b'\'' {
            let q = b[i];
            i += 1;
            let vs = i;
            while i < b.len() && b[i] != q {
                i += 1;
            }
            let v = &attrs[vs..i];
            i += 1;
            v
        } else {
            let vs = i;
            while i < b.len() && !b[i].is_ascii_whitespace() {
                i += 1;
            }
            &attrs[vs..i]
        };
        if local(name) == want {
            return Some(decode_entities(value));
        }
    }
    None
}

pub fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(p) = rest.find('&') {
        out.push_str(&rest[..p]);
        rest = &rest[p..];
        let end = rest[1..]
            .find(|c: char| c == ';' || c == '&' || c.is_whitespace())
            .map(|e| e + 1);
        match end {
            Some(e) if rest.as_bytes()[e] == b';' => {
                let name = &rest[1..e];
                let ch = match name {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    "nbsp" => Some('\u{a0}'),
                    "mdash" => Some('—'),
                    "ndash" => Some('–'),
                    "hellip" => Some('…'),
                    "lsquo" => Some('‘'),
                    "rsquo" => Some('’'),
                    "ldquo" => Some('“'),
                    "rdquo" => Some('”'),
                    "middot" => Some('·'),
                    "copy" => Some('©'),
                    "times" => Some('×'),
                    "bull" => Some('•'),
                    "laquo" => Some('«'),
                    "raquo" => Some('»'),
                    "emsp" | "ensp" | "thinsp" => Some(' '),
                    _ => name
                        .strip_prefix('#')
                        .and_then(|n| match n.strip_prefix(['x', 'X']) {
                            Some(h) => u32::from_str_radix(h, 16).ok(),
                            None => n.parse().ok(),
                        })
                        .and_then(char::from_u32),
                };
                match ch {
                    Some(c) => {
                        out.push(c);
                        rest = &rest[e + 1..];
                    }
                    None => {
                        out.push('&');
                        rest = &rest[1..];
                    }
                }
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 3 <= b.len() {
            let hex = std::str::from_utf8(&b[i + 1..i + 3])
                .ok()
                .and_then(|h| u8::from_str_radix(h, 16).ok());
            if let Some(v) = hex {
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

/// `base` 파일이 있는 폴더를 기준으로 상대 경로를 압축 파일 안의 경로로 바꿉니다.
pub fn resolve(base: &str, href: &str) -> String {
    let href = percent_decode(href.split('#').next().unwrap_or(""));
    let mut parts: Vec<&str> = if href.starts_with('/') {
        Vec::new()
    } else {
        base.split('/')
            .collect::<Vec<_>>()
            .split_last()
            .map(|x| x.1.to_vec())
            .unwrap_or_default()
    };
    for seg in href.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    parts.join("/")
}

const BLOCK_TAGS: &[&str] = &[
    "p",
    "div",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "li",
    "ul",
    "ol",
    "blockquote",
    "section",
    "article",
    "aside",
    "header",
    "footer",
    "nav",
    "tr",
    "table",
    "dt",
    "dd",
    "dl",
    "pre",
    "figure",
    "figcaption",
    "body",
    "hr",
    "img",
    "image",
    "svg",
    "address",
    "center",
];
const SKIP_TAGS: &[&str] = &["head", "style", "script", "rt", "rp", "title"];

const VOID_TAGS: &[&str] = &[
    "br", "hr", "img", "image", "meta", "link", "input", "col", "wbr", "source", "area", "base",
    "embed", "param", "track",
];

/// 열려 있는 요소 하나. 글자 관련 속성은 부모에게서 물려받습니다.
#[derive(Clone)]
struct Fr {
    el: Elem,
    block: bool,
    hidden: bool,
    pre: bool,
    level: u8,
    align: u8,
    indent: f32,
    size: f32,
    bold: bool,
    italic: bool,
    color: Option<[u8; 3]>,
    ml: f32,
    mr: f32,
    mb: f32,
    start: usize,
    deco: u8,
    va: i8,
    mono: bool,
    ls: f32,
    bg: Option<[u8; 3]>,
    /// 목록 기호를 붙이지 않음 (list-style: none, 물려받음)
    list_none: bool,
    fam: u8,
    /// 줄 간격 (자기 글자 크기 대비, 0 = 지정 없음)
    lh: f32,
    /// 담는 상자의 너비 (단 너비 대비)
    wf: f32,
    /// 바탕색 상자: 색, 좌우 위치, 상자가 열릴 때의 문단 수
    bx: Option<BoxSt>,
    /// 링크 (a href, 문서 안)
    link: Option<Arc<str>>,
    bx_ml: f32,
    bx_mr: f32,
    bx_start: usize,
    /// 이 요소가 상자를 연 요소인지
    bx_own: bool,
    brk_after: bool,
    right: bool,
}

struct Builder<'a> {
    blocks: Vec<Block>,
    runs: Vec<Run>,
    stack: Vec<Fr>,
    /// 다음 문단 위에 둘 여백 (겹치는 여백은 큰 쪽 하나만)
    pend: f32,
    /// 다음 문단 앞에서 쪽을 나눔
    brk: bool,
    space: bool,
    rules: &'a [Rule],
    /// 열린 목록들: (번호 목록인지, 다음 번호, 그 목록 요소의 stack 위치)
    lists: Vec<(bool, u32, usize)>,
    /// 지금까지 연 상자 수 (상자 번호)
    nbox: u32,
    /// 이미 문단이 하나 이상 들어간 상자들 (첫 문단 판단용)
    boxed: std::collections::HashSet<u32>,
}
impl Builder<'_> {
    fn top(&self) -> Fr {
        self.stack.last().cloned().unwrap_or(Fr {
            el: Elem::default(),
            block: true,
            hidden: false,
            pre: false,
            level: 0,
            align: 0,
            indent: 0.0,
            size: 1.0,
            bold: false,
            italic: false,
            color: None,
            ml: 0.0,
            mr: 0.0,
            mb: 0.0,
            start: 0,
            deco: 0,
            va: 0,
            mono: false,
            ls: 0.0,
            bg: None,
            list_none: false,
            fam: 0,
            lh: 0.0,
            wf: 1.0,
            bx: None,
            link: None,
            bx_ml: 0.0,
            bx_mr: 0.0,
            bx_start: 0,
            bx_own: false,
            brk_after: false,
            right: false,
        })
    }
    fn open(&mut self, tag: &str, attrs: &str) {
        let mut fr = self.top();
        fr.el = Elem {
            tag: tag.to_string(),
            id: attr(attrs, "id").unwrap_or_default(),
            classes: attr(attrs, "class")
                .map(|c| c.split_whitespace().map(str::to_string).collect())
                .unwrap_or_default(),
        };
        fr.block = BLOCK_TAGS.contains(&tag);
        fr.mb = 0.0;
        fr.start = self.blocks.len();
        fr.bx_own = false;
        fr.brk_after = false;
        // 브라우저 기본 모양에 해당하는 값
        let (mut mt, mut ml, mut mr) = (0.0f32, 0.0f32, 0.0f32);
        match tag {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                fr.level = tag.as_bytes()[1] - b'0';
                fr.bold = true;
                fr.size *= [1.0, 1.6, 1.4, 1.25, 1.12, 1.05, 1.0][fr.level as usize];
                fr.indent = 0.0;
                mt = 0.9;
                fr.mb = 0.6;
            }
            "p" => {
                mt = 0.75;
                fr.mb = 0.75;
            }
            "blockquote" => {
                mt = 0.75;
                fr.mb = 0.75;
                ml = 2.0;
                mr = 2.0;
            }
            "ul" | "ol" | "dl" => {
                mt = 0.5;
                fr.mb = 0.5;
                ml = 1.5;
            }
            "dd" => ml = 2.0,
            "figure" => {
                mt = 0.75;
                fr.mb = 0.75;
            }
            "figcaption" => {
                fr.align = 1;
                fr.size *= 0.9;
            }
            "center" => fr.align = 1,
            "b" | "strong" | "th" => fr.bold = true,
            "i" | "em" | "cite" => fr.italic = true,
            "sup" => {
                fr.size *= 0.75;
                fr.va = 1;
            }
            "sub" => {
                fr.size *= 0.75;
                fr.va = -1;
            }
            "small" => fr.size *= 0.8,
            "u" | "ins" => fr.deco |= 1,
            "s" | "strike" | "del" => fr.deco |= 2,
            "mark" => fr.bg = Some([255, 236, 140]),
            "code" | "tt" | "kbd" | "samp" => fr.mono = true,
            "pre" => {
                fr.pre = true;
                fr.mono = true;
            }
            _ => {}
        }
        let decl = self.decl(&fr.el, attrs);
        if let Some(a) = decl.align {
            fr.align = a;
        }
        if let Some(i) = decl.indent {
            fr.indent = i.clamp(-4.0, 8.0);
        }
        match decl.size {
            Some(Size::Rel(f)) => fr.size = self.top().size * f,
            Some(Size::Abs(f)) => fr.size = f,
            None => {}
        }
        fr.size = fr.size.clamp(0.6, 3.0);
        if let Some(b) = decl.bold {
            fr.bold = b;
        }
        if let Some(i) = decl.italic {
            fr.italic = i;
        }
        if decl.color.is_some() {
            fr.color = decl.color;
        }
        if decl.hidden == Some(true) {
            fr.hidden = true;
        }
        match decl.deco {
            Some(0) => fr.deco = 0,
            Some(b) => fr.deco |= b,
            None => {}
        }
        if let Some(v) = decl.va {
            if v != 0 && fr.va == 0 {
                fr.size = (fr.size * 0.8).max(0.6);
            }
            fr.va = v;
        }
        if let Some(m) = decl.mono {
            fr.mono = m;
        }
        if let Some(l) = decl.ls {
            fr.ls = l;
        }
        // 바탕색은 글자 단위(인라인)에만: 상자 전체 배경을 줄마다 칠하면 어색함
        if fr.block {
            fr.bg = None;
        } else if decl.bg.is_some() {
            fr.bg = decl.bg;
        }
        if let Some(n) = decl.list_none {
            fr.list_none = n;
        }
        if let Some(f) = decl.fam {
            fr.fam = f;
        }
        if tag == "a" {
            if let Some(h) = attr(attrs, "href").filter(|h| {
                !h.is_empty() && h != "#" && !h.contains("://") && !h.starts_with("mailto:")
            }) {
                fr.link = Some(Arc::from(h.as_str()));
            }
        }
        match decl.lh {
            Some(Size::Rel(r)) => fr.lh = r,
            Some(Size::Abs(a)) => fr.lh = a / fr.size,
            None => {}
        }
        if fr.block {
            if let Some(Len::Pct(p)) = decl.w {
                fr.wf = (fr.wf * p).clamp(0.05, 1.0);
            }
            fr.right = decl.align == Some(2) || (fr.right && decl.align.is_none());
            fr.brk_after = decl.break_after;
            // 바탕색·테두리 상자: 흰 바탕(바탕과 같은 색)은 상자로 보지 않음
            let bg = decl
                .bg
                .filter(|c| (c[0] as u32 + c[1] as u32 + c[2] as u32) < 735);
            let bd = decl.bd.map(|w| w.unwrap_or(0.0));
            if (bg.is_some() || bd.iter().any(|w| *w > 0.0)) && !matches!(tag, "body" | "html") {
                self.nbox += 1;
                fr.bx = Some(BoxSt {
                    bg,
                    bd,
                    bdc: decl.bdc,
                    id: self.nbox,
                });
                fr.bx_own = true;
                fr.bx_start = self.blocks.len();
            }
        }
        if matches!(tag, "ul" | "ol") {
            let start = if tag == "ol" {
                attr(attrs, "start")
                    .and_then(|v| v.trim().parse().ok())
                    .unwrap_or(1)
            } else {
                1
            };
            self.lists.push((tag == "ol", start, self.stack.len()));
        }
        if fr.block {
            if !matches!(tag, "body" | "html") {
                fr.ml += decl.ml.unwrap_or(ml).min(12.0);
                fr.mr += decl.mr.unwrap_or(mr).min(12.0);
            }
            // 상자의 왼쪽·오른쪽 끝 = 바깥 여백 다음, 안쪽 여백 앞
            if fr.bx_own {
                fr.bx_ml = fr.ml;
                fr.bx_mr = fr.mr;
            }
            fr.ml += decl.pl.unwrap_or(0.0).min(6.0);
            fr.mr += decl.pr.unwrap_or(0.0).min(6.0);
            fr.mb = decl.mb.unwrap_or(fr.mb).min(8.0) + decl.pb.unwrap_or(0.0).min(4.0);
            self.pend =
                self.pend.max(decl.mt.unwrap_or(mt).min(8.0)) + decl.pt.unwrap_or(0.0).min(4.0);
            if decl.break_before {
                self.pend = self.pend.max(3.0);
                self.brk = true;
            }
        }
        self.stack.push(fr);
    }
    /// 요소 하나에 맞는 책의 서식: 스타일시트 규칙(구체적인 순), 그다음 style 속성과 align 속성
    fn decl(&self, el: &Elem, attrs: &str) -> Decl {
        let mut decl = Decl::default();
        if !self.rules.is_empty() {
            let path: Vec<&Elem> = self
                .stack
                .iter()
                .map(|f| &f.el)
                .chain(std::iter::once(el))
                .collect();
            let mut hits: Vec<(u32, usize)> = self
                .rules
                .iter()
                .enumerate()
                .filter(|(_, r)| r.matches(&path))
                .map(|(i, r)| (r.spec, i))
                .collect();
            hits.sort();
            for (_, i) in hits {
                decl.merge(&self.rules[i].decl);
            }
        }
        if let Some(st) = attr(attrs, "style") {
            decl.merge(&css::parse_decls(&st));
        }
        if let Some(a) = attr(attrs, "align") {
            decl.align = match a.to_lowercase().as_str() {
                "center" => Some(1),
                "right" => Some(2),
                _ => Some(0),
            };
        }
        decl
    }
    /// 그림의 크기 지정: CSS width·max-width·height, 없으면 width·height 속성(px)
    fn img_size(&self, tag: &str, attrs: &str) -> ImgSz {
        let el = Elem {
            tag: tag.to_string(),
            id: attr(attrs, "id").unwrap_or_default(),
            classes: attr(attrs, "class")
                .map(|c| c.split_whitespace().map(str::to_string).collect())
                .unwrap_or_default(),
        };
        let d = self.decl(&el, attrs);
        let px = |k: &str| {
            attr(attrs, k).and_then(|v| {
                let v = v.trim();
                match v.strip_suffix('%') {
                    Some(p) => p
                        .trim()
                        .parse::<f32>()
                        .ok()
                        .filter(|x| *x > 0.0)
                        .map(|x| Len::Pct(x / 100.0)),
                    None => v
                        .trim_end_matches("px")
                        .parse::<f32>()
                        .ok()
                        .filter(|x| *x > 0.0)
                        .map(|x| Len::Em(x / 16.0)),
                }
            })
        };
        let top = self.top();
        // float: right는 css에서 해석하지 않으므로 align 쪽으로만 받음
        ImgSz {
            w: d.w.or_else(|| px("width")),
            maxw: d.maxw,
            h: d.h.or_else(|| px("height")),
            wf: top.wf,
            right: top.right || d.align == Some(2),
        }
    }
    fn close(&mut self, tag: &str) {
        let Some(i) = self.stack.iter().rposition(|f| f.el.tag == tag) else {
            return;
        };
        let fr = self.stack[i].clone();
        self.stack.truncate(i);
        self.lists.retain(|l| l.2 < i);
        if fr.block && self.blocks.len() > fr.start {
            if let Some(Block::Text { st, .. }) = self.blocks.last_mut() {
                st.mb = st.mb.max(fr.mb);
            }
        }
        if fr.bx_own {
            // 상자의 끝 문단: 아래 안쪽 여백을 두고 거기까지만 칠함
            let from = fr.bx_start.min(self.blocks.len());
            let id = fr.bx.map(|x| x.id);
            // 문단이 아주 많은 "상자"는 장 전체를 감싼 바탕(쪽 배경)이므로 상자로 그리지 않음
            let n = self.blocks[from..]
                .iter()
                .filter(|b| matches!(b, Block::Text { st, .. } if st.bx.map(|x| x.id) == id))
                .count();
            if n > 30 {
                for b in &mut self.blocks[from..] {
                    if let Block::Text { st, .. } = b {
                        if st.bx.map(|x| x.id) == id {
                            st.bx = None;
                        }
                    }
                }
            } else if let Some(Block::Text { st, .. }) = self.blocks[from..]
                .iter_mut()
                .rev()
                .find(|b| matches!(b, Block::Text { st, .. } if st.bx.map(|x| x.id) == id))
            {
                st.bx_last = true;
                if st.bx.is_some_and(|x| x.inset()[2]) {
                    st.mb = st.mb.max(1.0);
                }
            }
        }
        if fr.brk_after && self.blocks.len() > fr.start {
            self.brk = true;
            self.pend = self.pend.max(3.0);
        }
    }
    fn text(&mut self, raw: &str) {
        let top = self.top();
        if top.hidden {
            return;
        }
        let s = decode_entities(raw);
        for c in s.chars() {
            let ws = c.is_whitespace() && c != '\u{a0}';
            if ws && !top.pre {
                self.space = true;
                continue;
            }
            let want = Run {
                text: String::new(),
                bold: top.bold,
                italic: top.italic,
                size: top.size,
                color: top.color,
                deco: top.deco,
                va: top.va,
                mono: top.mono,
                ls: top.ls,
                bg: top.bg,
                fam: top.fam,
                link: top.link.clone(),
            };
            let fresh = self.runs.last().is_none_or(|r| !r.same_look(&want));
            let empty = self.runs.iter().all(|r| r.text.is_empty());
            if fresh {
                self.runs.push(want);
            }
            let run = self.runs.last_mut().unwrap();
            if self.space && !empty {
                run.text.push(' ');
            }
            self.space = false;
            run.text.push(if c == '\u{a0}' { ' ' } else { c });
        }
    }
    /// 목록 항목 앞 기호: 번호 목록이면 "1. ", 아니면 "• ", list-style: none이면 없음
    fn bullet(&mut self) {
        if self.top().list_none {
            return;
        }
        let mark = match self.lists.last_mut() {
            Some((true, n, _)) => {
                let m = format!("{n}. ");
                *n += 1;
                m
            }
            _ => "• ".to_string(),
        };
        self.text(&mark);
    }
    fn newline(&mut self) {
        if let Some(r) = self.runs.last_mut() {
            r.text.push('\n');
        }
        self.space = false;
    }
    fn flush(&mut self) {
        self.space = false;
        let mut runs = std::mem::take(&mut self.runs);
        while runs.last().is_some_and(|r| r.text.trim_end().is_empty()) {
            runs.pop();
        }
        if let Some(r) = runs.last_mut() {
            r.text.truncate(r.text.trim_end().len());
        }
        if runs.iter().any(|r| !r.text.trim().is_empty()) {
            let fr = self
                .stack
                .iter()
                .rev()
                .find(|f| f.block)
                .cloned()
                .unwrap_or_else(|| self.top());
            let prev_mb = match self.blocks.last() {
                Some(Block::Text { st, .. }) => st.mb,
                _ => 0.0,
            };
            let mut st = BStyle {
                align: fr.align,
                indent: fr.indent,
                ml: fr.ml,
                mr: fr.mr,
                mt: (self.pend - prev_mb).max(0.0),
                mb: 0.0,
                brk: std::mem::take(&mut self.brk),
                lh: fr.lh,
                bx: None,
                bx_ml: 0.0,
                bx_mr: 0.0,
                bx_first: false,
                bx_last: false,
            };
            if let Some(c) = fr.bx {
                st.bx = Some(c);
                st.bx_ml = fr.bx_ml;
                st.bx_mr = fr.bx_mr;
                // 상자의 첫 문단: 위 안쪽 여백을 두고 거기서부터 칠함. 글은 바탕색·옆 테두리 안쪽으로 조금 들임.
                st.bx_first = self.boxed.insert(c.id);
                let inset = c.inset();
                if st.bx_first && inset[0] {
                    st.mt = st.mt.max(1.0);
                }
                if inset[3] && st.ml < fr.bx_ml + 0.6 {
                    st.ml = fr.bx_ml + 0.6;
                }
                if inset[1] && st.mr < fr.bx_mr + 0.6 {
                    st.mr = fr.bx_mr + 0.6;
                }
            }
            self.pend = 0.0;
            self.blocks.push(Block::Text {
                runs,
                level: fr.level,
                st,
            });
        }
    }
}

/// 장 하나의 XHTML을 문단 목록으로 바꿉니다. 함께 돌려주는 표는 id → 문단 번호(목차 이동용).
pub fn html_to_blocks(
    html: &str,
    base: &str,
    rules: &[Rule],
) -> (Vec<Block>, HashMap<String, usize>) {
    let toks = tokenize(html);
    let has_body = toks
        .iter()
        .any(|t| matches!(t, Tok::Open { name, .. } if local(name) == "body"));
    let mut in_body = !has_body;
    let mut skip = 0i32;
    let mut ids = HashMap::new();
    let mut b = Builder {
        blocks: Vec::new(),
        runs: Vec::new(),
        stack: Vec::new(),
        pend: 0.0,
        brk: false,
        space: false,
        rules,
        lists: Vec::new(),
        nbox: 0,
        boxed: Default::default(),
    };
    for t in toks {
        match t {
            Tok::Open {
                name,
                attrs,
                selfclose,
            } => {
                let n = local(name);
                let n = n.as_str();
                if n == "body" {
                    in_body = true;
                }
                if SKIP_TAGS.contains(&n) {
                    if !selfclose {
                        skip += 1;
                    }
                    continue;
                }
                if !in_body || skip > 0 {
                    continue;
                }
                if BLOCK_TAGS.contains(&n) {
                    b.flush();
                }
                if let Some(id) = attr(attrs, "id") {
                    ids.entry(id).or_insert(b.blocks.len());
                }
                let hidden = b.top().hidden;
                match n {
                    "br" => b.newline(),
                    "hr" if !hidden => {
                        b.blocks.push(Block::Rule);
                        b.pend = 0.0;
                    }
                    "img" | "image" if !hidden => {
                        if let Some(src) = attr(attrs, "src").or_else(|| attr(attrs, "href")) {
                            if !src.starts_with("data:") && !src.starts_with("http") {
                                let sz = b.img_size(n, attrs);
                                b.blocks.push(Block::Image(resolve(base, &src), sz));
                                b.pend = 0.0;
                            }
                        }
                    }
                    _ => {}
                }
                if VOID_TAGS.contains(&n) || selfclose {
                    continue;
                }
                b.open(n, attrs);
                match n {
                    "li" => b.bullet(),
                    "td" => b.text(" "),
                    _ => {}
                }
            }
            Tok::Close(name) => {
                let n = local(name);
                let n = n.as_str();
                if SKIP_TAGS.contains(&n) {
                    skip = (skip - 1).max(0);
                    continue;
                }
                if !in_body || skip > 0 {
                    continue;
                }
                if BLOCK_TAGS.contains(&n) {
                    b.flush();
                }
                b.close(n);
            }
            Tok::Text(t) => {
                if in_body && skip == 0 {
                    b.text(t);
                }
            }
        }
    }
    b.flush();
    let mut blocks = b.blocks;
    relative_to_body(&mut blocks);
    (blocks, ids)
}

/// 글꼴과 줄 간격을 "본문 대비"로 바꿉니다. 본문(글자 수가 가장 많은 쪽)은 사용자의 글꼴·줄 간격 설정을 따르고,
/// 본문과 다르게 지정된 부분(제목·상자·인용 등)만 그 차이를 살립니다.
fn relative_to_body(blocks: &mut [Block]) {
    let mut fams = [0usize; 3];
    let mut lhs: HashMap<i32, usize> = HashMap::new();
    for b in blocks.iter() {
        if let Block::Text { runs, st, .. } = b {
            let mut n = 0;
            for r in runs {
                let c = r.text.chars().count();
                fams[r.fam.min(2) as usize] += c;
                n += c;
            }
            *lhs.entry((st.lh * 20.0).round() as i32).or_default() += n;
        }
    }
    // 지정 없음(0)과 명조·고딕 가운데 가장 많은 것이 본문
    let body_fam = (0..3).max_by_key(|i| fams[*i]).unwrap_or(0) as u8;
    let body_lh = lhs
        .into_iter()
        .max_by_key(|x| x.1)
        .map_or(0.0, |x| x.0 as f32 / 20.0);
    let body_lh = if body_lh > 0.3 { body_lh } else { 1.6 };
    for b in blocks.iter_mut() {
        if let Block::Text { runs, st, .. } = b {
            for r in runs.iter_mut() {
                r.fam = match (body_fam, r.fam) {
                    (_, 0) => 0,
                    // 본문 글꼴이 정해지지 않음: 명조·고딕 지정을 그대로 넘겨 보기 쪽에서 사용자 글꼴과 비교
                    (0, f) => f + 1,
                    (b, f) => u8::from(f != b),
                };
            }
            st.lh = if st.lh > 0.3 {
                (st.lh / body_lh).clamp(0.7, 1.6)
            } else {
                1.0
            };
        }
    }
}

#[cfg(test)]
mod bench {
    use super::*;
    use std::time::Instant;
    /// 장 해석에서 책 CSS를 적용하는 비용: `$env:EJI_BENCH_EPUB="a.epub;b.epub"; cargo test --release bench_ -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn bench_parse_css() {
        let Some(list) = std::env::var_os("EJI_BENCH_EPUB") else {
            return;
        };
        for path in std::env::split_paths(&list) {
            let mut doc = FlowDoc::from_epub(&path).unwrap();
            let n = doc.sections.len();
            let mut htmls = Vec::new();
            let mut sheets: Vec<Vec<Rule>> = Vec::new();
            for s in 0..n {
                let p = doc.sections[s].path.clone();
                let html = doc
                    .zip
                    .as_mut()
                    .and_then(|z| read_str(z, &p))
                    .unwrap_or_default();
                // 이 장이 연결한 스타일시트
                let mut rules = Vec::new();
                for t in tokenize(&html) {
                    if let Tok::Open { name, attrs, .. } = t {
                        if local(name) == "link"
                            && attr(attrs, "rel")
                                .is_some_and(|r| r.to_lowercase().contains("stylesheet"))
                        {
                            if let Some(h) = attr(attrs, "href") {
                                let cp = resolve(&p, &h);
                                rules.extend(css::parse(
                                    &doc.zip
                                        .as_mut()
                                        .and_then(|z| read_str(z, &cp))
                                        .unwrap_or_default(),
                                ));
                            }
                        }
                    }
                }
                htmls.push(html);
                sheets.push(rules);
            }
            let total_kb: usize = htmls.iter().map(|h| h.len()).sum::<usize>() / 1024;
            let mut best = [f64::MAX; 2];
            let mut blocks = [0usize; 2];
            for _ in 0..3 {
                for (k, with) in [false, true].into_iter().enumerate() {
                    let t = Instant::now();
                    let mut nb = 0;
                    for s in 0..n {
                        let r: &[Rule] = if with { &sheets[s] } else { &[] };
                        nb += html_to_blocks(&htmls[s], &doc.sections[s].path, r).0.len();
                    }
                    best[k] = best[k].min(t.elapsed().as_secs_f64() * 1000.0);
                    blocks[k] = nb;
                }
            }
            let rules: usize = sheets.iter().map(|r| r.len()).max().unwrap_or(0);
            eprintln!(
                "[해석] {} · 장 {n}개 · HTML {total_kb}KB · 규칙 {rules}개 | CSS 없이 {:.1} ms ({} 문단) | CSS 적용 {:.1} ms ({} 문단)",
                path.file_name().unwrap().to_string_lossy(),
                best[0],
                blocks[0],
                best[1],
                blocks[1]
            );
        }
    }

    /// 문단 서식 확인용: `$env:EJI_DUMP="책.epub"; $env:EJI_DUMP_SEC="5"; cargo test --release dump_ -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn dump_blocks() {
        let Some(path) = std::env::var_os("EJI_DUMP") else {
            return;
        };
        let mut doc = FlowDoc::from_epub(std::path::Path::new(&path)).unwrap();
        let s: usize = std::env::var("EJI_DUMP_SEC")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1);
        doc.load_section(s);
        for (i, b) in doc.sections[s]
            .blocks
            .as_ref()
            .unwrap()
            .iter()
            .take(
                std::env::var("EJI_DUMP_N")
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(14),
            )
            .enumerate()
        {
            match b {
                Block::Text { runs, level, st } => {
                    let t: String = runs
                        .iter()
                        .map(|r| r.text.as_str())
                        .collect::<String>()
                        .chars()
                        .take(24)
                        .collect();
                    let r = &runs[0];
                    eprintln!(
                        "{i:>3} T lv{level} al{} in{:.2} ml{:.2} mr{:.2} mt{:.2} mb{:.2} lh{:.2} brk{} bx{:?} f{}/{} b{} sz{:.2} | {t}",
                        st.align,
                        st.indent,
                        st.ml,
                        st.mr,
                        st.mt,
                        st.mb,
                        st.lh,
                        st.brk,
                        st.bx.map(|x| (x.id, x.bd, st.bx_first, st.bx_last)),
                        r.fam,
                        runs.len(),
                        r.bold,
                        r.size
                    );
                }
                Block::Image(p, sz) => eprintln!("{i:>3} I {p} {sz:?}"),
                Block::Gap(n) => eprintln!("{i:>3} G {n}"),
                Block::Rule => eprintln!("{i:>3} R"),
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn runs_fam(b: &Block) -> u8 {
        match b {
            Block::Text { runs, .. } => runs[0].fam,
            _ => 255,
        }
    }
    #[test]
    fn font_contrast() {
        // 본문 지정 없음 + 제목만 고딕 → 제목은 "고딕 지정"(3)으로 남아 사용자 글꼴과 비교됨
        let rules = css::parse("h2 { font-family: 'kopub_dot_b'; }");
        let (b, _) = html_to_blocks(
            "<body><h2>제목</h2><p>본문 글입니다. 본문 글입니다.</p></body>",
            "a.xhtml",
            &rules,
        );
        assert_eq!(runs_fam(&b[0]), 3);
        assert_eq!(runs_fam(&b[1]), 0);
        // 본문이 명조로 지정 + 제목 고딕 → 제목은 "본문과 다름"(1)
        let rules =
            css::parse("p { font-family: 'kopub_bat_l'; } h2 { font-family: 'kopub_dot_b'; }");
        let (b, _) = html_to_blocks(
            "<body><h2>제목</h2><p>본문 글입니다. 본문 글입니다.</p></body>",
            "a.xhtml",
            &rules,
        );
        assert_eq!(runs_fam(&b[0]), 1);
        assert_eq!(runs_fam(&b[1]), 0);
    }
    #[test]
    fn boxes() {
        let rules = css::parse(
            ".box { background-color: #eef; border: 1px solid #888; } .page { background-color: #eee; }",
        );
        let (b, _) = html_to_blocks(
            "<body><div class='box'><p>하나</p><p>둘</p></div><p>밖</p></body>",
            "a.xhtml",
            &rules,
        );
        let st = |i: usize| match &b[i] {
            Block::Text { st, .. } => *st,
            _ => panic!(),
        };
        assert!(st(0).bx.is_some() && st(0).bx_first && !st(0).bx_last);
        assert!(st(1).bx.is_some() && !st(1).bx_first && st(1).bx_last);
        assert!(st(2).bx.is_none());
        // 문단이 많은 바탕은 상자로 그리지 않음
        let many: String = (0..40).map(|i| format!("<p>문단 {i}</p>")).collect();
        let (b, _) = html_to_blocks(
            &format!("<body><div class='page'>{many}</div></body>"),
            "a.xhtml",
            &rules,
        );
        assert!(
            b.iter()
                .all(|x| !matches!(x, Block::Text { st, .. } if st.bx.is_some()))
        );
    }
}
