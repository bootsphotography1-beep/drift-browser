//! Pages in real WebKit views, on the main thread of a process of their own.
//! Nothing is ever put on the screen, and no profile or Keychain is opened.
#![allow(dead_code, unused_imports)]

#[cfg(target_os = "macos")]
#[path = "../src/desktop/mod.rs"]
mod desktop;

fn main() {
    #[cfg(target_os = "macos")]
    if std::env::args().nth(1).as_deref() == Some("--navigation") {
        desktop::page_test::navigation();
    } else if std::env::args().nth(1).as_deref() == Some("--login-redirect") {
        desktop::page_test::login_redirect();
    } else {
        desktop::page_test::run();
    }
}
