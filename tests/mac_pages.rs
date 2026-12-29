//! Pages in real WebKit views, on the main thread of a process of their own.
//! Nothing is ever put on the screen, and no profile or Keychain is opened.
#![allow(dead_code, unused_imports)]

#[cfg(target_os = "macos")]
#[path = "../src/desktop/mod.rs"]
mod desktop;

fn main() {
    #[cfg(target_os = "macos")]
    desktop::page_test::run();
}
