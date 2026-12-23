# 이지 (Eji) — Windows ARM64에서 빌드·시험하기

EPUB·PDF·TXT·MD를 바로 띄워 보고 Esc로 닫는 빠른 보기. Rust + egui(eframe, wgpu)로 만든 네이티브 앱이며,
EPUB은 S 키로 원본 서식(WebView2) 보기로 바꿀 수 있습니다.

## 폴더 구성

```
eji-src/
  eji-native/             ← 앱 소스 (여기서 cargo 명령 실행)
    src/                  main.rs(화면·입력) flow.rs(EPUB/TXT 조판) view.rs(그리기) pdf.rs(PDFium)
                          web.rs(WebView2 원본 서식) store.rs(설정·파일 읽기) css.rs assoc.rs(파일 연결, Windows)
    assets/               아이콘(icons/, eji.rc), WebView2Loader-arm64.dll(llvm-mingw 빌드용), web/(reader.html·reader.js·epub.min.js)
    .cargo/config.toml    llvm-mingw 빌드의 WebView2Loader 지연 로딩 설정 (MSVC 빌드는 로더가 exe에 정적으로 들어가 dll 불필요)
    build.rs              아이콘 리소스, pdfium.dll을 exe에 넣기
  toolchain/pdfium-win/   PDFium (bin/pdfium.dll, arm64) — build.rs가 exe 안에 넣음
  testdata/               시험용 책(styled.epub, font.epub)과 큰 시험 파일 생성기(make.py)
```

> 공개 저장소에는 `toolchain/`, `testdata/`, `epub.min.js`, DLL이 들어 있지 않습니다. 외부 구성 요소는
> `scripts/prepare-assets.ps1`로 받습니다([BUILD.md](BUILD.md)). 이 문서는 개발하며 남긴 메모(측정 기록 포함)입니다.

## 1. 처음 한 번: 도구 설치 (Windows 11 ARM64)

1. **Visual Studio Build Tools 2022** — "C++를 사용한 데스크톱 개발" 작업, 구성 요소에서
   **MSVC ARM64 빌드 도구**와 **Windows 11 SDK**를 고릅니다.
2. **Rust** — https://rustup.rs 의 `rustup-init.exe`(ARM64)로 설치. 기본 대상은 `aarch64-pc-windows-msvc`.
3. (Claude Code를 쓸 경우) **Git for Windows** 설치 후 `claude` 실행.

## 2. 빌드

**"Developer PowerShell for VS 2022"** (또는 "ARM64 Native Tools Command Prompt")를 열어야
아이콘을 넣는 `rc.exe`와 링커가 PATH에 잡힙니다.

```powershell
cd eji-src\eji-native
cargo build --release
# 결과: target\release\eji.exe
```

- 일반 PowerShell에서 빌드하려면 `rc.exe` 경로를 알려 줍니다:
  `$env:EJI_RC = "C:\Program Files (x86)\Windows Kits\10\bin\10.0.xxxxx.0\arm64\rc.exe"`
- 배포용으로 이름을 바꿔 씁니다: `copy target\release\eji.exe Eji.exe`

## 3. 실행과 시간 재기

이지는 창 프로그램이라 콘솔 출력이 보이지 않습니다. 시간 기록은 **stderr를 파일로 돌려** 봅니다.

```powershell
$env:EJI_TIMING = "1"
.\target\release\eji.exe "G:\내 드라이브\Books\책.epub" 2> timing.txt
type timing.txt
```

- `[timing] 문서 표시까지 N ms` : 프로그램 시작부터 첫 화면이 준비될 때까지
- `[timing] 화면 멈춤 N ms (시작 후 M ms)` : 한 번 그리는 데 0.2초 넘게 걸린 순간(화면이 멈춘 것)

### 자동 조작 스크립트 (시험용)

```powershell
.\target\release\eji.exe 책.epub --script "wait:2000;key:next;wait:1000;shot:C:\temp\a.png;quit"
```

명령: `wait:ms` `key:<이름>` `goto:0.5`(위치 비율) `toc:n` `view:0|1|2` `shot:경로.png` `quit`
키 이름: next prev up down home end bigger smaller reset theme font invert toc help styled bar esc close open full view0 view1 view2 cycle

### 그 밖의 환경 변수

| 변수 | 뜻 |
|---|---|
| `EJI_DATA` | 설정 폴더 바꾸기 (기본 `%APPDATA%\Eji`). 시험할 때 깨끗한 상태로 |
| `EJI_PDFIUM` | 다른 pdfium.dll 쓰기 |
| `EJI_IO_MS`, `EJI_IO_MBPS` | 느린 드라이브 흉내 (읽기 한 번 지연 ms, 속도 MB/s) |
| `EJI_DEVTOOLS` | 원본 서식 웹뷰의 개발자 도구 |

## 4. 지금 풀어야 할 문제

**Windows ARM에서 파일을 열면 본문이 처음 뜨기 전에 1~2초 멈춘 듯 보인다.** (맥에서는 재현 안 됨)

- WebView2는 S 키를 누를 때만 불러오므로(지연 로딩) 처음 열 때와는 관계없을 가능성이 큼.
- 의심되는 곳:
  1. eframe/wgpu 그래픽 초기화 (DX12 어댑터·셰이더 준비) — `main.rs`의 `eframe::run_native`
  2. 글꼴 읽기 — `main.rs`의 `set_fonts` (맑은 고딕·바탕 파일을 화면 스레드에서 읽음)
  3. 첫 장 조판·그림 풀기 — EPUB은 여는 스레드에서 미리 준비함(`FlowDoc::prepare`)
- 확인 방법: `EJI_TIMING`으로 단계별 시간을 찍어 어느 단계인지 좁히기.
  필요하면 main.rs에 단계별 `eprintln!`을 추가 (프로그램 시작, 창 생성, 글꼴, 첫 프레임, 첫 본문 프레임).
- 비교 기준: 예전 SeojaeQuick(Electron)은 레이드라이브 22MB 파일을 5.89초에 열었음. 목표는 3초 이내.

### 조사 결과 (2026-12-19, Windows ARM64 + 레이드라이브 구글 드라이브)

- 앱 자체는 느리지 않음: 로컬 파일은 그래픽 초기화·글꼴·조판 포함 0.2~0.35초. 같은 파일을 두 번째 열 때도 0.2초.
- 지연은 레이드라이브가 아직 받지 않은 위치를 처음 읽을 때 생김. 요청 한 번에 1~6초(첫 요청이 가장 느림).
  받는 속도는 보통 초당 2.5~5MB. 같은 파일에 여러 위치를 동시에 요청해도 빨라지지 않음(줄 세워 처리됨).
- EPUB 처음 열기는 보통 2~3번 왕복: zip 끝(목록) → 파일 앞(container·OPF·첫 장) → 첫 화면 그림(대개 파일 뒤쪽).
  끝+앞 두 번만으로 3.5~5초라 3초 이내는 레이드라이브에서는 어려움.
- 시도했다가 효과가 없던 것:
  - 처음에 크게 읽기(끝 2MB + 앞 4MB): 중간값 0.9초 빨라 보였지만 편차가 더 커서 확인 안 됨.
  - 파일 통째로 읽기: 받는 속도가 느려 20MB만 넘어도 6~18초. 오히려 느림.
  - 첫 화면에 보일 장·그림을 여는 스레드에서 미리 준비: 화면 멈춤은 없어졌지만 왕복이 늘어 표시가 평균 0.8초 늦음 → 되돌림.
- 화면 멈춤 (고침): 화면 스레드가 아직 안 읽은 장·그림을 직접 읽어 1~5초 멈추던 것.
  이제 화면 스레드는 파일을 읽지 않음(`FlowDoc.lazy`). 안 읽은 장·그림은 `Laid::Wait`(도는 표시)로 자리만 잡고
  `doc.want`로 일꾼에게 부탁 → 도착하면(`absorb`) 그 장 조판을 지우고 다시 그림. 목차·막대로 아직 안 읽은 장에 가면
  `pending`(Frac/Toc/End)에 목표를 적어 두었다가 도착 때 자리를 맞춤. 일꾼은 가장 최근 부탁부터 처리.
  - 레이드라이브 실측 (처음 여는 EPUB 16권, 옛/새 번갈아, 열기→30%→70%→다음 3번→목차):
    옛: 멈춤 2회(4.8초, 1.4초), 표시 평균 8.4초 / 새: 멈춤 0회, 표시 평균 7.0초 (표시 시간 차이는 편차 범위).
- 읽기 기록: `$env:EJI_IO_TRACE = "1"` 이면 `[io] 위치 · 크기 · 걸린 시간`을 stderr로 찍음 (`EJI_TIMING`과 함께 쓰기).

### 빠른 보기의 책 서식 (2026-12-19)

- 예전에 빠른 보기 서식을 늘리려다 웹뷰로 간 적이 있어 속도를 먼저 잼. CSS 해석·규칙 맞추기는 서식을 끈 상태에서도
  늘 돌고 있었기 때문에 켜도 추가 비용이 거의 없음:
  - 해석(장 22개, HTML 866KB, 규칙 165개): CSS 없이 8.0ms / CSS 적용 11.6ms (책 전체, 화면에 쓰이는 건 장 하나씩)
  - 조판(문단 3364개 전부): 서식 없이 99ms / 책 서식 103ms. 작은 책들은 둘 다 0~3ms.
  - 재는 법: `$env:EJI_BENCH_EPUB="a.epub;b.epub"; cargo test --release bench_ -- --ignored --nocapture`
- 그래서 빠른 보기에서 책 서식을 기본으로 켬.
- 2026-12-20: 다시 재 봐도 끄는 쪽이 빠르지 않아(아래) 끄는 기능을 없앰. B 키·도구 막대 "책 서식"·`Settings.book_style` 삭제,
  빠른 보기는 EPUB·MD를 늘 책 서식으로 조판(`Sty.styled`는 벤치용으로만 남김). 예전 설정 파일의 `book_style`은 무시됨.
  - 조판: 큰 소설 EPUB(문단 4116개) 서식 없이 112ms / 책 서식 81ms, big22(문단 1290개) 83ms / 71ms, 작은 책들 0~6ms.
  따르는 것: 정렬(양쪽 포함)·들여쓰기·여백·글자 크기·굵게·기울임·글자색·형광펜/글자 바탕색·밑줄·취소선·위/아래 첨자·
  고정폭 글꼴·자간·번호 목록(`ol start`)·목록 기호 없음. 쪽 보기에서는 새 장과 `page-break-before`에서 새 쪽.
  이전 쪽은 앞의 쪽 나눔부터 다시 쪽을 나눠 찾음(앞뒤 쪽 경계가 같게).
- 1단계 추가 (책 31권 표본에서 쓰는 빈도 순으로 고름):
  - 글꼴 종류: 31권 중 27권이 책 안에 글꼴(9~90MB)을 넣어 두어 읽지 않음(레이드라이브에서 수 초~수십 초).
    대신 이름(kopub_bat_l, KOPUSGoB, MjL, BatangB, bal 등)으로 명조·고딕과 굵기를 짐작(`css::family`, `css::weight`, 단위 시험 있음).
    본문(장에서 글자 수가 가장 많은 글꼴)은 사용자의 F 설정을 따르고, 본문과 다른 부분만 다른 글꼴("alt")로 → `flow::relative_to_body`.
  - 줄 간격: 같은 방식으로 본문 대비 비율만 반영(0.7~1.6배). 본문은 사용자 설정 그대로.
  - 그림 크기: CSS width·max-width·height와 img의 width·height 속성. %는 담는 상자 너비 기준, 길이는 글자 크기 기준.
  - 바탕색 상자: 블록 요소의 밝은 바탕색을 문단 뒤에 칠함(첫·끝 문단은 위아래 0.6em 안쪽 여백). 어두운 상자는 흰 글자를 전제로 해서 칠하지 않음.
  - padding(위·아래 포함), page-break-after.
- egui의 양쪽 정렬은 첫 줄 들여쓰기(leading_space)를 지움(`halign_and_justify_row`가 줄을 첫 글자 기준으로 옮김).
  양쪽 정렬 문단은 들여쓰기 폭만 한 투명 글자(U+3164)를 앞에 둠. 그 전에는 양쪽 정렬 책에서 들여쓰기가 사라졌음.
- 두 쪽 보기에서 장 시작마다 새 쪽이 되면 "다음 → 이전"이 다른 묶음으로 돌아올 수 있어, 쪽 넘김 기록(`flips`, `back_flips`)으로 그대로 돌아오게 함.
- 시작 시간: 글꼴 하나(바탕 15.5MB)를 더 읽지만 문서 표시까지 중간값 384 → 411ms(편차 범위). 조판 시간은 차이 없음.
- 문단 서식 확인: `$env:EJI_DUMP="책.epub"; $env:EJI_DUMP_SEC="5"; cargo test --release dump_ -- --ignored --nocapture`
- 2단계 추가:
  - 테두리: `border`, `border-top/right/bottom/left`, `border-color`, `border-style: none`. 바탕색 상자와 같은 구조(`flow::BoxSt`)로,
    상자 안 문단마다 왼·오른 테두리를 그리고 위 테두리는 첫 문단, 아래 테두리는 끝 문단에서만 그림. 선 모양(solid 등)이 없으면 CSS처럼 테두리 없음.
    상자 왼쪽 끝은 바깥 여백(margin) 다음, 안쪽 여백(padding) 앞 → margin과 padding을 따로 해석(`Decl.pl/pr`).
  - 링크·각주: `a href`(문서 안)를 글 조각(`Run.link`)에 실음. 그린 문단 자리(`FlowView.hits`)로 누른 글자를 찾아 이동(`link_at`, `follow`),
    아직 안 읽은 장이면 `Pend::Anchor`로 도착 후 맞춤. 돌아가기 기록 `back`(Backspace, 왼쪽 아래 단추). 링크를 누르면 쪽 넘김 대신 이동.
- 검토 후 고친 것: 본문에 글꼴 지정이 없는 장에서 명조·고딕을 지정한 부분은 사용자 글꼴과 비교해 고름(`Run.fam` 2·3),
  문단이 30개 넘는 바탕색·테두리 "상자"는 쪽 배경으로 보고 그리지 않음, `href="#"`는 링크로 보지 않음. 단위 시험 `flow::tests`.
- 점검 스크립트 동작 추가: `key:clicklink`(화면의 첫 링크 누르기), `key:back`.
- 시험용 EPUB: `testdata\box.epub` (만들기: `testdata\make_box.ps1 -Out box.epub`). 테두리 제목, 테두리+바탕 상자, 왼쪽 선 인용, 점선 문단, 각주·같은 장 링크, 책 지정 글꼴·줄 간격.
- egui 양쪽 정렬은 줄에 남는 폭이 크면 글자 사이마다 1px 이상씩 벌림(공백만 벌리지 않음). 책 서식과 무관한 egui 동작이라 그대로 둠.
- 본문 글꼴에 없는 기호(◦ 등)가 네모로 나오던 것: Segoe UI Symbol을 마지막 대체 글꼴로 넣음. 고정폭 글꼴에는 본문 글꼴을 이어 붙여 한글이 나옴.

- 창 위치 기억: `Settings.win_x/win_y`(논리 픽셀, 최대화·최소화·전체화면 중에는 갱신 안 함). 시작할 때 그 자리 제목 줄이 연결된 모니터 위에 있으면(`on_screen`, MonitorFromPoint) 그 자리, 아니면 가운데(`centered`는 저장된 위치가 없을 때만 켬 — 켜 두면 위치를 덮어씀).

## 알아둘 점

- MD(Markdown, 2026-12-20): `md.rs`가 pulldown-cmark로 HTML을 만들고, EPUB 장과 같은 조판기(`flow::html_to_blocks`)에
  기본 서식(`md::CSS`: 제목 밑줄·인용 왼쪽 선·코드 바탕)과 함께 넘김(`FlowDoc::from_markdown`). 책 서식을 따르는 문서는 `FlowDoc.rich`(EPUB·MD).
  제목에 GitHub식 id를 붙여 `[링크](#제목)`과 목차(제목 1~3단계)가 됨. 표는 조판기에 칸 맞춤이 없어 한 행씩 `│`로 나눔.
  그림은 문서 기준 상대 경로를 여는 스레드에서 미리 풂(`FlowDoc.local`). 아이콘 5번 `Eji-MD.ico`(TXT 아이콘에서 글자만 바꿈), .md·.markdown 연결.
  시험 문서: `testdata\sample.md`
- 원본 서식 ↔ 빠른 보기 전환(2026-12-20): 예전에는 S 키마다 파일을 처음부터 다시 열고(칸 기억도 창마다 따로) 다시 조판해서
  레이드라이브에서 돌아올 때 10초 넘게 걸렸음. 이제 원본 서식으로 갈 때 빠른 보기를 `App.stash`에 보관했다가 돌아올 때
  원본 서식에서 보던 자리(장·장 안 비율, `FlowView::goto_section_frac`)로 옮겨 씀 → 읽기 0회.
  또 `BookReader`의 256KB 칸 기억을 같은 파일(경로·크기·수정 시각)을 여는 모든 읽기가 공유(최근 파일 하나, 64MB).
  느린 드라이브 흉내(EJI_IO_MS=1000, EJI_IO_MBPS=4, 22MB EPUB)로 잰 값: 빠른 보기로 돌아오기 약 13초 → 0.01초,
  원본 서식으로 가기 약 8초 → 2초. `[timing]` 줄에 "이번 열기 N ms"(S 키 등으로 다시 연 시점부터)를 함께 찍음.
- 읽기 기록 저장(2026-12-20): 창 여러 개가 서로 다른 책을 읽어도 기록이 지워지지 않게, 저장할 때 파일을 다시 읽어
  이 창에서 바꾼 책(`State.touched`)만 덮어씀(`State::refresh`, 잠금 파일 `eji.json.lock`).

- 처음 열 때는 늘 빠른 보기(자체 조판). S 키로 원본 서식(WebView2) ↔ 빠른 보기, 같은 자리에서 다시 엶.
- PDF는 파일을 통째로 읽어 PDFium으로 엶 (`pdf.rs`). 조각 읽기에서 데이터가 깨지는 문제가 있었기 때문.
- EPUB 빠른 보기는 256KB 칸 단위 읽기(`store.rs`의 `BookReader`) + 다음 장 미리 읽기.
  칸 읽기 검증: `$env:EJI_TEST_FILE="책.pdf"; cargo test --release reader_test -- --nocapture`
- 설정·읽던 자리: `%APPDATA%\Eji\eji.json`
- 맥에서 교차 빌드할 때는 llvm-mingw로 `--target aarch64-pc-windows-gnullvm`을 썼음 (config.toml 참고).

### 빠른 보기 여백과 글 복사 (2026-12-20)

- 여백: 위 `PAD_TOP` 18→48px(도구 막대 약 40px가 떠도 첫 줄이 안 가려짐), 좌우 `PAD_SIDE` 28→48px, 쪽 보기 아래 `PAD_BOT` 30→40px.
- 끌어서 고르기 + Ctrl+C. 고른 자리는 `FlowView.sel`(장, 문단, 글자 위치)로 문서 기준이라 넘기거나 스크롤해도 유지.
  누르기나 Esc로 풀림(고른 글이 있을 때 누르면 쪽은 넘기지 않음).
- 속도: 지난 화면에 그린 문단의 조판 결과(`hits`)에서 `Galley::cursor_from_pos`로 글자 자리만 찾고, 칠하기는 고른 문단의 줄마다
  사각형 하나. 다시 조판하지 않고, 고른 글이 없으면 하는 일이 없음.
- 클립보드: eframe을 `default-features = false`로 써서 egui의 `copy_text`가 아무 일도 하지 않음. 의존성을 늘리지 않으려고
  Win32 API(`OpenClipboard`·`SetClipboardData(CF_UNICODETEXT)`)를 직접 부름(`main.rs`의 `set_clipboard`). 줄 바꿈은 CRLF.
- 점검용 스크립트: `sel:x1,y1,x2,y2`(두 점 사이 고르기), `key:copy`.

### 정리와 가볍게 하기 (2026-12-23)

- 쓰지 않는 코드 삭제: 예전 서재·사본 보관·책갈피·QR 표시의 흔적(`store.rs`의 사본 캐시 함수들과 `Mark`, `Settings.keep_all`·`aa`,
  `Book.keep`·`marks`, `FlowDoc.cover`, `FlowView::page_text`·`row_pages`, `PdfMsg::Text`와 표지 저장, `web::Msg::Text`, `reader.js`의 `text()`).
  `store.rs`의 `#![allow(dead_code)]`도 없앰 → 이제 안 쓰는 코드는 컴파일러가 알려 줌. 예전 `eji.json`에 남은 항목은 읽을 때 무시됨.
- PDF 스레드는 요청이 없으면 그냥 잠(1.5초마다 깨어나던 것 없앰). 그린 쪽은 그 스레드에서 `egui::ColorImage`로 만들어 넘김
  (예전에는 화면 스레드가 쪽마다 투명도 곱셈 변환을 했음. PDFium 결과는 불투명이라 `from_rgba_premultiplied`로 그대로 옮김).
- 글꼴: 같은 파일은 한 번만 읽어 함께 씀(`load_font`의 `FontFiles`). 명조 모드에서 맑은 고딕(13.5MB)이 두 벌 올라가던 것 해결.
- 미리 읽기 일꾼: 넘겨준 장의 본문을 일꾼 쪽에 남기지 않음(`FlowDoc::export`가 `take`). 다시 부탁받으면 다시 읽어 풂.
- 닫을 때 저장은 `on_exit`에서 한 번만.
- 그림 메모리: 지금 장에서 앞뒤 3장보다 먼 장의 그림(텍스처·풀어 둔 그림·그 장의 조판)을 내림(`FlowView::drop_far_images`, 장이 바뀔 때만).
  돌아가면 일꾼이 그림만 다시 풀어 보냄(그래서 `pump_ahead`는 이미 읽은 장도 화면이 부탁하면 다시 부탁함).
  잰 값(2000×1500 그림이 장마다 하나인 30장 EPUB을 끝까지 넘긴 뒤 작업 집합): 428MB → 181MB.
- Windows 빌드는 DirectX 12만 넣음(`Cargo.toml`: eframe `wgpu_no_default_features` + Windows용 `wgpu`의 `dx12`). Vulkan·OpenGL 코드가 빠져
  실행 파일 20.3MB → 19.1MB. 그래서 `WGPU_BACKEND=vulkan` 같은 전환은 이제 안 됨. Windows가 아닌 대상은 wgpu 기본 그대로.
  `licenses/rust-dependencies.csv`는 `cargo metadata` 기준이라 빠진 크레이트(ash·glow 등)도 계속 적혀 있음(실제보다 넓게 적힌 것).
