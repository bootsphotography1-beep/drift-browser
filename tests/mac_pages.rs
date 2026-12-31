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
    } else if std::env::args().nth(1).as_deref() == Some("--plain-http") {
        desktop::page_test::plain_http();
    } else if std::env::args().nth(1).as_deref() == Some("--site-icons") {
        desktop::page_test::site_icons();
    } else if std::env::args().nth(1).as_deref() == Some("--login-redirect") {
        desktop::page_test::login_redirect();
    } else if std::env::args().nth(1).as_deref() == Some("--sign-in-steps") {
        desktop::page_test::sign_in_steps();
    } else {
        desktop::page_test::run();
    }
}
