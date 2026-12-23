<img src="eji-native/assets/icons/Eji-256.png" align="right" width="92" alt="이지 아이콘">

# EJi · 이지

한국어 · [English](#english)

Windows 11 ARM64용 전자책·문서 뷰어입니다. 파일을 창에 놓으면 읽던 위치에서 열립니다. 스크롤로 길게 읽거나 한 쪽씩, 두 쪽씩 넘길 수 있습니다.

[빌드와 테스트](docs/BUILD.md) · [기여 안내](CONTRIBUTING.md) · [외부 구성 요소](THIRD_PARTY_NOTICES.md) · [MIT](LICENSE)

## 열 수 있는 파일

| 형식 | 지원 기능 | 필요한 구성 요소 |
| --- | --- | --- |
| EPUB | 자체 조판, 목차, 각주와 내부 링크, 책 서식 | 기본 빌드 |
| TXT | UTF-8, BOM이 있는 텍스트, 한국어 CP949 | 기본 빌드 |
| Markdown | 제목, 목록, 표, 인용, 코드, 문서 내부 링크 | 기본 빌드 |
| PDF | 페이지 확대, 목차, 어두운 테마의 색 반전 | ARM64 PDFium |
| EPUB 원본 서식 | S 키로 빠른 보기와 전환 | 빌드 시 epub.js, 실행 시 WebView2 Runtime |

EPUB 빠른 보기는 필요한 장을 읽고 다음 장을 백그라운드에서 준비합니다. PDF는 문서 전체를 메모리에 올립니다. 암호가 걸린 PDF와 DRM으로 보호된 EPUB은 지원하지 않습니다.

## 시작하기

현재는 소스 배포입니다. [빌드 환경](docs/BUILD.md)을 준비한 후 ARM64용 Visual Studio 개발자 PowerShell에서 실행하세요.

```powershell
git clone https://github.com/im-jinho/EJi.git
Set-Location EJi
# PDF와 EPUB 원본 서식까지 쓰려면 다음 줄을 실행합니다.
.\scripts\prepare-assets.ps1
Set-Location eji-native
cargo build --locked --release
.\target\release\eji.exe ..\README.md
```

외부 파일 준비 단계를 건너뛰어도 EPUB 빠른 보기, TXT, Markdown을 사용할 수 있습니다. 필요한 파일이 없다면 [개별 구성 요소 설치 방법](docs/BUILD.md#선택-기능)을 확인하세요.

## 읽기와 이동

| 키 | 동작 |
| --- | --- |
| Ctrl+O · 파일 끌어놓기 | 문서 열기 |
| ← / → · Page Up / Page Down | 이전 / 다음 화면 |
| 1 · 2 · 3 | 스크롤 · 한 쪽 · 두 쪽 |
| T · Backspace | 목차 열기 · 내부 링크에서 돌아가기 |
| S | EPUB 원본 서식과 빠른 보기 전환 |
| D · F · I | 테마 변경 · 빠른 보기 글꼴 변경 · 어두운 테마에서 PDF 색 반전 |
| + · − · 0 | 글자 크기 또는 PDF 배율 조절과 초기화 |
| 드래그 후 Ctrl+C | 빠른 보기에서 선택한 글 복사 |
| F1 · F11 · Esc | 도움말 · 전체 화면 · 선택이나 창 닫기 |

## 내 PC에 남는 정보

- 문서 경로, 제목, 읽던 위치와 창 설정을 `%APPDATA%\Eji\eji.json`에 저장합니다. 로컬 캐시와 웹뷰 데이터는 기본적으로 `%LOCALAPPDATA%\Eji`에 둡니다. 앱을 닫은 뒤 해당 폴더를 삭제하면 설정과 기록도 사라집니다. `EJI_DATA`를 설정했다면 지정한 폴더를 확인하세요.
- Windows에서 실행하면 현재 사용자에게 EJi를 연결 프로그램 후보로 등록합니다. 기본 앱은 Windows 설정에서 직접 고릅니다. 제거 전 `.\eji.exe --unregister`를 실행하세요. 앱을 다시 시작하면 후보로 재등록됩니다.
- 원본 서식 보기에서는 문서에 포함된 외부 리소스를 요청할 수 있습니다. 신뢰할 수 있는 문서와 DLL을 사용하세요. 문제를 신고할 때 개인 문서나 전체 설정 파일을 첨부하지 마세요.

## 라이선스

EJi의 자체 코드·문서·앱 아이콘은 [MIT 라이선스](LICENSE)로 배포합니다. 의존성 및 선택 구성 요소의 조건은 [제3자 고지](THIRD_PARTY_NOTICES.md)를 참고하세요.

---

<a id="english"></a>

# EJi (English)

[한국어](#eji--이지) · English

An e-book and document viewer for Windows 11 on ARM64. Drop a file onto the window and it opens where you left off. Read as one long scroll, or turn one or two pages at a time.

[Build and test](docs/BUILD.md) · [Contributing](CONTRIBUTING.md) · [Third-party components](THIRD_PARTY_NOTICES.md) · [MIT](LICENSE)

The app's menus and the linked documents are in Korean.

## Supported files

| Format | Features | Requires |
| --- | --- | --- |
| EPUB | Built-in layout, table of contents, footnotes and internal links, book styles | Default build |
| TXT | UTF-8, text with a BOM, Korean CP949 | Default build |
| Markdown | Headings, lists, tables, quotes, code, links within the document | Default build |
| PDF | Page zoom, table of contents, color inversion in the dark theme | ARM64 PDFium |
| EPUB original styling | Switch to and from quick view with the S key | epub.js at build time, WebView2 Runtime at run time |

EPUB quick view reads only the chapter it needs and prepares the next one in the background. A PDF is loaded into memory as a whole. Password-protected PDFs and DRM-protected EPUBs are not supported.

## Getting started

EJi is currently distributed as source. Set up the [build environment](docs/BUILD.md), then run the following in a Visual Studio Developer PowerShell for ARM64.

```powershell
git clone https://github.com/im-jinho/EJi.git
Set-Location EJi
# Run the next line if you also want PDF and EPUB original styling.
.\scripts\prepare-assets.ps1
Set-Location eji-native
cargo build --locked --release
.\target\release\eji.exe ..\README.md
```

If you skip the asset step, EPUB quick view, TXT, and Markdown still work. If a required file is missing, see [how to install each component](docs/BUILD.md#선택-기능).

## Reading and navigation

| Key | Action |
| --- | --- |
| Ctrl+O · drag and drop a file | Open a document |
| ← / → · Page Up / Page Down | Previous / next screen |
| 1 · 2 · 3 | Scroll · one page · two pages |
| T · Backspace | Open the table of contents · go back from an internal link |
| S | Switch between EPUB original styling and quick view |
| D · F · I | Change theme · change the quick view font · invert PDF colors in the dark theme |
| + · − · 0 | Adjust and reset the text size or PDF zoom |
| Drag, then Ctrl+C | Copy the selected text in quick view |
| F1 · F11 · Esc | Help · full screen · clear the selection or close the window |

## What stays on your PC

- Document paths, titles, reading positions, and window settings are saved in `%APPDATA%\Eji\eji.json`. The local cache and web view data are kept in `%LOCALAPPDATA%\Eji` by default. Deleting these folders after closing the app removes your settings and history. If you set `EJI_DATA`, check that folder instead.
- When run on Windows, EJi registers itself for the current user as a candidate app for opening these files. You choose the default app yourself in Windows Settings. Run `.\eji.exe --unregister` before removing it. Starting the app again registers it again.
- In original styling view, a document may request external resources it refers to. Use documents and DLLs you trust. When reporting a problem, do not attach personal documents or your whole settings file.

## License

EJi's own code, documentation, and app icons are distributed under the [MIT License](LICENSE). For the terms of dependencies and optional components, see the [third-party notices](THIRD_PARTY_NOTICES.md).
