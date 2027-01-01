//! Finds the icon of a site, downloads it and draws it anew.
//!
//! What a page links to and what a server sends are not trusted. Addresses are
//! checked before every request, redirects included. Requests carry no cookies,
//! no referrer and nothing of the page's address. The chrome is only ever given
//! a small PNG that was made here, never the bytes of a site.
#[cfg(any(target_os = "macos", test))]
pub use search::*;

/// Far above any real icon, also one with many sizes in it.
pub const LIMIT: usize = 1024 * 1024;
/// A drawing of this length is no icon, and could take long to draw.
const DRAWING: usize = 256 * 1024;
/// Sharp at 16 points on every display, and on the larger pinned tiles.
const SIDE: u32 = 64;

/// The picture in `bytes` as a PNG of at most 64 pixels a side. Servers often
/// mislabel icons, so the bytes decide. An error page is no icon, and neither is
/// a picture with nothing on it.
pub fn picture(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.len() > LIMIT {
        return None;
    }
    let image = match drawing(bytes) {
        Some(text) => draw(text.to_owned())?,
        None => raster(bytes)?,
    };
    if image.pixels().all(|p| p.0[3] == 0) {
        return None;
    }
    let mut png = std::io::Cursor::new(Vec::new());
    image.write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some(png.into_inner())
}

fn raster(bytes: &[u8]) -> Option<image::RgbaImage> {
    use image::{imageops::FilterType, ImageFormat::*, ImageReader, Limits};
    let format = image::guess_format(bytes).ok()?;
    if !matches!(format, Png | Ico | Gif | Jpeg | WebP | Bmp) {
        return None;
    }
    let decode = |bytes, format| {
        let mut limits = Limits::default();
        limits.max_image_width = Some(4096);
        limits.max_image_height = Some(4096);
        limits.max_alloc = Some(80 * 1024 * 1024);
        let mut reader = ImageReader::with_format(std::io::Cursor::new(bytes), format);
        reader.limits(limits);
        reader.decode().ok()
    };
    let image = match decode(bytes, format) {
        // The decoder for ICO only takes a PNG in it that has an alpha channel.
        None if format == Ico => decode(inner_png(bytes)?, Png)?,
        image => image?,
    };
    // A small icon stays as it is. The display enlarges it as well as this could.
    Some(if image.width().max(image.height()) > SIDE {
        image.resize(SIDE, SIDE, FilterType::Lanczos3).into_rgba8()
    } else {
        image.into_rgba8()
    })
}

/// The largest PNG in an ICO file.
fn inner_png(ico: &[u8]) -> Option<&[u8]> {
    let number =
        |at: usize| Some(u32::from_le_bytes(ico.get(at..at + 4)?.try_into().ok()?) as usize);
    let count = usize::from(u16::from_le_bytes([*ico.get(4)?, *ico.get(5)?]));
    (0..count)
        .map_while(|i| {
            let entry = 6 + i * 16;
            // 256 does not fit in a byte and is written as 0.
            let width = ico.get(entry)?.wrapping_sub(1);
            Some((width, number(entry + 8)?, number(entry + 12)?))
        })
        .filter_map(|(width, length, start)| {
            let png = ico.get(start..start.checked_add(length)?)?;
            png.starts_with(b"\x89PNG").then_some((width, png))
        })
        .max_by_key(|(width, _)| *width)
        .map(|(_, png)| png)
}

fn drawing(bytes: &[u8]) -> Option<&str> {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]).to_ascii_lowercase();
    if !head.contains("<svg") || head.contains("<html") {
        return None;
    }
    std::str::from_utf8(bytes).ok()
}

/// What makes a short drawing take long: entities and copies that multiply, and
/// noise with as many octaves as it likes.
fn heavy(text: &str) -> bool {
    text.len() > DRAWING
        || text.contains("<!ENTITY")
        || text.contains("feTurbulence")
        || text.matches("use").count() > 64
}

/// Draws an SVG. Nothing in it runs or is fetched: there is no script engine, no
/// text, and both kinds of links to pictures lead nowhere.
fn draw(text: String) -> Option<image::RgbaImage> {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc,
    };
    /// Drawings that never came to an end. A few of them are enough.
    static STUCK: AtomicUsize = AtomicUsize::new(0);
    if heavy(&text) || STUCK.load(Ordering::Relaxed) >= 2 {
        return None;
    }
    let (tell, drawn) = mpsc::channel();
    std::thread::Builder::new()
        .stack_size(8 * 1024 * 1024)
        .spawn(move || {
            let _ = tell.send(render(&text));
        })
        .ok()?;
    match drawn.recv_timeout(std::time::Duration::from_secs(3)) {
        Ok(image) => image,
        Err(mpsc::RecvTimeoutError::Timeout) => {
            STUCK.fetch_add(1, Ordering::Relaxed);
            None
        }
        Err(mpsc::RecvTimeoutError::Disconnected) => None,
    }
}

fn render(text: &str) -> Option<image::RgbaImage> {
    use resvg::{
        tiny_skia::{Pixmap, Transform},
        usvg::{ImageHrefResolver, Options, Resolvers, Tree},
    };
    let options = Options {
        // Every level takes room on the stack.
        max_depth: 128,
        ..Options::default()
    };
    // By itself the crate would open files of this computer.
    let nowhere = Resolvers {
        image_href: ImageHrefResolver {
            resolve_data: Box::new(|_, _, _, _| None),
            resolve_string: Box::new(|_, _, _| None),
        },
    };
    // Icons that adapt to dark mode are often colored this way, and the crate does
    // not know the word. It skips what is for dark mode only.
    let text = text.replace("svg:root", "svg").replace(":root", "svg");
    let tree = Tree::from_str(&text, &options, &nowhere).ok()?;
    let (width, height) = (tree.size().width(), tree.size().height());
    let side = SIDE as f32;
    let scale = side / width.max(height);
    if !scale.is_finite() || scale <= 0. {
        return None;
    }
    let mut map = Pixmap::new(SIDE, SIDE)?;
    let place = Transform::from_scale(scale, scale)
        .post_translate((side - width * scale) / 2., (side - height * scale) / 2.);
    resvg::render(&tree, place, &mut map.as_mut());
    let pixels = map.pixels().iter().flat_map(|p| {
        let p = p.demultiply();
        [p.red(), p.green(), p.blue(), p.alpha()]
    });
    image::RgbaImage::from_raw(SIDE, SIDE, pixels.collect())
}

/// WebView2 finds icons by itself. WebKit has no word for them.
#[cfg(any(target_os = "macos", test))]
mod search {
    use super::{picture, LIMIT};
    use crate::desktop::Url;
    use floe::address::permitted;
    use std::{
        collections::{HashMap, VecDeque},
        hash::Hash,
        sync::Mutex,
        time::{Duration, Instant},
    };

    /// What a page may say about its icons, in letters.
    pub const WORDS: usize = 2 * LIMIT;
    const HOPS: usize = 5;
    const PATIENCE: Duration = Duration::from_secs(25);

    #[derive(Debug, PartialEq)]
    pub enum Source {
        /// It is written into the page.
        Here(Vec<u8>),
        There(Url),
    }

    #[derive(Debug, PartialEq)]
    pub enum Outcome {
        Found(Vec<u8>),
        /// The site was asked and has none.
        Nothing,
        /// It could not be asked. This says nothing about the site.
        Unsure,
    }

    pub struct Reply {
        pub status: u16,
        pub to: Option<String>,
        pub bytes: Vec<u8>,
    }

    /// Whether the page of `site` can have floe ask for `url`. Anything of its own
    /// site, and otherwise only what is public and encrypted: a page must not reach
    /// into the network of whoever reads it.
    fn within_reach(site: &Url, url: &Url) -> bool {
        if !permitted(url) {
            return false;
        }
        if url.origin() == site.origin() {
            return true;
        }
        let Some(url::Host::Domain(name)) = url.host() else {
            return false;
        };
        let name = name.trim_end_matches('.');
        url.scheme() == "https"
            && name.contains('.')
            && ![".local", ".localhost", ".internal", ".lan", ".home.arpa"]
                .iter()
                .any(|end| name.ends_with(end))
    }

    /// Best first: a drawing, then the smallest picture that is sharp on a Retina
    /// display, then one of unknown size, the icon for a home screen, and last what
    /// is known to be small.
    fn rank(rel: &str, sizes: &str, kind: &str, href: &str) -> (u8, u32) {
        let size = (sizes.split_ascii_whitespace())
            .filter_map(|s| s.split(['x', 'X']).next()?.parse::<u32>().ok())
            .max();
        let path = href.split(['?', '#']).next().unwrap_or_default();
        if rel.to_ascii_lowercase().contains("apple-touch-icon") {
            (3, 0)
        } else if kind.eq_ignore_ascii_case("image/svg+xml")
            || href.starts_with("data:image/svg+xml")
            || path.to_ascii_lowercase().ends_with(".svg")
        {
            (0, 0)
        } else {
            match size {
                Some(size) if size >= 32 => (1, size),
                Some(size) => (4, 32 - size),
                None => (2, 0),
            }
        }
    }

    fn written(href: &str) -> Option<Vec<u8>> {
        use base64::prelude::*;
        let (head, data) = href.strip_prefix("data:")?.split_once(',')?;
        let data: Vec<u8> = percent(data);
        if !head.to_ascii_lowercase().ends_with(";base64") {
            return Some(data);
        }
        let data: Vec<u8> = (data.into_iter())
            .filter(|b| !b.is_ascii_whitespace())
            .collect();
        BASE64_STANDARD
            .decode(&data)
            .or_else(|_| BASE64_STANDARD_NO_PAD.decode(&data))
            .ok()
    }

    fn percent(text: &str) -> Vec<u8> {
        let hex = |b: u8| char::from(b).to_digit(16).map(|d| d as u8);
        let (bytes, mut out, mut i) = (text.as_bytes(), Vec::with_capacity(text.len()), 0);
        while i < bytes.len() {
            let pair = (bytes[i] == b'%')
                .then(|| Some((hex(*bytes.get(i + 1)?)?, hex(*bytes.get(i + 2)?)?)))
                .flatten();
            match pair {
                Some((high, low)) => out.push(high << 4 | low),
                None => out.push(bytes[i]),
            }
            i += if pair.is_some() { 3 } else { 1 };
        }
        out
    }

    /// Where to look for the icon of `site`, best first. `said` is what
    /// `favicon.js` read from the page: address, relation, sizes and type of each
    /// link. `/favicon.ico` always comes last.
    pub fn sources(site: &Url, said: &str) -> Vec<Source> {
        if !permitted(site) || said.len() > WORDS {
            return vec![];
        }
        let mut links: Vec<[String; 4]> = serde_json::from_str(said).unwrap_or_default();
        // Of two that are as good, the later one counts.
        links.reverse();
        links.sort_by_key(|[href, rel, sizes, kind]| rank(rel, sizes, kind, href));
        let mut found = Vec::new();
        for [href, ..] in &links {
            let source = if href.starts_with("data:") {
                written(href).map(Source::Here)
            } else {
                Url::parse(href)
                    .ok()
                    .filter(|url| within_reach(site, url))
                    .map(Source::There)
            };
            if let Some(source) = source.filter(|source| !found.contains(source)) {
                found.push(source);
            }
            if found.len() == 5 {
                break;
            }
        }
        if let Ok(usual) = site.join("/favicon.ico") {
            let usual = Source::There(usual);
            if !found.contains(&usual) {
                found.push(usual);
            }
        }
        found
    }

    /// The first source that is a picture.
    pub fn find(site: &Url, sources: &[Source], get: impl Fn(&Url) -> Option<Reply>) -> Outcome {
        let mut sure = true;
        for source in sources {
            let bytes = match source {
                Source::Here(bytes) => Ok(Some(bytes.clone())),
                Source::There(url) => follow(site, url.clone(), &get),
            };
            match bytes {
                Ok(Some(bytes)) => {
                    if let Some(png) = picture(&bytes) {
                        return Outcome::Found(png);
                    }
                }
                Ok(None) => {}
                Err(()) => sure = false,
            }
        }
        if sure {
            Outcome::Nothing
        } else {
            Outcome::Unsure
        }
    }

    /// What is at `url`, or nothing if the site says so. An error if there was no
    /// real answer.
    fn follow(
        site: &Url,
        mut url: Url,
        get: impl Fn(&Url) -> Option<Reply>,
    ) -> Result<Option<Vec<u8>>, ()> {
        for _ in 0..=HOPS {
            let reply = get(&url).ok_or(())?;
            match reply.status {
                200 => return Ok(Some(reply.bytes)),
                301 | 302 | 303 | 307 | 308 => {
                    let next = reply.to.and_then(|to| url.join(&to).ok());
                    match next.filter(|next| within_reach(site, next)) {
                        Some(next) => url = next,
                        None => return Ok(None),
                    }
                }
                204 | 404 | 410 => return Ok(None),
                _ => return Err(()),
            }
        }
        Ok(None)
    }

    fn agent(plain: bool) -> ureq::Agent {
        use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
        ureq::Agent::config_builder()
            .tls_config(
                TlsConfig::builder()
                    .provider(TlsProvider::NativeTls)
                    .root_certs(RootCerts::PlatformVerifier)
                    .use_sni(true)
                    .disable_verification(false)
                    .build(),
            )
            // Only a server on this computer can do without.
            .https_only(!plain)
            // `follow` looks at every step.
            .max_redirects(0)
            .save_redirect_history(false)
            .timeout_connect(Some(Duration::from_secs(8)))
            .timeout_global(Some(Duration::from_secs(12)))
            .http_status_as_error(false)
            .build()
            .into()
    }

    /// Look for the icon over the network. `browser` is the user agent of the
    /// pages, because some servers turn away what they do not know.
    pub fn search(site: &Url, sources: &[Source], browser: &str) -> Outcome {
        // One agent for each search, so nothing connects two containers.
        let agent = agent(site.scheme() == "http");
        let end = Instant::now() + PATIENCE;
        let get = |url: &Url| {
            if Instant::now() >= end {
                return None;
            }
            let mut reply = agent
                .get(url.as_str())
                .header("User-Agent", browser)
                .header("Accept", "image/svg+xml,image/png,image/*;q=0.8,*/*;q=0.5")
                .call()
                .ok()?;
            let to = reply.headers().get("location");
            let to = to.and_then(|to| to.to_str().ok()).map(str::to_owned);
            let status = reply.status().as_u16();
            let bytes = if status == 200 {
                let body = reply.body_mut().with_config().limit(LIMIT as u64);
                match body.read_to_vec() {
                    Ok(bytes) => bytes,
                    // Too long to be an icon, which is an answer.
                    Err(ureq::Error::BodyExceedsLimit(_)) => vec![],
                    Err(_) => return None,
                }
            } else {
                vec![]
            };
            Some(Reply { status, to, bytes })
        };
        let first = find(site, sources, get);
        if first != Outcome::Unsure {
            return first;
        }
        // A connection that broke off, or a computer that is just waking up.
        std::thread::sleep(Duration::from_secs(2));
        find(site, sources, get)
    }

    type Job = Box<dyn FnOnce() -> Outcome + Send>;
    type Tell = Box<dyn FnOnce(Option<Vec<u8>>) + Send>;

    /// Searches wait for their turn. None is ever dropped, except for a newer one
    /// of the same tab.
    pub struct Queue<K>(Mutex<State<K>>);

    struct State<K> {
        waiting: VecDeque<(K, u64, Job, Tell)>,
        /// The newest search of a tab. An older one has nothing more to say.
        latest: Option<HashMap<K, u64>>,
        count: u64,
        workers: usize,
    }

    impl<K: Copy + Eq + Hash + Send + 'static> Queue<K> {
        pub const fn new() -> Self {
            Self(Mutex::new(State {
                waiting: VecDeque::new(),
                latest: None,
                count: 0,
                workers: 0,
            }))
        }

        /// `tell` hears the icon, or that there is none. If the site could not be
        /// asked it hears nothing, and what is known about it stays.
        pub fn ask(&'static self, key: K, job: Job, tell: Tell) {
            let mut state = self.0.lock().unwrap();
            state.count += 1;
            let number = state.count;
            state.latest.get_or_insert_default().insert(key, number);
            state.waiting.retain(|(other, ..)| *other != key);
            state.waiting.push_back((key, number, job, tell));
            if state.workers < 6 {
                state.workers += 1;
                std::thread::spawn(move || self.work());
            }
        }

        fn work(&self) {
            loop {
                let mut state = self.0.lock().unwrap();
                let Some((key, number, job, tell)) = state.waiting.pop_front() else {
                    state.workers -= 1;
                    return;
                };
                drop(state);
                // A decoder that gives up must not take the queue with it.
                let job = std::panic::AssertUnwindSafe(job);
                let outcome = std::panic::catch_unwind(job).unwrap_or(Outcome::Unsure);
                let mut state = self.0.lock().unwrap();
                let latest = state.latest.get_or_insert_default();
                if latest.get(&key) != Some(&number) {
                    continue;
                }
                latest.remove(&key);
                match outcome {
                    Outcome::Found(png) => tell(Some(png)),
                    Outcome::Nothing => tell(None),
                    Outcome::Unsure => {}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::Url;
    use std::{cell::RefCell, collections::HashMap};

    const YOUTUBE: &[u8] = include_bytes!("../../assets/sites/youtube.png");
    const DOT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><circle cx="8" cy="8" r="8" fill="#e33"/></svg>"##;

    fn site(url: &str) -> Url {
        Url::parse(url).unwrap()
    }

    fn sized(bytes: &[u8]) -> Option<(u32, u32)> {
        let png = picture(bytes)?;
        assert!(png.starts_with(b"\x89PNG"), "always drawn anew");
        let image = image::load_from_memory(&png).unwrap();
        Some((image.width(), image.height()))
    }

    fn encoded(side: u32, format: image::ImageFormat) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        let image = image::RgbaImage::from_pixel(side, side, image::Rgba([200, 30, 30, 255]));
        image::DynamicImage::from(image)
            .into_rgb8()
            .write_to(&mut out, format)
            .unwrap();
        out.into_inner()
    }

    fn addresses(site: &Url, said: &str) -> Vec<String> {
        (sources(site, said).into_iter())
            .map(|source| match source {
                Source::There(url) => url.into(),
                Source::Here(bytes) => format!("{} bytes", bytes.len()),
            })
            .collect()
    }

    /// A made-up web. What is not in it cannot be reached.
    fn look(from: &str, said: &str, web: &[(&str, u16, &str, &[u8])]) -> (Outcome, Vec<String>) {
        let web: HashMap<_, _> = web
            .iter()
            .map(|(url, s, to, b)| (*url, (*s, *to, *b)))
            .collect();
        let asked = RefCell::new(vec![]);
        let site = site(from);
        let outcome = find(&site, &sources(&site, said), |url| {
            asked.borrow_mut().push(url.to_string());
            let (status, to, bytes) = web.get(url.as_str())?;
            Some(Reply {
                status: *status,
                to: (!to.is_empty()).then(|| to.to_string()),
                bytes: bytes.to_vec(),
            })
        });
        (outcome, asked.into_inner())
    }

    #[test]
    fn every_usual_kind_of_picture_becomes_a_small_png() {
        use image::ImageFormat::*;
        assert_eq!(sized(&encoded(16, Png)), Some((16, 16)), "never enlarged");
        assert_eq!(
            sized(&encoded(32, Ico)),
            Some((32, 32)),
            "PNG without alpha"
        );
        // The usual kind, which has an alpha channel.
        let mut ico = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(48, 48, image::Rgba([1, 2, 3, 200]))
            .write_to(&mut ico, Ico)
            .unwrap();
        assert_eq!(sized(ico.get_ref()), Some((48, 48)));
        // What an ICO says about its parts may be wrong.
        let mut lies = encoded(32, Ico);
        lies[18..22].copy_from_slice(&[0xff; 4]);
        assert_eq!(sized(&lies), None);
        for format in [Png, Gif, Jpeg, WebP, Bmp] {
            assert_eq!(sized(&encoded(180, format)), Some((64, 64)), "{format:?}");
        }
        assert!(sized(YOUTUBE).is_some());
        assert_eq!(sized(DOT.as_bytes()), Some((64, 64)), "sharp at any size");
        let wide = DOT.replace("0 0 16 16", "0 0 32 16");
        assert_eq!(sized(wide.as_bytes()), Some((64, 64)), "never stretched");
    }

    #[test]
    fn what_is_no_picture_is_no_icon() {
        for bytes in [
            &b""[..],
            b"not found",
            b"<!doctype html><HTML><svg>",
            b"\x89PNG\r\n\x1a\nbroken",
            &[0, 0, 1, 0, 1, 0],
            &vec![0x89; LIMIT + 1],
        ] {
            assert!(picture(bytes).is_none());
        }
        // One empty pixel stands in for an icon on some sites.
        let mut clear = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(1, 1)
            .write_to(&mut clear, image::ImageFormat::Png)
            .unwrap();
        assert!(picture(clear.get_ref()).is_none());
        // Small to send, but not to unpack.
        assert!(picture(&encoded(5000, image::ImageFormat::Png)).is_none());
    }

    #[test]
    fn a_drawing_that_adapts_to_dark_mode_has_its_color_for_day() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none"><style>
            :root { fill: #102030 }
            @media (prefers-color-scheme: dark) { :root { fill: #fff } }
        </style><path d="M0 0h16v16H0z"/></svg>"##;
        let png = picture(svg.as_bytes()).unwrap();
        let image = image::load_from_memory(&png).unwrap().into_rgba8();
        assert_eq!(image.get_pixel(32, 32).0, [0x10, 0x20, 0x30, 255]);
    }

    #[test]
    fn a_drawing_runs_nothing_and_fetches_nothing() {
        let file = std::env::temp_dir().join(format!("floe-icon-{}.png", std::process::id()));
        std::fs::write(&file, encoded(32, image::ImageFormat::Png)).unwrap();
        let svg = |inner: &str| {
            format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 16 16">{inner}</svg>"#
            )
        };
        let path = file.to_string_lossy().replace('\\', "/");
        for inner in [
            format!(r#"<image href="{path}" width="16" height="16"/>"#),
            format!(r#"<image href="file:///{path}" width="16" height="16"/>"#),
            r#"<image href="https://track.test/a.png" width="16" height="16"/>"#.into(),
            "<script>while(1){}</script>".into(),
            "<foreignObject><iframe src='https://a.test'/></foreignObject>".into(),
        ] {
            assert!(picture(svg(&inner).as_bytes()).is_none(), "{inner}");
        }
        std::fs::remove_file(file).unwrap();
        // The rest of such a drawing is still drawn, without a trace of the script.
        let mixed = svg("<script>evil()</script><rect width='16' height='16' fill='red'/>");
        let png = picture(mixed.as_bytes()).unwrap();
        assert!(!png.windows(4).any(|w| w == b"evil"));
    }

    #[test]
    fn a_drawing_that_multiplies_itself_is_refused_at_once() {
        let start = std::time::Instant::now();
        let mut uses = String::from("<g id='a0'><rect width='1' height='1'/></g>");
        for i in 1..40 {
            let copy = format!("<use href='#a{}'/>", i - 1).repeat(2);
            uses += &format!("<g id='a{i}'>{copy}</g>");
        }
        let bomb = |inner: &str| {
            format!("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 9 9'>{inner}</svg>")
        };
        assert!(picture(bomb(&uses).as_bytes()).is_none());
        let noise = "<filter id='f'><feTurbulence numOctaves='2000000000'/></filter><rect width='9' height='9' filter='url(#f)'/>";
        assert!(picture(bomb(noise).as_bytes()).is_none());
        let deep = bomb(&("<g>".repeat(20_000) + &"</g>".repeat(20_000)));
        assert!(picture(deep.as_bytes()).is_none());
        let laughs = "<!DOCTYPE svg [<!ENTITY a 'aaaaaaaa'>]><svg xmlns='http://www.w3.org/2000/svg'>&a;</svg>";
        assert!(picture(laughs.as_bytes()).is_none());
        assert!(start.elapsed().as_secs() < 1);
    }

    #[test]
    fn the_sharpest_link_comes_first_and_the_usual_place_last() {
        let page = site("https://a.test/");
        let said = r#"[
            ["https://a.test/16.png","icon","16x16","image/png"],
            ["https://a.test/touch.png","apple-touch-icon","180x180",""],
            ["https://a.test/some.ico","shortcut icon","",""],
            ["https://a.test/192.png","icon","192x192","image/png"],
            ["https://a.test/old.png","icon","32x32","image/png"],
            ["https://a.test/32.png","icon","16x16 32x32","image/png"],
            ["https://a.test/logo.svg?v=2","icon","any",""]
        ]"#;
        assert_eq!(
            addresses(&page, said),
            [
                "logo.svg?v=2",
                "32.png",
                "old.png",
                "192.png",
                "some.ico",
                "favicon.ico"
            ]
            .map(|name| format!("https://a.test/{name}"))
        );
        for nothing in ["", "[]", "null", "{}", "[[1]]", "[[\"x\"]]"] {
            assert_eq!(addresses(&page, nothing), ["https://a.test/favicon.ico"]);
        }
        assert!(sources(&page, &" ".repeat(WORDS + 1)).is_empty());
    }

    #[test]
    fn an_icon_can_be_written_into_the_page() {
        use base64::prelude::*;
        let page = site("https://a.test/");
        let base = format!("data:image/svg+xml;base64,{}", BASE64_STANDARD.encode(DOT));
        let plain = format!(
            "data:image/svg+xml,{}",
            DOT.replace('#', "%23").replace('<', "%3C")
        );
        for href in [base, plain] {
            let said = serde_json::json!([[href, "icon", "", ""]]).to_string();
            assert_eq!(sources(&page, &said)[0], Source::Here(DOT.into()));
        }
    }

    #[test]
    fn a_page_cannot_send_floe_into_a_private_network() {
        let page = site("https://a.test/");
        for href in [
            "http://a.test/plain.png",
            "http://127.0.0.1/x.png",
            "https://127.0.0.1/x.png",
            "https://192.168.1.1/x.png",
            "https://[::1]/x.png",
            "https://localhost/x.png",
            "https://router/x.png",
            "https://printer.local/x.png",
            "https://printer.local./x.png",
            "https://metadata.google.internal/x.png",
            "https://user:pass@b.test/x.png",
            "file:///etc/passwd",
            "blob:https://a.test/1",
            "javascript:alert(1)",
        ] {
            let said = serde_json::json!([[href, "icon", "", ""]]).to_string();
            assert_eq!(
                addresses(&page, &said),
                ["https://a.test/favicon.ico"],
                "{href}"
            );
            // Nor by sending it on from an address that is fine.
            let (outcome, asked) = look(
                "https://a.test/",
                "[]",
                &[("https://a.test/favicon.ico", 302, href, b"")],
            );
            assert_eq!(outcome, Outcome::Nothing);
            assert_eq!(asked, ["https://a.test/favicon.ico"], "{href}");
        }
        // A site without https, or no site at all, brings no icon.
        for from in [
            "http://a.test/",
            "file:///tmp/a",
            "data:,x",
            "https://u:p@a.test/",
        ] {
            assert!(sources(&site(from), "[]").is_empty(), "{from}");
        }
        // What runs on this computer has its own.
        assert_eq!(
            addresses(&site("http://localhost:3000/"), "[]"),
            ["http://localhost:3000/favicon.ico"]
        );
    }

    /// The answer of mail.google.com on December 31, 2026. No redirect was followed
    /// before, so Gmail never had an icon.
    #[test]
    fn gmail_keeps_its_icon_on_another_host() {
        let (outcome, asked) = look(
            "https://mail.google.com/",
            "[]",
            &[
                (
                    "https://mail.google.com/favicon.ico",
                    302,
                    "https://ssl.gstatic.com/ui/v1/icons/mail/images/favicon_gmail_2026_v2.ico",
                    b"",
                ),
                (
                    "https://ssl.gstatic.com/ui/v1/icons/mail/images/favicon_gmail_2026_v2.ico",
                    200,
                    "",
                    YOUTUBE,
                ),
            ],
        );
        assert!(matches!(outcome, Outcome::Found(_)));
        assert_eq!(asked.len(), 2);
    }

    #[test]
    fn a_link_that_leads_nowhere_gives_way_to_the_next() {
        let said = r#"[["https://a.test/gone.svg","icon","",""],["https://cdn.b.test/i.png","icon","32x32",""]]"#;
        let (outcome, asked) = look(
            "https://a.test/",
            said,
            &[
                (
                    "https://a.test/gone.svg",
                    200,
                    "",
                    b"<!doctype html><html>not here",
                ),
                ("https://cdn.b.test/i.png", 200, "", YOUTUBE),
            ],
        );
        assert!(matches!(outcome, Outcome::Found(_)));
        assert_eq!(
            asked,
            ["https://a.test/gone.svg", "https://cdn.b.test/i.png"]
        );
    }

    #[test]
    fn only_a_real_answer_says_that_there_is_no_icon() {
        let at = "https://a.test/favicon.ico";
        let ends = |web: &[(&str, u16, &str, &[u8])]| look("https://a.test/", "[]", web).0;
        assert_eq!(ends(&[(at, 404, "", b"")]), Outcome::Nothing);
        assert_eq!(ends(&[(at, 200, "", b"<html>")]), Outcome::Nothing);
        assert_eq!(
            ends(&[(at, 302, "/favicon.ico", b"")]),
            Outcome::Nothing,
            "in circles"
        );
        assert_eq!(ends(&[]), Outcome::Unsure, "offline");
        for status in [401, 403, 429, 500, 503] {
            assert_eq!(
                ends(&[(at, status, "", YOUTUBE)]),
                Outcome::Unsure,
                "{status}"
            );
        }
    }

    /// A server on this computer that gives one answer after another. It tells what
    /// it was asked.
    fn server(answers: Vec<Vec<u8>>) -> (Url, std::thread::JoinHandle<Vec<String>>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let site = site(&format!("http://{}/", listener.local_addr().unwrap()));
        let asked = std::thread::spawn(move || {
            (answers.into_iter())
                .map(|answer| {
                    let (mut stream, _) = listener.accept().unwrap();
                    let (mut asked, mut part) = (Vec::new(), [0; 1024]);
                    while !asked.ends_with(b"\r\n\r\n") {
                        let count = stream.read(&mut part).unwrap();
                        assert!(count > 0);
                        asked.extend(&part[..count]);
                    }
                    // The other side may hang up on an answer that is too long.
                    let _ = stream.write_all(&answer);
                    String::from_utf8(asked).unwrap().to_ascii_lowercase()
                })
                .collect()
        });
        (site, asked)
    }

    fn answer(head: &str, body: &[u8]) -> Vec<u8> {
        let length = body.len();
        let head =
            format!("HTTP/1.1 {head}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n");
        [head.as_bytes(), body].concat()
    }

    #[test]
    fn a_request_follows_the_site_and_says_nothing_about_the_reader() {
        let (site, asked) = server(vec![
            answer("404 Not Found\r\nSet-Cookie: who=me; Path=/", b"<html>"),
            answer(
                "302 Found\r\nSet-Cookie: who=me; Path=/\r\nLocation: /real.png",
                b"",
            ),
            answer("200 OK\r\nContent-Type: text/html", YOUTUBE),
        ]);
        let said = r#"[["/none.svg","icon","",""]]"#.replace("/none", &format!("{site}none"));
        let found = search(&site, &sources(&site, &said), "Browser/1");
        assert!(matches!(found, Outcome::Found(_)), "{found:?}");
        let asked = asked.join().unwrap();
        for (request, path) in asked.iter().zip(["/none.svg", "/favicon.ico", "/real.png"]) {
            assert!(request.starts_with(&format!("get {path} ")), "{request}");
            assert!(request.contains("user-agent: browser/1\r\n"));
            for word in ["cookie", "referer", "authorization", "origin"] {
                assert!(!request.contains(&format!("\n{word}:")), "{request}");
            }
        }
    }

    #[test]
    fn an_endless_answer_is_no_icon_and_a_broken_server_is_asked_again() {
        let (site, asked) = server(vec![answer("200 OK", &vec![0; LIMIT + 1])]);
        assert_eq!(search(&site, &sources(&site, "[]"), "x"), Outcome::Nothing);
        asked.join().unwrap();
        let (site, asked) = server(vec![
            answer("503 Service Unavailable", b""),
            answer("200 OK", YOUTUBE),
        ]);
        let found = search(&site, &sources(&site, "[]"), "x");
        assert!(matches!(found, Outcome::Found(_)), "{found:?}");
        assert_eq!(asked.join().unwrap().len(), 2);
        // Nobody listens there any more.
        assert_eq!(search(&site, &sources(&site, "[]"), "x"), Outcome::Unsure);
    }

    #[test]
    fn no_search_is_dropped_and_only_the_newest_of_a_tab_is_heard() {
        use std::sync::{mpsc, Arc, Barrier};
        static QUEUE: Queue<u32> = Queue::new();
        let (tell, heard) = mpsc::channel();
        let (begin, begun) = mpsc::channel();
        let gate = Arc::new(Barrier::new(7));
        let ask = |key: u32, what: &'static [u8], held: bool| {
            let (tell, begin, gate) = (tell.clone(), begin.clone(), gate.clone());
            QUEUE.ask(
                key,
                Box::new(move || {
                    if held {
                        begin.send(()).unwrap();
                        gate.wait();
                    }
                    Outcome::Found(what.into())
                }),
                Box::new(move |png| tell.send((key, png.unwrap())).unwrap()),
            );
        };
        // Six are busy, as many as there are places. Forty tabs wake up behind them.
        (0..6).for_each(|key| ask(key, b"old", true));
        // One that has not begun would be replaced and never come to the gate.
        (0..6).for_each(|_| begun.recv().unwrap());
        (0..40).for_each(|key| ask(key, b"new", false));
        gate.wait();
        let mut all: Vec<_> = (0..40)
            .map(|_| {
                heard
                    .recv_timeout(std::time::Duration::from_secs(10))
                    .unwrap()
            })
            .collect();
        all.sort();
        assert_eq!(
            all,
            (0..40)
                .map(|key| (key, b"new".to_vec()))
                .collect::<Vec<_>>()
        );
        // One that fails, or panics, says nothing and stops nobody.
        QUEUE.ask(
            1,
            Box::new(|| Outcome::Unsure),
            Box::new(|_| panic!("heard")),
        );
        QUEUE.ask(
            2,
            Box::new(|| panic!("a decoder")),
            Box::new(|_| panic!("heard")),
        );
        ask(3, b"after", false);
        assert_eq!(
            heard
                .recv_timeout(std::time::Duration::from_secs(10))
                .unwrap()
                .0,
            3
        );
    }
}
