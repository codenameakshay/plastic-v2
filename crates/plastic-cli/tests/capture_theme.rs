#![cfg(target_os = "macos")]

#[path = "../../../parity/contracts/support.rs"]
mod support;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use support::{Fixture, HttpFixture, passed, png_pixels, run};

#[test]
fn system_matches_macos_appearance_in_capture_pixels() {
    let f = Fixture::new();
    let http = HttpFixture::new();
    f.write("bin/defaults", "#!/bin/bash\nset -euo pipefail\n[[ \"$*\" == 'read -g AppleInterfaceStyle' ]]\nif [[ \"$PLASTIC_THEME_TEST\" == dark ]]; then\n  printf '%s\\n' Dark\nelse\n  exit 1\nfi\n");
    fs::set_permissions(f.path("bin/defaults"), fs::Permissions::from_mode(0o755)).unwrap();
    let path = std::env::join_paths(std::iter::once(f.path("bin")).chain(
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
    )).unwrap();
    let capture = |appearance, name| {
        let url = http.expand("$url/");
        let mut cmd = f.command();
        cmd.env("PATH", &path).env("PLASTIC_THEME_TEST", appearance).args([
            "capture", &url, "--width", "128", "--height", "96",
            "--scale", "1", "--theme", "system", "--out", name,
        ]);
        passed(run(&mut cmd, None));
        let (w, h, pixels) = png_pixels(&fs::read(f.path(name)).unwrap());
        assert_eq!((w, h), (128, 96), "{name}");
        <[u8; 3]>::try_from(&pixels[..3]).unwrap()
    };
    assert_eq!(capture("light", "system-light.png"), [255, 0, 0]);
    assert_eq!(capture("dark", "system-dark.png"), [0, 0, 255]);
}
