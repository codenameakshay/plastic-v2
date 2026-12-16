use std::path::{Path, PathBuf};

fn find_headers() -> Option<Vec<PathBuf>> {
    ["/opt/homebrew/include", "/usr/local/include", "/usr/include"]
        .into_iter()
        .map(Path::new)
        .find(|inc| {
            inc.join("x264.h").is_file()
                && inc.join("libavformat/avformat.h").is_file()
                && inc.join("libavcodec/avcodec.h").is_file()
        })
        .map(|inc| vec![inc.to_path_buf()])
}

fn main() {
    println!("cargo:rustc-check-cfg=cfg(plastic_fast_h264)");
    println!("cargo:rerun-if-changed=c_shim/fast_h264.c");
    println!("cargo:rerun-if-env-changed=PLASTIC_DISABLE_FAST_H264");

    if std::env::var_os("PLASTIC_DISABLE_FAST_H264").is_some() {
        return;
    }

    // Only the headers are needed: fast_h264.c dlopens x264 and FFmpeg at runtime, so the binary
    // still launches on machines without them (or with other versions) and uses the legacy export.
    if let Some(includes) = find_headers() {
        let mut build = cc::Build::new();
        build.file("c_shim/fast_h264.c").opt_level(3);
        for inc in &includes {
            build.include(inc);
            // The shim bakes in the headers' ABI versions (libx264.<X264_BUILD>, FFmpeg majors);
            // rebuild after a library upgrade or it dlopens versions that are gone.
            for header in ["x264.h", "libavutil/version.h", "libavcodec/version_major.h", "libavformat/version_major.h"] {
                println!("cargo:rerun-if-changed={}", inc.join(header).display());
            }
        }
        build.compile("plastic_fast_h264");
        println!("cargo:rustc-cfg=plastic_fast_h264");
        if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
            println!("cargo:rustc-link-lib=dl");
        }
    }
}
