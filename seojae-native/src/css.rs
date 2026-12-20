//! EPUB 스타일시트 가운데 책 모양을 좌우하는 속성만 해석합니다
//! (정렬·양쪽 정렬, 들여쓰기, 여백, 글자 크기, 굵게, 기울임, 색, 바탕색, 밑줄·취소선,
//! 위·아래 첨자, 고정폭 글꼴, 자간, 목록 기호, 숨김, 쪽 나눔, 글꼴 종류(명조·고딕), 줄 간격,
//! 그림 크기, 위아래 안쪽 여백).

#[derive(Clone, Copy, Debug)]
pub enum Size {
    /// 부모 글자 크기의 배수
    Rel(f32),
    /// 본문 기본 크기의 배수
    Abs(f32),
}

#[derive(Clone, Default, Debug)]
pub struct Decl {
    pub align: Option<u8>,
    pub indent: Option<f32>,
    pub mt: Option<f32>,
    pub mb: Option<f32>,
    pub ml: Option<f32>,
    pub mr: Option<f32>,
    pub size: Option<Size>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub color: Option<[u8; 3]>,
    pub hidden: Option<bool>,
    pub break_before: bool,
    /// 밑줄(1)·취소선(2) 비트, 0이면 없음
    pub deco: Option<u8>,
    /// 위 첨자 1, 아래 첨자 -1, 기본 0
    pub va: Option<i8>,
    /// 고정폭 글꼴
    pub mono: Option<bool>,
    /// 자간 (글자 크기의 배수)
    pub ls: Option<f32>,
    /// 글자 바탕색
    pub bg: Option<[u8; 3]>,
    /// 목록 기호 없음 (list-style: none)
    pub list_none: Option<bool>,
    /// 글꼴 종류: 1 명조(바탕), 2 고딕(돋움)
    pub fam: Option<u8>,
    /// 줄 간격: Rel = 자기 글자 크기의 배수, Abs = 본문 기본 크기의 배수(px 등)
    pub lh: Option<Size>,
    /// 너비·최대 너비·높이 (그림 크기, 상자 너비)
    pub w: Option<Len>,
    pub maxw: Option<Len>,
    pub h: Option<Len>,
    /// 위·아래 안쪽 여백 (글자 크기의 배수)
    pub pt: Option<f32>,
    pub pb: Option<f32>,
    /// 왼쪽·오른쪽 안쪽 여백 (테두리·바탕색 안쪽)
    pub pl: Option<f32>,
    pub pr: Option<f32>,
    /// 이 요소 뒤에서 쪽을 나눔 (page-break-after)
    pub break_after: bool,
    /// 테두리 굵기(px, 0 = 없음)와 색: 위·오른쪽·아래·왼쪽
    pub bd: [Option<f32>; 4],
    pub bdc: [Option<[u8; 3]>; 4],
}

/// 테두리 한 변의 줄임 표기 ("1px solid #ccc"): (굵기, 색). 선 모양이 없거나 none이면 굵기 0.
fn border(v: &str) -> (f32, Option<[u8; 3]>) {
    let (mut w, mut style, mut col) = (None, false, None);
    for t in v.split_whitespace() {
        match t {
            "none" | "hidden" => return (0.0, None),
            "solid" | "dashed" | "dotted" | "double" | "groove" | "ridge" | "inset" | "outset" => {
                style = true
            }
            "thin" => w = Some(1.0),
            "medium" => w = Some(2.0),
            "thick" => w = Some(3.0),
            _ => {
                if let Some(c) = color(t) {
                    col = Some(c);
                } else if let Some(x) = length(t, 0.0) {
                    w = Some(x * 16.0);
                }
            }
        }
    }
    if !style {
        return (0.0, None);
    }
    (w.unwrap_or(2.0).clamp(0.0, 4.0), col)
}

/// 길이: 글자 크기 배수(em) 또는 담는 상자 너비의 비율
#[derive(Clone, Copy, Debug)]
pub enum Len {
    Em(f32),
    Pct(f32),
}
fn len(v: &str) -> Option<Len> {
    let v = v.trim();
    if let Some(p) = v.strip_suffix('%') {
        return p
            .trim()
            .parse::<f32>()
            .ok()
            .filter(|x| *x > 0.0)
            .map(|x| Len::Pct(x / 100.0));
    }
    // 단위 없는 숫자는 그림의 width 속성처럼 px로 봄
    if let Ok(n) = v.parse::<f32>() {
        return (n > 0.0).then_some(Len::Em(n / 16.0));
    }
    length(v, 0.0).filter(|x| *x > 0.0).map(Len::Em)
}
/// 글꼴 이름 끝의 굵기 표시: bold·black·b·eb → 굵게, light·medium·l·m → 보통.
/// kopub_bat_b, KoPubDotum Light, BatangB, DotumM, KOPUSGoB, MjL, serifB, "KOPUS고딕 B" 등
fn weight(n: &str) -> Option<bool> {
    let c: String = n
        .chars()
        .filter(|c| !matches!(c, ' ' | '_' | '-'))
        .collect();
    for (tail, b) in [
        ("extrabold", true),
        ("semibold", true),
        ("bold", true),
        ("black", true),
        ("heavy", true),
        ("light", false),
        ("medium", false),
        ("regular", false),
        ("thin", false),
    ] {
        if c.ends_with(tail) {
            return Some(b);
        }
    }
    // 한 글자 꼬리표는 글꼴 이름 줄기 바로 뒤에 붙은 경우만 (dotum 자체의 m 등을 굵기로 오해하지 않게)
    let stems = [
        "batang",
        "dotum",
        "gothic",
        "myeongjo",
        "serif",
        "sans",
        "고딕",
        "명조",
        "바탕",
        "돋움",
        "바탕체",
        "돋움체",
        "mj",
        "go",
        "bat",
        "dot",
    ];
    for (tail, b) in [("eb", true), ("b", true), ("l", false), ("m", false)] {
        if let Some(head) = c.strip_suffix(tail) {
            if stems.iter().any(|s| head.ends_with(s)) {
                return Some(b);
            }
        }
    }
    None
}
/// 글꼴 이름으로 명조(1)·고딕(2)과 굵기(이름 끝의 b·bold)를 짐작합니다.
/// 책에 들어 있는 글꼴(kopub_bat_l, kopusgob, mjb 등)은 크기가 커서 읽지 않고 PC 글꼴로 바꿔 씁니다.
fn family(v: &str) -> (Option<u8>, Option<bool>) {
    for name in v.split(',') {
        let n = name.trim().trim_matches(['"', '\'']).trim().to_lowercase();
        let n = n.as_str();
        if n.is_empty() || n == "inherit" {
            continue;
        }
        // 세 글자 줄임 이름: bal·bam·bab(바탕), dol·dom·dob(돋움)
        if n.len() == 3 && (n.starts_with("ba") || n.starts_with("do")) {
            return (
                Some(if n.starts_with("ba") { 1 } else { 2 }),
                weight(&format!("bat{}", &n[2..])),
            );
        }
        let serif = n == "serif"
            || [
                "myeong",
                "명조",
                "바탕",
                "batang",
                "bat_",
                "kopub_bat",
                "kopubbat",
                "mj",
                "serif",
                "georgia",
                "times",
                "garamond",
                "minion",
                "신명",
            ]
            .iter()
            .any(|k| n.contains(k))
                && !n.contains("sans");
        let sans = !serif
            && (n.starts_with("go")
                || n.contains("_go")
                || [
                    "gothic",
                    "고딕",
                    "돋움",
                    "dotum",
                    "dot_",
                    "kopub_dot",
                    "kopubdot",
                    "kopusgo",
                    "gulim",
                    "굴림",
                    "sans",
                    "malgun",
                    "barun",
                    "nanumsquare",
                    "pretendard",
                    "spoqa",
                    "noto sans",
                    "arial",
                    "helvetica",
                    "verdana",
                ]
                .iter()
                .any(|k| n.contains(k)));
        if !serif && !sans {
            continue;
        }
        return (Some(if serif { 1 } else { 2 }), weight(n));
    }
    (None, None)
}
impl Decl {
    pub fn merge(&mut self, o: &Decl) {
        macro_rules! m { ($($f:ident),*) => { $( if o.$f.is_some() { self.$f = o.$f; } )* } }
        m!(
            align, indent, mt, mb, ml, mr, size, bold, italic, color, hidden, deco, va, mono, ls,
            bg, list_none, fam, lh, w, maxw, h, pt, pb, pl, pr
        );
        self.break_before |= o.break_before;
        self.break_after |= o.break_after;
        for i in 0..4 {
            if o.bd[i].is_some() {
                self.bd[i] = o.bd[i];
            }
            if o.bdc[i].is_some() {
                self.bdc[i] = o.bdc[i];
            }
        }
    }
}

#[derive(Clone, Default)]
pub struct Elem {
    pub tag: String,
    pub id: String,
    pub classes: Vec<String>,
}

#[derive(Clone, Default)]
struct Compound {
    tag: Option<String>,
    id: Option<String>,
    classes: Vec<String>,
}
impl Compound {
    fn hit(&self, e: &Elem) -> bool {
        self.tag.as_ref().is_none_or(|t| *t == e.tag)
            && self.id.as_ref().is_none_or(|i| *i == e.id)
            && self.classes.iter().all(|c| e.classes.contains(c))
    }
}

#[derive(Clone)]
pub struct Rule {
    chain: Vec<Compound>,
    pub spec: u32,
    pub decl: Decl,
}
impl Rule {
    /// `path`는 바깥 요소부터 자기 자신까지
    pub fn matches(&self, path: &[&Elem]) -> bool {
        let Some((me, anc)) = path.split_last() else {
            return false;
        };
        let Some((last, rest)) = self.chain.split_last() else {
            return false;
        };
        if !last.hit(me) {
            return false;
        }
        let mut i = anc.len();
        for c in rest.iter().rev() {
            loop {
                if i == 0 {
                    return false;
                }
                i -= 1;
                if c.hit(anc[i]) {
                    break;
                }
            }
        }
        true
    }
}

/// 길이를 글자 크기(em) 배수로. `pct`는 100%가 뜻하는 em 값.
fn length(v: &str, pct: f32) -> Option<f32> {
    let v = v.trim();
    let split = v
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == '+'))
        .unwrap_or(v.len());
    let n: f32 = v[..split].parse().ok()?;
    Some(match v[split..].trim() {
        "em" | "rem" => n,
        "ex" | "ch" => n * 0.5,
        "px" => n / 16.0,
        "pt" => n / 12.0,
        "%" => n / 100.0 * pct,
        "" if n == 0.0 => 0.0,
        "pc" => n,
        "mm" => n * 0.236,
        "cm" => n * 2.36,
        "in" => n * 6.0,
        _ => return None,
    })
}

fn color(v: &str) -> Option<[u8; 3]> {
    let v = v.trim().to_ascii_lowercase();
    if let Some(h) = v.strip_prefix('#') {
        let d: Vec<u8> = h
            .chars()
            .filter_map(|c| c.to_digit(16).map(|d| d as u8))
            .collect();
        return match d.len() {
            3 | 4 => Some([d[0] * 17, d[1] * 17, d[2] * 17]),
            6 | 8 => Some([d[0] * 16 + d[1], d[2] * 16 + d[3], d[4] * 16 + d[5]]),
            _ => None,
        };
    }
    if let Some(body) = v
        .strip_prefix("rgb")
        .and_then(|r| r.trim_start_matches('a').strip_prefix('('))
    {
        let p: Vec<f32> = body
            .trim_end_matches(')')
            .split([',', ' ', '/'])
            .filter(|s| !s.is_empty())
            .filter_map(|s| {
                let s = s.trim();
                match s.strip_suffix('%') {
                    Some(x) => x.parse::<f32>().ok().map(|x| x * 2.55),
                    None => s.parse().ok(),
                }
            })
            .collect();
        return (p.len() >= 3).then(|| [p[0] as u8, p[1] as u8, p[2] as u8]);
    }
    Some(match v.as_str() {
        "black" => [0, 0, 0],
        "white" => [255, 255, 255],
        "gray" | "grey" => [128, 128, 128],
        "silver" => [192, 192, 192],
        "red" => [220, 30, 30],
        "maroon" => [128, 0, 0],
        "blue" => [30, 60, 220],
        "navy" => [0, 0, 128],
        "green" => [0, 128, 0],
        "teal" => [0, 128, 128],
        "purple" => [128, 0, 128],
        "orange" => [230, 140, 0],
        "brown" => [150, 75, 40],
        _ => return None,
    })
}

pub fn parse_decls(s: &str) -> Decl {
    let mut d = Decl::default();
    for part in s.split(';') {
        let Some((k, v)) = part.split_once(':') else {
            continue;
        };
        let k = k.trim().to_ascii_lowercase();
        let v = v
            .trim()
            .trim_end_matches("!important")
            .trim()
            .to_ascii_lowercase();
        let v = v.as_str();
        match k.as_str() {
            "text-align" => {
                d.align = match v {
                    "center" => Some(1),
                    "right" | "end" => Some(2),
                    "justify" => Some(3),
                    "left" | "start" => Some(0),
                    _ => None,
                }
            }
            "text-decoration" | "text-decoration-line" => {
                let mut bits = 0u8;
                if v.contains("underline") {
                    bits |= 1;
                }
                if v.contains("line-through") {
                    bits |= 2;
                }
                if bits != 0 || v.contains("none") {
                    d.deco = Some(bits);
                }
            }
            "vertical-align" => {
                d.va = match v {
                    "super" | "top" | "text-top" => Some(1),
                    "sub" | "bottom" | "text-bottom" => Some(-1),
                    "baseline" => Some(0),
                    _ => None,
                }
            }
            "font-family" => {
                if v.contains("monospace")
                    || v.contains("courier")
                    || v.contains("consolas")
                    || v.contains("d2coding")
                {
                    d.mono = Some(true);
                } else {
                    let (fam, bold) = family(v);
                    if fam.is_some() {
                        d.mono = Some(false);
                        d.fam = fam;
                        // 굵기를 글꼴 이름으로만 나타낸 책이 많음 (font-weight가 따로 있으면 그쪽이 이김)
                        if d.bold.is_none() {
                            d.bold = bold;
                        }
                    }
                }
            }
            "letter-spacing" => {
                d.ls = if v == "normal" {
                    Some(0.0)
                } else {
                    length(v, 1.0).map(|x| x.clamp(-0.2, 0.5))
                }
            }
            "background-color" => d.bg = color(v),
            "background" => d.bg = v.split_whitespace().find_map(color).or(d.bg),
            "list-style" | "list-style-type" => {
                d.list_none = Some(v.split_whitespace().any(|x| x == "none"))
            }
            "text-indent" => d.indent = length(v, 30.0),
            "margin-top" => d.mt = length(v, 30.0).map(|x| x.max(0.0)),
            "margin-bottom" => d.mb = length(v, 30.0).map(|x| x.max(0.0)),
            "margin-left" => d.ml = length(v, 30.0).map(|x| x.max(0.0)).or(d.ml),
            "margin-right" => d.mr = length(v, 30.0).map(|x| x.max(0.0)).or(d.mr),
            "padding-left" => d.pl = length(v, 30.0).map(|x| x.max(0.0)).or(d.pl),
            "padding-right" => d.pr = length(v, 30.0).map(|x| x.max(0.0)).or(d.pr),
            "margin" => {
                let p: Vec<Option<f32>> = v
                    .split_whitespace()
                    .map(|x| length(x, 30.0).map(|x| x.max(0.0)))
                    .collect();
                let (t, r, b, l) = match p.len() {
                    1 => (p[0], p[0], p[0], p[0]),
                    2 => (p[0], p[1], p[0], p[1]),
                    3 => (p[0], p[1], p[2], p[1]),
                    4 => (p[0], p[1], p[2], p[3]),
                    _ => continue,
                };
                d.mt = t.or(d.mt);
                d.mr = r.or(d.mr);
                d.mb = b.or(d.mb);
                d.ml = l.or(d.ml);
            }
            "font-size" => {
                d.size = match v {
                    "medium" => Some(Size::Abs(1.0)),
                    "small" => Some(Size::Abs(0.85)),
                    "x-small" | "xx-small" => Some(Size::Abs(0.72)),
                    "large" => Some(Size::Abs(1.2)),
                    "x-large" => Some(Size::Abs(1.5)),
                    "xx-large" => Some(Size::Abs(1.9)),
                    "smaller" => Some(Size::Rel(0.85)),
                    "larger" => Some(Size::Rel(1.2)),
                    _ if v.ends_with("em") || v.ends_with('%') => length(v, 1.0).map(Size::Rel),
                    _ => length(v, 1.0).map(Size::Abs),
                }
            }
            "font-weight" => {
                d.bold = match v {
                    "bold" | "bolder" => Some(true),
                    "normal" | "lighter" => Some(false),
                    _ => v.parse::<u32>().ok().map(|w| w >= 600),
                }
            }
            "font-style" => {
                d.italic = match v {
                    "italic" | "oblique" => Some(true),
                    "normal" => Some(false),
                    _ => None,
                }
            }
            "color" => d.color = color(v),
            "line-height" => {
                d.lh = match v {
                    "normal" => Some(Size::Rel(1.25)),
                    _ if v.ends_with("em") || v.ends_with('%') => length(v, 1.0).map(Size::Rel),
                    _ => match v.parse::<f32>() {
                        Ok(n) => Some(Size::Rel(n)),
                        Err(_) => length(v, 1.0).map(Size::Abs),
                    },
                }
                .filter(|s| matches!(s, Size::Rel(x) | Size::Abs(x) if *x > 0.3))
            }
            "width" => d.w = len(v),
            "max-width" => d.maxw = len(v),
            "height" => d.h = len(v),
            "padding-top" => d.pt = length(v, 30.0).map(|x| x.max(0.0)),
            "padding-bottom" => d.pb = length(v, 30.0).map(|x| x.max(0.0)),
            "padding" => {
                let p: Vec<Option<f32>> = v
                    .split_whitespace()
                    .map(|x| length(x, 30.0).map(|x| x.max(0.0)))
                    .collect();
                let (t, r, b, l) = match p.len() {
                    1 => (p[0], p[0], p[0], p[0]),
                    2 => (p[0], p[1], p[0], p[1]),
                    3 => (p[0], p[1], p[2], p[1]),
                    4 => (p[0], p[1], p[2], p[3]),
                    _ => continue,
                };
                d.pt = t.or(d.pt);
                d.pb = b.or(d.pb);
                d.pl = l.or(d.pl);
                d.pr = r.or(d.pr);
            }
            "border" | "border-top" | "border-right" | "border-bottom" | "border-left" => {
                let (w, c) = border(v);
                let sides: &[usize] = match k.as_str() {
                    "border-top" => &[0],
                    "border-right" => &[1],
                    "border-bottom" => &[2],
                    "border-left" => &[3],
                    _ => &[0, 1, 2, 3],
                };
                for &i in sides {
                    d.bd[i] = Some(w);
                    if c.is_some() {
                        d.bdc[i] = c;
                    }
                }
            }
            "border-style" if v.split_whitespace().all(|x| x == "none" || x == "hidden") => {
                d.bd = [Some(0.0); 4]
            }
            "border-color" => {
                if let Some(c) = v.split_whitespace().next().and_then(color) {
                    d.bdc = [Some(c); 4];
                }
            }
            "border-top-color"
            | "border-right-color"
            | "border-bottom-color"
            | "border-left-color" => {
                let i = [
                    "border-top-color",
                    "border-right-color",
                    "border-bottom-color",
                    "border-left-color",
                ]
                .iter()
                .position(|x| *x == k)
                .unwrap_or(0);
                if let Some(c) = color(v) {
                    d.bdc[i] = Some(c);
                }
            }
            "page-break-after" | "break-after"
                if matches!(v, "always" | "page" | "left" | "right") =>
            {
                d.break_after = true
            }
            "display" => d.hidden = Some(v == "none"),
            "visibility" if v == "hidden" => d.hidden = Some(true),
            "page-break-before" | "break-before"
                if matches!(v, "always" | "page" | "left" | "right") =>
            {
                d.break_before = true
            }
            _ => {}
        }
    }
    d
}

fn compound(s: &str) -> Option<Compound> {
    // 속성·가상 선택자는 다루지 않으므로 그 규칙은 건너뜁니다.
    if s.contains(['[', ':', '+', '~']) {
        return None;
    }
    let mut c = Compound::default();
    let mut rest = s;
    let end = rest.find(['.', '#']).unwrap_or(rest.len());
    let tag = rest[..end].trim();
    if !tag.is_empty() && tag != "*" {
        c.tag = Some(tag.rsplit('|').next().unwrap_or(tag).to_ascii_lowercase());
    }
    rest = &rest[end..];
    while !rest.is_empty() {
        let kind = rest.as_bytes()[0];
        let body = &rest[1..];
        let end = body.find(['.', '#']).unwrap_or(body.len());
        let name = body[..end].to_string();
        if kind == b'.' {
            c.classes.push(name);
        } else {
            c.id = Some(name);
        }
        rest = &body[end..];
    }
    Some(c)
}

pub fn parse(css: &str) -> Vec<Rule> {
    // 주석 제거
    let mut text = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(a) = rest.find("/*") {
        text.push_str(&rest[..a]);
        rest = rest[a + 2..]
            .find("*/")
            .map_or("", |b| &rest[a + 2 + b + 2..]);
    }
    text.push_str(rest);

    let mut rules = Vec::new();
    let mut s = text.as_str();
    loop {
        let Some(open) = s.find(['{', ';']) else {
            break;
        };
        let prelude = s[..open].trim();
        if s.as_bytes()[open] == b';' {
            s = &s[open + 1..]; // @import, @charset 등
            continue;
        }
        // 짝이 맞는 닫는 중괄호까지
        let mut depth = 0;
        let mut close = s.len();
        for (i, ch) in s[open..].char_indices() {
            match ch {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        close = open + i;
                        break;
                    }
                }
                _ => {}
            }
        }
        let body = &s[open + 1..close.min(s.len())];
        s = if close < s.len() { &s[close + 1..] } else { "" };
        if prelude.starts_with('@') {
            continue; // @font-face, @media, @page
        }
        let decl = parse_decls(body);
        for sel in prelude.split(',') {
            let sel = sel.replace('>', " ");
            let chain: Option<Vec<Compound>> = sel.split_whitespace().map(compound).collect();
            let Some(chain) = chain.filter(|c| !c.is_empty()) else {
                continue;
            };
            let spec = chain
                .iter()
                .map(|c| {
                    c.id.is_some() as u32 * 10000
                        + c.classes.len() as u32 * 100
                        + c.tag.is_some() as u32
                })
                .sum();
            rules.push(Rule {
                chain,
                spec,
                decl: decl.clone(),
            });
        }
    }
    rules
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn font_names() {
        // (이름, 명조 1 / 고딕 2, 굵게)
        let cases: &[(&str, Option<u8>, Option<bool>)] = &[
            ("\"kopub_bat_l\"", Some(1), Some(false)),
            ("\"kopub_dot_b\"", Some(2), Some(true)),
            ("\"KoPubDotum Light\"", Some(2), Some(false)),
            ("\"KoPubBatang Bold\"", Some(1), Some(true)),
            ("\"BatangB\"", Some(1), Some(true)),
            ("\"DotumM\"", Some(2), Some(false)),
            ("\"KOPUSGoB\"", Some(2), Some(true)),
            ("\"MjL\"", Some(1), Some(false)),
            ("'serifB'", Some(1), Some(true)),
            ("'sans'", Some(2), None),
            ("bal", Some(1), Some(false)),
            ("dob", Some(2), Some(true)),
            ("\"KOPUS고딕 B\"", Some(2), Some(true)),
            ("\"KoPub바탕체 Light\"", Some(1), Some(false)),
            ("\"은 돋움\"", Some(2), None),
            ("'Noto Sans KR Black'", Some(2), Some(true)),
            ("\"GmarketSansTTFMedium\"", Some(2), Some(false)),
            ("'Gowun Batang'", Some(1), None),
            ("sans-serif", Some(2), None),
            ("\"dotum\"", Some(2), None),
            ("'tmp', serif", Some(1), None),
            ("\"BM DoHyeon\"", None, None),
        ];
        for (v, fam, bold) in cases {
            assert_eq!(family(&v.to_lowercase()), (*fam, *bold), "{v}");
        }
    }
}
