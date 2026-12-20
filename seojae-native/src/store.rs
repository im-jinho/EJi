#![allow(dead_code)]
//! 설정·마지막 위치 저장과, 느린 드라이브(구글 드라이브 등)의 파일을 PC에 보관하는 사본 캐시.
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Settings {
    pub theme: usize,
    pub font_size: f32,
    pub line_height: f32,
    pub serif: bool,
    pub pdf_zoom: f32,
    pub invert: bool,
    pub win_w: f32,
    pub win_h: f32,
    /// 창 왼쪽 위 위치 (논리 픽셀). 처음에는 없음 → 운영체제가 정한 자리
    pub win_x: Option<f32>,
    pub win_y: Option<f32>,
    /// 마지막에 창을 최대화한 채로 닫았는지 (이때 win_w·win_h는 최대화 전 크기)
    pub maximized: bool,
    /// 보기 방식: 0 스크롤, 1 한 쪽(높이 맞춤), 2 두 쪽
    pub view: u8,
    /// EPUB에 책의 원본 서식을 적용할지 (웹뷰)
    pub styled: bool,
    /// 다른 드라이브의 책을 열 때마다 PC에 사본을 저장할지 (기본은 저장하지 않고 바로 읽기)
    pub keep_all: bool,
    /// 원본 서식의 글자 다듬기: 0 끄기, 1 테두리(기본), 2 윤곽선
    pub aa: u8,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: 0,
            font_size: 19.0,
            line_height: 1.7,
            serif: false,
            pdf_zoom: 1.0,
            invert: true,
            win_w: 800.0,
            win_h: 900.0,
            win_x: None,
            win_y: None,
            maximized: false,
            view: 0,
            styled: true,
            keep_all: false,
            aa: 1,
        }
    }
}

/// 읽던 자리. 글 문서는 (구획, 문단, 문단 안 비율), PDF는 (쪽, 0, 쪽 안 비율).
#[derive(Serialize, Deserialize, Clone, Copy, Default, Debug)]
#[serde(default)]
pub struct Pos {
    pub s: usize,
    pub b: usize,
    pub f: f32,
    pub t: u64,
    /// 장(구획) 안에서의 위치 0~1. 원본 서식 보기와 단순 보기 사이를 오갈 때 씁니다.
    pub sf: f32,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Mark {
    pub s: usize,
    pub b: usize,
    pub f: f32,
    pub label: String,
    /// 원본 서식 보기에서 넣은 책갈피의 정확한 자리 (이때 f는 장 안의 위치)
    pub cfi: String,
}
/// 서재에 보이는 책 한 권
#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Book {
    pub path: String,
    pub title: String,
    pub kind: String,
    pub t: u64,
    pub frac: f32,
    /// 이 책은 PC에 사본을 저장해 두고 읽기
    pub keep: bool,
    pub marks: Vec<Mark>,
    /// 원본 서식 보기에서 마지막으로 읽던 정확한 자리
    pub cfi: String,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct State {
    pub settings: Settings,
    pub pos: HashMap<String, Pos>,
    pub books: HashMap<String, Book>,
    /// 이 창에서 기록을 바꾼 책들 (파일에는 쓰지 않음)
    #[serde(skip)]
    pub touched: HashSet<String>,
}

/// 폴더·파일 이름에 쓰는 영문 이름
pub const APP_ID: &str = "Eji";

pub fn thumbs_dir() -> PathBuf {
    data_dir().join("thumbs")
}

/// 이 책의 사본을 모두 지웁니다.
pub fn remove_copies(key: &str) {
    let prefix = format!("{key}-");
    if let Ok(rd) = fs::read_dir(cache_dir()) {
        for e in rd.flatten() {
            if e.file_name().to_string_lossy().starts_with(&prefix) {
                let _ = fs::remove_file(e.path());
            }
        }
    }
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn env_dir(var: &str) -> Option<PathBuf> {
    std::env::var_os(var)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// 설정 파일을 두는 폴더
pub fn data_dir() -> PathBuf {
    if let Some(d) = env_dir("EJI_DATA") {
        return d;
    }
    let base = if cfg!(windows) {
        env_dir("APPDATA")
    } else {
        env_dir("HOME").map(|h| h.join("Library/Application Support"))
    };
    base.unwrap_or_else(std::env::temp_dir).join(APP_ID)
}

/// 사본을 두는 폴더 (Windows에서는 로밍되지 않는 LOCALAPPDATA)
pub fn cache_dir() -> PathBuf {
    if let Some(d) = env_dir("EJI_DATA") {
        return d.join("cache");
    }
    let base = if cfg!(windows) {
        env_dir("LOCALAPPDATA")
    } else {
        None
    };
    base.map(|b| b.join(APP_ID))
        .unwrap_or_else(data_dir)
        .join("cache")
}

/// 여러 창이 eji.json을 동시에 읽고-합치고-쓰지 않도록 잡는 잠금 파일. 놓을 때 지웁니다.
struct SaveLock(Option<PathBuf>);
impl SaveLock {
    fn take(dir: &Path) -> Self {
        let path = dir.join("eji.json.lock");
        for _ in 0..50 {
            if fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .is_ok()
            {
                return Self(Some(path));
            }
            // 비정상 종료로 남은 잠금(5초 넘게 묵은 것)은 치웁니다
            let stale = fs::metadata(&path)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|d| d.as_secs() >= 5);
            if stale {
                let _ = fs::remove_file(&path);
            } else {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        }
        Self(None) // 1초 기다려도 못 잡으면 잠금 없이 진행 (저장을 막지 않음)
    }
}
impl Drop for SaveLock {
    fn drop(&mut self) {
        if let Some(p) = &self.0 {
            let _ = fs::remove_file(p);
        }
    }
}

impl State {
    fn read_disk() -> Option<Self> {
        fs::read(data_dir().join("eji.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
    }
    pub fn load() -> Self {
        Self::read_disk().unwrap_or_default()
    }
    /// 이 창에서 이 책의 기록(읽던 자리·책 정보)을 바꿨다고 표시합니다. 저장할 때 이 책들만 덮어씁니다.
    pub fn touch(&mut self, key: &str) {
        if !self.touched.contains(key) {
            self.touched.insert(key.to_string());
        }
    }
    /// 다른 창이 그 사이 저장한 기록을 받아오고, 이 창에서 바꾼 책의 기록만 이 창 것으로 덮어씁니다.
    /// 설정(글자 크기·창 크기 등)은 이 창 것을 그대로 둡니다.
    pub fn refresh(&mut self) {
        let Some(mut disk) = Self::read_disk() else {
            return;
        };
        for k in &self.touched {
            if let Some(p) = self.pos.get(k) {
                disk.pos.insert(k.clone(), *p);
            }
            if let Some(b) = self.books.get(k) {
                disk.books.insert(k.clone(), b.clone());
            }
        }
        self.pos = disk.pos;
        self.books = disk.books;
    }
    pub fn save(&mut self) {
        let dir = data_dir();
        let _ = fs::create_dir_all(&dir);
        let _lock = SaveLock::take(&dir);
        // 창 여러 개로 서로 다른 책을 읽을 때, 마지막에 저장한 창이 다른 창의 기록을 지우지 않도록 합쳐서 씁니다
        self.refresh();
        // 위치 기록은 최근 500권까지만
        if self.pos.len() > 500 {
            let mut v: Vec<(String, u64)> =
                self.pos.iter().map(|(k, p)| (k.clone(), p.t)).collect();
            v.sort_by_key(|x| x.1);
            for (k, _) in v.iter().take(self.pos.len() - 500) {
                self.pos.remove(k);
            }
        }
        if let Ok(json) = serde_json::to_vec(self) {
            let tmp = dir.join(format!("eji.json.{}.tmp", std::process::id()));
            if fs::write(&tmp, json).is_ok() {
                let _ = fs::rename(&tmp, dir.join("eji.json"));
            }
        }
    }
}

/// 경로로 만드는 책 식별자 (FNV-1a 64비트)
pub fn book_key(path: &Path) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in path.to_string_lossy().to_lowercase().bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

fn stamp(path: &Path) -> Option<(u64, u64)> {
    let m = fs::metadata(path).ok()?;
    let t = m
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_secs();
    Some((m.len(), t))
}

/// 설정 폴더와 다른 드라이브에 있는 파일인가 (구글 드라이브 스트리밍은 보통 G: 같은 별도 드라이브)
pub fn is_remote(path: &Path) -> bool {
    if std::env::var_os("EJI_REMOTE").is_some() {
        return true;
    }
    use std::path::Component;
    let drive = |p: &Path| match p.components().next() {
        Some(Component::Prefix(pre)) => Some(pre.as_os_str().to_string_lossy().to_uppercase()),
        _ => None,
    };
    match (drive(path), drive(&cache_dir())) {
        (Some(a), Some(b)) => a != b,
        _ => false,
    }
}

const MAX_FILE: u64 = 600 << 20; // 이보다 큰 파일은 사본을 만들지 않음
const MAX_TOTAL: u64 = 3 << 30; // 사본 전체 한도

/// 이미 보관한 사본이 있으면 그 경로. 원본에 닿지 않으면(오프라인) 가장 최근 사본을 씁니다.
pub fn cached_copy(path: &Path, key: &str) -> Option<PathBuf> {
    let dir = cache_dir();
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if let Some((size, t)) = stamp(path) {
        let p = dir.join(format!("{key}-{size}-{t}.{ext}"));
        return p.is_file().then_some(p);
    }
    let prefix = format!("{key}-");
    fs::read_dir(&dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with(&prefix))
                && p.extension().is_some_and(|e| e.to_string_lossy() == ext)
        })
        .max_by_key(|p| fs::metadata(p).and_then(|m| m.modified()).ok())
}

/// 사본을 만든다. `bytes`가 있으면 그것을 쓰고, 없으면 원본을 복사한다.
pub fn store_copy(path: &Path, key: &str, bytes: Option<&[u8]>) {
    let Some((size, t)) = stamp(path) else { return };
    if size > MAX_FILE {
        return;
    }
    let dir = cache_dir();
    let _ = fs::create_dir_all(&dir);
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let dst = dir.join(format!("{key}-{size}-{t}.{ext}"));
    if dst.is_file() {
        return;
    }
    let tmp = dir.join(format!("{key}.{}.part", std::process::id()));
    let ok = match bytes {
        Some(b) => fs::write(&tmp, b).is_ok(),
        None => fs::copy(path, &tmp).is_ok(),
    };
    if ok && fs::rename(&tmp, &dst).is_ok() {
        // 같은 책의 옛 사본 삭제 후 전체 용량 정리
        let prefix = format!("{key}-");
        if let Ok(rd) = fs::read_dir(&dir) {
            for e in rd.flatten() {
                let p = e.path();
                if p != dst
                    && p.file_name()
                        .is_some_and(|n| n.to_string_lossy().starts_with(&prefix))
                {
                    let _ = fs::remove_file(p);
                }
            }
        }
        prune(&dir);
    } else {
        let _ = fs::remove_file(&tmp);
    }
}

fn prune(dir: &Path) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut files: Vec<(PathBuf, u64, SystemTime)> = rd
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            Some((e.path(), m.len(), m.modified().ok()?))
        })
        .collect();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    files.sort_by_key(|f| f.2);
    for (p, len, _) in files {
        if total <= MAX_TOTAL {
            break;
        }
        if fs::remove_file(&p).is_ok() {
            total -= len;
        }
    }
}

/// 사본을 방금 썼다고 표시 (오래된 것부터 지우기 위해)
pub fn touch(path: &Path) {
    if let Ok(f) = fs::OpenOptions::new().write(true).open(path) {
        let _ = f.set_modified(SystemTime::now());
    }
}

// ---------- 책 파일 읽기 (점검용 측정 포함) ----------
use std::sync::atomic::{AtomicU64, Ordering as AtOrd};
static IO_CALLS: AtomicU64 = AtomicU64::new(0);
static IO_BYTES: AtomicU64 = AtomicU64::new(0);

/// 책 파일. 평소에는 그냥 파일이고, 점검할 때는 느린 네트워크 드라이브를 흉내 냅니다.
/// EJI_IO_MS: 읽기 한 번마다 걸리는 시간(ms), EJI_IO_MBPS: 초당 읽는 양(MB).
pub struct BookFile {
    f: fs::File,
    sim: Option<(f64, f64)>,
}
pub fn open_raw(path: &Path) -> std::io::Result<BookFile> {
    let ms = std::env::var("EJI_IO_MS")
        .ok()
        .and_then(|v| v.parse::<f64>().ok());
    let bw = std::env::var("EJI_IO_MBPS")
        .ok()
        .and_then(|v| v.parse::<f64>().ok());
    let sim = (ms.is_some() || bw.is_some()).then(|| (ms.unwrap_or(0.0), bw.unwrap_or(1e9)));
    Ok(BookFile {
        f: fs::File::open(path)?,
        sim,
    })
}
impl BookFile {
    pub fn len(&self) -> u64 {
        self.f.metadata().map(|m| m.len()).unwrap_or(0)
    }
}
impl std::io::Read for BookFile {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.f.read(buf)?;
        IO_CALLS.fetch_add(1, AtOrd::Relaxed);
        IO_BYTES.fetch_add(n as u64, AtOrd::Relaxed);
        if let Some((ms, mbps)) = self.sim {
            let secs = ms / 1000.0 + n as f64 / (mbps * 1e6);
            std::thread::sleep(std::time::Duration::from_secs_f64(secs));
        }
        Ok(n)
    }
}
impl std::io::Seek for BookFile {
    fn seek(&mut self, pos: std::io::SeekFrom) -> std::io::Result<u64> {
        self.f.seek(pos)
    }
}
/// 지금까지 책 파일을 읽은 횟수와 양
pub fn io_report() -> String {
    format!(
        "읽기 {}회 · {:.1}MB",
        IO_CALLS.load(AtOrd::Relaxed),
        IO_BYTES.load(AtOrd::Relaxed) as f64 / 1048576.0
    )
}

/// 네트워크 드라이브(레이드라이브·구글 드라이브)에서는 읽기 한 번마다 서버를 오가는 시간이 큽니다.
/// 그래서 파일을 256KB 칸으로 나눠, 필요한 칸을 통째로 읽어 기억해 둡니다.
/// - 칸 번호로만 찾으므로 겹치거나 어긋날 일이 없습니다.
/// - 이어서 읽는 중이면 다음 칸들을 한 번에 같이 읽습니다(최대 16칸 = 4MB).
/// - 같은 파일을 여는 모든 읽기(화면·미리 읽기 일꾼·원본 서식 웹뷰, 다시 열기)가 칸 기억을 함께 씁니다.
///   그래서 한 번 받은 자리는 서식을 바꿔 다시 열어도 드라이브에서 다시 받지 않습니다.
/// - 최근 칸을 256개(64MB)까지 기억합니다. 기억은 가장 최근에 연 파일 하나만 둡니다.
pub struct BookReader {
    f: BookFile,
    len: u64,
    pos: u64,
    cells: Arc<Mutex<Cells>>,
    last: u64,
    run: u64,
}
/// 칸 번호 → (내용, 마지막 사용 순번)
#[derive(Default)]
struct Cells {
    map: HashMap<u64, (Vec<u8>, u64)>,
    tick: u64,
}
const CELL: u64 = 256 * 1024;
const MAX_RUN: u64 = 16;
const KEEP_CELLS: usize = 256;

/// 파일(경로·크기·수정 시각)마다 하나인 칸 기억. 파일이 바뀌었으면 새로 만듭니다.
type CellKey = (PathBuf, u64, Option<SystemTime>);
static SHARED: Mutex<Option<(CellKey, Arc<Mutex<Cells>>)>> = Mutex::new(None);
fn shared_cells(path: &Path, len: u64) -> Arc<Mutex<Cells>> {
    let mtime = fs::metadata(path).and_then(|m| m.modified()).ok();
    let key = (path.to_path_buf(), len, mtime);
    let mut g = SHARED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((k, c)) = g.as_ref() {
        if *k == key {
            return c.clone();
        }
    }
    let c = Arc::new(Mutex::new(Cells::default()));
    *g = Some((key, c.clone()));
    c
}

pub fn open_book(path: &Path) -> std::io::Result<BookReader> {
    let f = open_raw(path)?;
    let len = f.len();
    Ok(BookReader {
        f,
        len,
        pos: 0,
        cells: shared_cells(path, len),
        last: u64::MAX,
        run: 1,
    })
}
impl BookReader {
    pub fn len(&self) -> u64 {
        self.len
    }
    fn cells(&self) -> std::sync::MutexGuard<'_, Cells> {
        self.cells.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// 칸 i를 (이어 읽는 중이면 다음 칸들도 같이) 읽어 둡니다. 드라이브를 읽는 동안은 칸 기억을 잠그지 않습니다.
    fn fill(&mut self, i: u64) -> std::io::Result<()> {
        use std::io::{Read, Seek, SeekFrom};
        let cells_total = self.len.div_ceil(CELL);
        self.run = if self.last != u64::MAX && i == self.last + 1 {
            (self.run * 2).min(MAX_RUN)
        } else {
            1
        };
        let n = {
            let c = self.cells();
            let mut n = 0;
            while n < self.run && i + n < cells_total && !c.map.contains_key(&(i + n)) {
                n += 1;
            }
            n.max(1)
        };
        let start = i * CELL;
        let end = ((i + n) * CELL).min(self.len);
        let mut buf = vec![0u8; (end - start) as usize];
        let t0 = std::time::Instant::now();
        self.f.seek(SeekFrom::Start(start))?;
        let mut got = 0;
        while got < buf.len() {
            match self.f.read(&mut buf[got..]) {
                Ok(0) => break,
                Ok(k) => got += k,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        if got < buf.len() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "파일을 끝까지 읽지 못했습니다",
            ));
        }
        if std::env::var_os("EJI_IO_TRACE").is_some() {
            eprintln!(
                "[io] {:>6.1}MB 위치 {:>5}KB 읽기 {:>5} ms",
                start as f64 / 1048576.0,
                buf.len() / 1024,
                t0.elapsed().as_millis()
            );
        }
        let mut c = self.cells();
        for k in 0..n {
            let a = (k * CELL) as usize;
            let b = (((k + 1) * CELL) as usize).min(buf.len());
            c.tick += 1;
            let t = c.tick;
            c.map.insert(i + k, (buf[a..b].to_vec(), t));
        }
        while c.map.len() > KEEP_CELLS {
            let old = c
                .map
                .iter()
                .min_by_key(|(_, v)| v.1)
                .map(|(k, _)| *k)
                .unwrap();
            c.map.remove(&old);
        }
        drop(c);
        self.last = i + n - 1;
        Ok(())
    }
}
impl std::io::Read for BookReader {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        let mut done = 0;
        while done < out.len() && self.pos < self.len {
            let i = self.pos / CELL;
            if !self.cells().map.contains_key(&i) {
                self.fill(i)?;
            }
            let shared = self.cells.clone();
            let mut c = shared.lock().unwrap_or_else(|e| e.into_inner());
            c.tick += 1;
            let t = c.tick;
            // 다른 읽기가 그 사이 칸을 밀어냈으면 다시 읽습니다
            let Some(cell) = c.map.get_mut(&i) else {
                drop(c);
                self.fill(i)?;
                continue;
            };
            cell.1 = t;
            let off = (self.pos - i * CELL) as usize;
            if off >= cell.0.len() {
                break;
            }
            let n = (cell.0.len() - off).min(out.len() - done);
            out[done..done + n].copy_from_slice(&cell.0[off..off + n]);
            done += n;
            self.pos += n as u64;
        }
        Ok(done)
    }
}
impl std::io::Seek for BookReader {
    fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
        use std::io::SeekFrom;
        let p = match to {
            SeekFrom::Start(p) => p as i64,
            SeekFrom::End(d) => self.len as i64 + d,
            SeekFrom::Current(d) => self.pos as i64 + d,
        };
        if p < 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "seek",
            ));
        }
        self.pos = p as u64;
        Ok(self.pos)
    }
}

#[cfg(test)]
mod reader_test {
    use std::io::{Read, Seek, SeekFrom};
    /// 칸 읽기가 파일과 똑같은 바이트를 주는지 무작위로 확인
    #[test]
    fn same_bytes_as_file() {
        // 공개 소스만 있어도 여러 256 KiB 칸에 걸친 읽기를 확인합니다.
        let p = std::env::var_os("EJI_TEST_FILE")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::env::current_exe().expect("테스트 실행 파일 경로"));
        let all = std::fs::read(&p).unwrap();
        let len = all.len() as u64;
        let mut r = super::open_book(&p).unwrap();
        let mut x: u64 = 12345;
        let mut rnd = move || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        let mut pos = 0u64;
        for i in 0..30000 {
            pos = match i % 4 {
                0 => len - rnd() % 300_000.min(len),
                1 => pos,
                _ => rnd() % len,
            };
            let n = (rnd() % 70_000) as usize + 1;
            r.seek(SeekFrom::Start(pos)).unwrap();
            let mut buf = vec![0u8; n];
            let mut got = 0;
            loop {
                let k = r.read(&mut buf[got..]).unwrap();
                if k == 0 || got + k == n {
                    got += k;
                    break;
                }
                got += k;
            }
            assert_eq!(got, (len - pos).min(n as u64) as usize, "길이 {pos} {n}");
            assert!(
                buf[..got] == all[pos as usize..pos as usize + got],
                "내용이 다름: {pos} {n} {i}"
            );
            pos += got as u64;
            if pos >= len {
                pos = 0;
            }
        }
        eprintln!("확인한 읽기 30000번, 파일 {len}바이트");
    }
}
