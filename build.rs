use base64::prelude::*;
use std::{env, fs, path::PathBuf};

fn main() {
    // Compile a single offline chrome document. No file:// access or
    // runtime font service is needed by the trusted command surface.
    let mut html = include_str!("src/desktop/chrome.html").to_owned();
    println!("cargo:rerun-if-changed=src/desktop/chrome.html");
    let mut embed = |file: &str, mime: &str| {
        println!("cargo:rerun-if-changed={file}");
        let data = BASE64_STANDARD.encode(fs::read(file).expect("missing chrome asset"));
        html = html.replace(file, &format!("data:{mime};base64,{data}"));
    };
    for face in [
        "work-sans-medium",
        "work-sans-semibold",
        "work-sans-bold",
        "young-serif-regular",
        "floe-kanji",
    ] {
        embed(&format!("assets/fonts/{face}.woff2"), "font/woff2");
    }
    for mode in ["light", "dark"] {
        embed(
            &format!("assets/floe-mark-textured-{mode}.png"),
            "image/png",
        );
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(out.join("chrome.html"), html).unwrap();

    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=assets/floe.rc");
        println!("cargo:rerun-if-changed=assets/icons/floe.ico");
        println!("cargo:rerun-if-changed=assets/icons/floe-dark.ico");
        embed_resource::compile("assets/floe.rc", embed_resource::NONE)
            .manifest_required()
            .expect("could not compile floe window icons");
    }
}
