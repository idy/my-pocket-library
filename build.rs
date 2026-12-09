//! Build script:
//! - With `gizlet-os`, passes `GIZLET_RAYLIB_LIB` so raylib-sys links Gizlet
//!   runtime 1's `libraylib.so`.
//! - On macOS, compiles `src/media_macos.m` (native AVFoundation playback).
//! - On Windows, compiles `src/media_windows.cpp` (native Media Foundation
//!   playback) with static CRT matching `.cargo/config.toml`.

fn main() {
    println!("cargo:rerun-if-env-changed=GIZLET_APP_VERSION");
    println!("cargo:rerun-if-env-changed=GIZLET_RAYLIB_LIB");
    println!("cargo:rerun-if-changed=src/media_macos.m");
    println!("cargo:rerun-if-changed=src/media_windows.cpp");

    if std::env::var_os("CARGO_FEATURE_GIZLET_OS").is_some() {
        if let Some(dir) = std::env::var_os("GIZLET_RAYLIB_LIB") {
            println!("cargo:rustc-link-search=native={}", dir.to_string_lossy());
        }
    }

    match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("macos") => {
            cc::Build::new()
                .file("src/media_macos.m")
                .flag("-fobjc-arc")
                .compile("shelf_media_macos");
            println!("cargo:rustc-link-lib=framework=AVFoundation");
            println!("cargo:rustc-link-lib=framework=CoreFoundation");
            println!("cargo:rustc-link-lib=framework=CoreMedia");
            println!("cargo:rustc-link-lib=framework=CoreVideo");
            println!("cargo:rustc-link-lib=framework=Foundation");
        }
        Ok("windows") => {
            cc::Build::new()
                .cpp(true)
                .static_crt(true)
                .file("src/media_windows.cpp")
                .compile("shelf_media_windows");
            for lib in ["mfplat", "mfuuid", "ole32", "oleaut32", "windowscodecs", "shlwapi", "kernel32"] {
                println!("cargo:rustc-link-lib={lib}");
            }
        }
        _ => {}
    }
}
