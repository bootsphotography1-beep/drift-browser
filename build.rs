use base64::prelude::*;
use std::{env, fs, path::PathBuf};

fn main() {
    // The trusted chrome is an in-memory document. Embed the four small
    // derivatives at build time so it never needs network or file access.
    let mut html = include_str!("src/desktop/chrome.html").to_owned();
    println!("cargo:rerun-if-changed=src/desktop/chrome.html");
    for name in ["mark", "mark-dark", "logo", "logo-dark"] {
        let file = format!("assets/floe-{name}-ui.png");
        println!("cargo:rerun-if-changed={file}");
        let data = BASE64_STANDARD.encode(fs::read(&file).expect("missing floe artwork"));
        html = html.replace(&file, &format!("data:image/png;base64,{data}"));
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
