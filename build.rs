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
    for face in ["junicode", "junicode-italic", "mincho"] {
        embed(&format!("assets/fonts/{face}.woff2"), "font/woff2");
    }
    // Assemble the trusted document once, not at every window creation.
    let styles = concat!(
        include_str!("src/desktop/tokens.css"),
        include_str!("src/desktop/motion.css"),
        include_str!("src/desktop/screens.css"),
        include_str!("src/desktop/chrome.css"),
        include_str!("src/desktop/quiet.css"),
        include_str!("src/desktop/glass.css"),
        "/*WIDGETS_STYLE*/",
        include_str!("src/desktop/settings.css"),
        include_str!("src/desktop/passwords/ui.css"),
        include_str!("src/desktop/vault/shared.css"),
        include_str!("src/desktop/vault/prompt.css"),
        include_str!("src/desktop/vault/menu.css"),
        include_str!("src/desktop/vault/unlock.css"),
        include_str!("src/desktop/vault/screen.css"),
        include_str!("src/desktop/security.css"),
        include_str!("src/desktop/passkeys.css"),
        include_str!("src/desktop/containers.css"),
        include_str!("src/desktop/downloads.css"),
        include_str!("src/desktop/player.css"),
        include_str!("src/desktop/update/ui.css"),
        include_str!("src/desktop/tour.css"),
        include_str!("src/desktop/tiles.css")
    );
    let scripts = concat!(
        "const WIDGETS=/*WIDGETS*/;const THEMES=",
        include_str!("src/desktop/tokens.json"),
        ";const COLORS=",
        include_str!("src/desktop/containers.json"),
        ";\n",
        include_str!("src/desktop/floe-motion.js"),
        "\n",
        include_str!("src/desktop/motion.js"),
        "\n",
        include_str!("src/desktop/places.js"),
        "\n",
        include_str!("src/desktop/daylight.js"),
        "\n",
        include_str!("src/desktop/scene.js"),
        "\n",
        include_str!("src/desktop/icons.js"),
        "\n",
        include_str!("src/desktop/screens.js"),
        "\n",
        "/*WIDGETS_SCRIPT*/",
        "\n",
        include_str!("src/desktop/glass.js"),
        "\n",
        include_str!("src/desktop/sky.js"),
        "\n",
        include_str!("src/desktop/curve.js"),
        "\n",
        include_str!("src/desktop/stroke.js"),
        "\n",
        include_str!("src/desktop/dither.js"),
        "\n",
        include_str!("src/desktop/tour.js"),
        "\n",
        include_str!("src/desktop/lens.js"),
        "\n",
        include_str!("src/desktop/chrome.js"),
        "\n",
        include_str!("src/desktop/containers.js"),
        "\n",
        include_str!("src/desktop/downloads.js"),
        "\n",
        include_str!("src/desktop/menus.js"),
        "\n",
        include_str!("src/desktop/settings.js"),
        "\n",
        include_str!("src/desktop/security.js"),
        "\n",
        include_str!("src/desktop/passkeys.js"),
        "\n",
        include_str!("src/desktop/commands.js"),
        "\n",
        include_str!("src/desktop/import.js"),
        include_str!("src/desktop/passwords/ui.js"),
        "\n",
        include_str!("src/desktop/vault/shared.js"),
        "\n",
        include_str!("src/desktop/vault/prompt.js"),
        "\n",
        include_str!("src/desktop/vault/menu.js"),
        "\n",
        include_str!("src/desktop/vault/unlock.js"),
        "\n",
        include_str!("src/desktop/vault/screen.js"),
        "\n",
        include_str!("src/desktop/tabs.js"),
        "\n",
        include_str!("src/desktop/player.js"),
        "\n",
        include_str!("src/desktop/update/ui.js"),
        "\n",
        include_str!("src/desktop/layout.js"),
        "\n",
        include_str!("src/desktop/tiles.js")
    );
    // Without the feature their code isn't in the document at all, so there is
    // nothing to parse at startup.
    let (widgets, widget_styles, widget_scripts) = if cfg!(feature = "widgets") {
        (
            "true",
            include_str!("src/desktop/widgets.css"),
            concat!(
                include_str!("src/desktop/widgets.js"),
                "\n",
                include_str!("src/desktop/canvas.js")
            ),
        )
    } else {
        ("false", "", "")
    };
    // The vault is dark in both appearances. The tokens are registered colors,
    // which settle where they are declared, so it declares them once more.
    let night = include_str!("src/desktop/tokens.css").replace("\"]{", "\"] .vault{");
    html = html
        .replace("/*STYLE*/", &format!("{night}{styles}"))
        .replace("/*SCRIPT*/", scripts)
        .replace("/*WIDGETS*/", widgets)
        .replace("/*WIDGETS_STYLE*/", widget_styles)
        .replace("/*WIDGETS_SCRIPT*/", widget_scripts);
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(out.join("chrome.html"), html).unwrap();

    #[cfg(windows)]
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=assets/floe.rc");
        println!("cargo:rerun-if-changed=assets/icons/floe.ico");
        println!("cargo:rerun-if-changed=assets/icons/floe-dark.ico");
        embed_resource::compile("assets/floe.rc", embed_resource::NONE)
            .manifest_required()
            .expect("could not compile floe window icons");
    }
}
