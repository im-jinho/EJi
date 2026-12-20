# EJi 제3자 소프트웨어 고지

[MIT 라이선스](LICENSE)는 im-jinho가 권리를 가진 EJi 코드·문서·아이콘에 적용됩니다. 외부 패키지, 글꼴, 실행 라이브러리에는 각 공급자의 조건이 적용됩니다. 이 소스 저장소에는 외부 DLL, epub.js 번들, 개인 시험 문서 및 빌드한 EXE를 포함하지 않습니다.

## Rust 패키지와 글꼴

[패키지 목록](licenses/rust-dependencies.csv)은 [Cargo.lock](seojae-native/Cargo.lock)과 `cargo metadata --locked --filter-platform aarch64-pc-windows-msvc --format-version 1`에서 얻은 Windows ARM64 의존성, 버전, 라이선스 표현식과 원본 링크입니다. 빌드에만 쓰이는 패키지도 포함합니다. `OR`는 선택 가능한 조건이며 `AND`는 함께 적용되는 조건입니다.

| 기능 | 직접 의존성 | 패키지 표기 |
| --- | --- | --- |
| 화면과 창 | eframe, wry | MIT OR Apache-2.0 |
| 창 핸들 | raw-window-handle | MIT OR Apache-2.0 OR Zlib |
| 파일 선택, Windows 등록 | rfd, winreg | MIT |
| 한국어 텍스트 | encoding_rs | (Apache-2.0 OR MIT) AND BSD-3-Clause |
| 이미지와 PDF 연동 | image, pdfium-render | MIT OR Apache-2.0 |
| Markdown과 ZIP | pulldown-cmark, zip | MIT |
| 설정 저장 | serde, serde_json | MIT OR Apache-2.0 |

`epaint_default_fonts 0.38.1`은 코드 외에 별도 조건을 가진 글꼴을 포함합니다. 공급 패키지에서 가져온 [Hack](licenses/epaint_default_fonts-0.38.1/Hack-Regular.txt), [SIL Open Font License](licenses/epaint_default_fonts-0.38.1/OFL.txt), [Ubuntu Font Licence](licenses/epaint_default_fonts-0.38.1/UFL.txt), [emoji-icon-font](licenses/epaint_default_fonts-0.38.1/emoji-icon-font-mit-license.txt) 및 [egui 아이콘 설명](licenses/epaint_default_fonts-0.38.1/egui-icons.txt)을 확인하세요. 운영체제의 한글 폰트 파일은 실행 시 로컬에서 읽습니다.

## 외부 실행 구성 요소

| 구성 요소 | 출처와 적용 범위 | 배포 시 확인할 자료 |
| --- | --- | --- |
| Microsoft WebView2 Loader | © Microsoft Corporation. MSVC에서 `webview2-com-sys 0.39.1`이 정적으로 링크하는 로더입니다. | [Microsoft.Web.WebView2 1.0.3800.47 라이선스](https://www.nuget.org/packages/Microsoft.Web.WebView2/1.0.3800.47/License)의 고지, 조건 및 면책 문구. WebView2 Runtime은 사용자가 별도 설치합니다. |
| epub.js | © 2013 FuturePress. 선택 기능 준비 스크립트가 npm의 `epubjs 0.3.93`을 가져옵니다. | [프로젝트 라이선스](https://github.com/futurepress/epub.js/blob/master/license)와 `toolchain/epubjs-0.3.93/package/`의 실제 라이선스, 번들에 들어간 종속 패키지의 고지를 확인합니다. |
| PDFium | © The PDFium Authors. [Benoit Blanchon의 배포 패키지 161.0.8206.0](https://github.com/bblanchon/pdfium-binaries/releases/tag/chromium%2F8206)에서 가져옵니다. | `toolchain/pdfium-win/LICENSE`와 `toolchain/pdfium-win/licenses/` 전체를 보존합니다. 배포 패키지 자체의 MIT 문구만으로는 [PDFium 및 다른 포함 코드의 조건](https://pdfium.googlesource.com/pdfium/+/main/LICENSE)을 대체할 수 없습니다. |

## 실행 파일을 재배포할 때

1. 사용한 타깃과 기능을 기준으로 Cargo 의존성 및 실제 동봉 파일을 확인합니다. 정적 링크한 코드, 글꼴과 EXE에 넣은 파일도 포함합니다.
2. EJi의 LICENSE, 이 문서와 관련 라이선스 원문을 배포물에 함께 넣습니다. 필요한 저작권, 조건, 면책 문구, NOTICE 파일을 각 공급 패키지에서 대조하세요. 위 표와 CSV는 원문을 대신하지 않습니다.
3. 기존 외부 파일을 직접 넣었다면 실제 파일 버전과 출처를 확인합니다. 로컬에 있는 이전 파일이 준비 스크립트의 버전과 같다고 가정하지 마세요.
