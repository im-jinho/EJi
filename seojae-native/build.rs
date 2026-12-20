// Windows용으로 빌드할 때 앱 아이콘과 파일 형식별 아이콘을 exe에 넣습니다.
// 아이콘 번호: 1 앱, 2 EPUB, 3 PDF, 4 TXT, 5 MD
use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=assets");
    println!("cargo:rerun-if-env-changed=EJI_RC");
    println!("cargo:rerun-if-env-changed=EJI_WINDRES");
    println!("cargo::rustc-check-cfg=cfg(eji_embed_epubjs)");
    if std::path::Path::new("assets/web/epub.min.js").is_file() {
        println!("cargo:rustc-cfg=eji_embed_epubjs");
    }
    println!("cargo::rustc-check-cfg=cfg(eji_embed_pdfium)");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    // pdfium.dll을 exe 안에도 넣어 둡니다. 옆에 dll이 없을 때 풀어 씁니다.
    let dll = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap())
        .join("../toolchain/pdfium-win/bin/pdfium.dll");
    // 준비 스크립트가 나중에 DLL을 설치했을 때도 다시 빌드합니다.
    if !dll.is_file() {
        println!("cargo:rerun-if-changed=../toolchain/pdfium-win/bin/pdfium.dll");
    } else if env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("aarch64")
        && let Ok(dll) = dll.canonicalize()
    {
        println!("cargo:rerun-if-changed={}", dll.display());
        println!("cargo:rustc-cfg=eji_embed_pdfium");
        println!("cargo:rustc-env=EJI_PDFIUM_DLL={}", dll.display());
    }
    // Windows PC에서 MSVC 도구로 빌드: Windows SDK의 rc.exe로 아이콘 리소스(.res)를 만듭니다.
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("eji.res");
        let tool = env::var("EJI_RC").unwrap_or_else(|_| "rc.exe".into());
        let status = Command::new(&tool)
            .current_dir("assets")
            .args(["/nologo", "/fo"])
            .arg(&out)
            .arg("eji.rc")
            .status()
            .unwrap_or_else(|e| panic!("{tool} 를 실행할 수 없습니다 (Windows SDK의 rc.exe가 PATH에 있거나 EJI_RC로 경로를 알려 주세요): {e}"));
        assert!(status.success(), "아이콘 리소스를 만들지 못했습니다");
        println!("cargo:rustc-link-arg-bins={}", out.display());
        return;
    }
    // llvm-mingw(gnullvm)로 빌드: windres로 아이콘 리소스를 만듭니다.
    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("eji_res.o");
    let tool = env::var("EJI_WINDRES").unwrap_or_else(|_| "aarch64-w64-mingw32-windres".into());
    let status = Command::new(&tool)
        .current_dir("assets")
        .args(["-i", "eji.rc", "-o"])
        .arg(&out)
        .status()
        .unwrap_or_else(|e| {
            panic!(
                "{tool} 를 실행할 수 없습니다 (llvm-mingw의 bin 폴더가 PATH에 있어야 합니다): {e}"
            )
        });
    assert!(status.success(), "아이콘 리소스를 만들지 못했습니다");
    println!("cargo:rustc-link-arg-bins={}", out.display());
}
