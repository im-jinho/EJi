# Windows ARM64 빌드와 테스트

## 개발 환경

- Windows 11 ARM64 및 Visual Studio Build Tools 2022의 C++ 데스크톱 개발 워크로드, MSVC ARM64 도구, Windows 11 SDK
- [Rustup](https://rustup.rs/)으로 설치한 Rust stable MSVC. 개발 환경에서 사용한 버전은 Rust 1.100.1입니다.
- 선택 구성 요소를 받을 때는 PowerShell과 Windows의 `tar.exe`가 필요합니다.

ARM64 개발자 PowerShell에서 `rustc -vV`의 host가 `aarch64-pc-windows-msvc`인지 확인하세요. `Get-Command rc.exe`가 실패하면 설치된 SDK의 경로를 직접 지정할 수 있습니다.

```powershell
$env:EJI_RC = 'C:\Program Files (x86)\Windows Kits\10\bin\10.0.26100.0\arm64\rc.exe'
```

## 선택 기능

저장소 루트에서 필요한 구성 요소만 준비할 수 있습니다. 준비 후 다시 빌드합니다. 빌드 과정에서 Cargo가 Rust 패키지를 내려받습니다.

```powershell
.\scripts\prepare-assets.ps1 -Component Pdfium
.\scripts\prepare-assets.ps1 -Component Epub
```

- **PDF** — [PDFium 161.0.8206.0](https://github.com/bblanchon/pdfium-binaries/releases/tag/chromium%2F8206)의 ARM64 패키지를 받습니다. GitHub에 등록된 아카이브 해시와 DLL 해시를 확인한 뒤 고지문과 함께 `toolchain/pdfium-win`에 풉니다. `bin/pdfium.dll`이 있으면 ARM64 빌드에서 EXE에 포함됩니다. 별도로 설치하려면 검증한 ARM64 DLL을 EXE 옆에 두거나 `EJI_PDFIUM`에 파일의 절대 경로를 지정하세요.
- **EPUB 원본 서식** — npm의 [epubjs 0.3.93](https://www.npmjs.com/package/epubjs/v/0.3.93) 아카이브를 SHA-512로 확인하고 `dist/epub.min.js`를 `seojae-native/assets/web/`에 복사합니다. 런타임은 [Microsoft WebView2](https://developer.microsoft.com/microsoft-edge/webview2/)가 필요합니다. MSVC 빌드는 로더를 정적으로 링크합니다.
- 네트워크 제한이나 체크섬 불일치로 준비가 중단되면 기존 파일의 출처를 확인하세요. 자동으로 검증을 끄지 않습니다. MSVC 외의 교차 빌드는 이 배포의 검증 범위에 포함되지 않습니다.

## 빌드

```powershell
Set-Location seojae-native
cargo build --locked --release
.\target\release\eji.exe ..\README.md
```

결과 파일은 `seojae-native/target/release/eji.exe`입니다. 빌드한 앱을 다른 사람에게 전달하기 전에 [배포 고지 목록](../THIRD_PARTY_NOTICES.md)을 확인하세요.

## 테스트

아래 명령은 `seojae-native`에서 실행합니다. 일반 테스트는 외부 책이 없어도 됩니다.

```powershell
cargo fmt --all -- --check
cargo test --locked
```

별도의 큰 파일이 있으면 `EJI_TEST_FILE`을 지정해 임의 위치 읽기 결과를 대조합니다. 기본값은 테스트 실행 파일입니다. EPUB 성능 측정과 문단 덤프는 직접 준비한 문서를 사용합니다. 예시 경로를 실제 파일로 바꾸세요.

```powershell
$env:EJI_TEST_FILE = 'C:\Books\large.txt'
cargo test --locked reader_test -- --nocapture
$env:EJI_BENCH_EPUB = 'C:\Books\one.epub;C:\Books\two.epub'
$env:EJI_DUMP = 'C:\Books\one.epub'
$env:EJI_DUMP_SEC = '0'
cargo test --release --locked -- --ignored --nocapture --test-threads=1
```

앱을 시험할 때 `EJI_DATA`에 빈 임시 폴더를 지정하면 기존 읽기 기록과 분리됩니다. 파일 연결 등록은 별개입니다. `EJI_TIMING=1`은 시작 시간을, `EJI_IO_TRACE=1`은 파일 읽기 정보를 표준 오류로 보냅니다. 공유 전 경로와 문서명을 가리세요.
