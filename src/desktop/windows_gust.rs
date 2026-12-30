//! One owned, input-transparent surface, shared by all petals. Only dirty
//! sprite rectangles are cleared. No desktop pixels are read.
use std::time::Duration;
use tao::platform::windows::WindowExtWindows;
use windows::{
    core::w,
    Win32::{
        Foundation::{COLORREF, HWND, POINT, RECT, SIZE},
        Graphics::Gdi::*,
        UI::WindowsAndMessaging::*,
    },
};

/// How long the window takes to come in. The petals fly on after that.
pub const FADE: Duration = Duration::from_millis(420);

struct Surface {
    hwnd: HWND,
    dc: HDC,
    dib: HBITMAP,
    stock: HGDIOBJ,
    pixels: *mut u32,
    width: i32,
    height: i32,
    dirty: Vec<(i32, i32, i32, i32)>,
    shown: bool,
}

impl Surface {
    fn new(owner: HWND) -> Option<Self> {
        // A stock static control needs no registered class or message loop.
        unsafe {
            let mut r = RECT::default();
            GetClientRect(owner, &mut r).ok()?;
            let (width, height) = (r.right, r.bottom);
            if width <= 0 || height <= 0 || i64::from(width) * i64::from(height) > 16_777_216 {
                return None;
            }
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("STATIC"),
                None,
                WS_POPUP | WS_DISABLED,
                0,
                0,
                width,
                height,
                Some(owner),
                None,
                None,
                None,
            )
            .ok()?;
            let mut surface = Self {
                hwnd,
                dc: CreateCompatibleDC(None),
                dib: Default::default(),
                stock: Default::default(),
                pixels: std::ptr::null_mut(),
                width,
                height,
                dirty: Vec::with_capacity(22),
                shown: false,
            };
            if surface.dc.is_invalid() {
                return None;
            }
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            surface.dib =
                CreateDIBSection(Some(surface.dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
                    .ok()?;
            if bits.is_null() {
                return None;
            }
            surface.stock = SelectObject(surface.dc, surface.dib.into());
            surface.pixels = bits.cast();
            surface.pixels.write_bytes(0, (width * height) as usize);
            Some(surface)
        }
    }

    fn draw(&mut self, parent: HWND, dpi: f64, closing: bool, v: f64) {
        let (w, h) = (self.width, self.height);
        // The selected top-down 32-bit DIB has exactly width*height pixels.
        // This borrow ends before the single layered-window update below.
        let pixels = unsafe { std::slice::from_raw_parts_mut(self.pixels, (w * h) as usize) };
        for (l, t, r, b) in self.dirty.drain(..) {
            for y in t..b {
                pixels[(y * w + l) as usize..(y * w + r) as usize].fill(0);
            }
        }
        let mut seed = 7u64;
        let mut rand = || {
            seed = seed * 16807 % 2147483647;
            seed as f64 / 2147483647.
        };
        for i in 0..22 {
            let (x, y, late, size, turn, spin, sway, shade) = (
                rand(),
                rand(),
                rand(),
                rand(),
                rand(),
                rand(),
                rand(),
                rand(),
            );
            let delay = if closing { 0.8 * x + 0.2 * late } else { late };
            let u = (v - delay * 0.38) / 0.62;
            if !(0.0..1.0).contains(&u) {
                continue;
            }
            let fx = if closing {
                x * 1.05 - 0.12 + 0.5 * u * u * (2. - u)
            } else {
                -0.1 - x * 0.1 + 1.32 * u * (1.35 - 0.35 * u)
            };
            let fy = y * 1.05 - 0.05
                + u * if closing { -0.05 } else { 0.08 }
                + (sway * 6.3 + u * 5.).sin() * 0.022;
            let cx = fx * f64::from(w);
            let cy = fy * f64::from(h);
            let theta = turn * 6.3 + u * (2. + spin * 4.);
            let (sin, cos) = theta.sin_cos();
            let leaf = i % 6 == 5;
            let a = dpi * (0.75 + size * 0.72) * if leaf { 10. } else { 7.5 };
            let b = a * (0.24 + 0.36 * (theta * 1.3).cos().abs());
            let alpha = if closing {
                (u * 5.).min((1. - u) * 2.6)
            } else {
                (u * 9.).min((1. - u) * 7.)
            }
            .min(1.)
                * 215.;
            let (red, green, blue) = if leaf {
                (127, 154, 99)
            } else if shade > 0.5 {
                (242, 153, 176)
            } else {
                (255, 201, 213)
            };
            let l = ((cx - a - 1.) as i32).max(0);
            let r = ((cx + a + 2.) as i32).min(w);
            let t = ((cy - a - 1.) as i32).max(0);
            let bottom = ((cy + a + 2.) as i32).min(h);
            if l >= r || t >= bottom {
                continue;
            }
            self.dirty.push((l, t, r, bottom));
            for row in t..bottom {
                let dy = f64::from(row) + 0.5 - cy;
                for col in l..r {
                    let dx = f64::from(col) + 0.5 - cx;
                    let p = (dx * cos + dy * sin) / b;
                    let q = (dy * cos - dx * sin) / a;
                    // A cleft at the tip and a tapered base, antialiased at display scale.
                    let notch = if leaf {
                        0.
                    } else {
                        (0.29 - p.abs()).max(0.) * (q - 0.45).max(0.) * 2.5
                    };
                    let d = 1. - p * p * (1. - q * 0.32) - q * q - notch;
                    if d <= 0. {
                        continue;
                    }
                    let k = (alpha * (d * b * 0.65).min(1.)) as u32;
                    pixels[(row * w + col) as usize] = (k << 24)
                        | ((red * k / 255) << 16)
                        | ((green * k / 255) << 8)
                        | (blue * k / 255);
                }
            }
        }
        let mut at = POINT::default();
        let size = SIZE { cx: w, cy: h };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        unsafe {
            if !ClientToScreen(parent, &mut at).as_bool() {
                return;
            }
            if UpdateLayeredWindow(
                self.hwnd,
                None,
                Some(&at),
                Some(&size),
                Some(self.dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
            .is_ok()
                && !self.shown
            {
                let _ = ShowWindow(self.hwnd, SW_SHOWNA);
                self.shown = true;
            }
        }
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
            if !self.stock.is_invalid() {
                SelectObject(self.dc, self.stock);
            }
            if !self.dib.is_invalid() {
                let _ = DeleteObject(self.dib.into());
            }
            if !self.dc.is_invalid() {
                let _ = DeleteDC(self.dc);
            }
        }
    }
}

pub struct Gust {
    parent: HWND,
    added_layer: bool,
    closing: bool,
    dpi: f64,
    surface: Option<Surface>,
    last: Option<u8>,
}
impl Gust {
    pub fn new(window: &tao::window::Window, closing: bool, reduced: bool) -> Self {
        let parent = HWND(window.hwnd() as _);
        let added_layer = unsafe {
            let ex = GetWindowLongPtrW(parent, GWL_EXSTYLE);
            let added = ex & WS_EX_LAYERED.0 as isize == 0;
            if added {
                SetWindowLongPtrW(parent, GWL_EXSTYLE, ex | WS_EX_LAYERED.0 as isize);
            }
            added
        };
        Self {
            parent,
            added_layer,
            closing,
            dpi: window.scale_factor(),
            surface: if reduced { None } else { Surface::new(parent) },
            last: None,
        }
    }
    pub fn tick(&mut self, elapsed: Duration) {
        let ms = elapsed.as_secs_f64() * 1000.;
        let fade = if self.closing {
            380.
        } else {
            FADE.as_secs_f64() * 1000.
        };
        let x = (ms / fade).min(1.);
        let eased = x * x * (3. - 2. * x);
        let alpha = (255. * if self.closing { 1. - eased } else { eased }) as u8;
        if self.last != Some(alpha) {
            unsafe {
                let _ = SetLayeredWindowAttributes(self.parent, COLORREF(0), alpha, LWA_ALPHA);
            }
            self.last = Some(alpha);
        }
        if let Some(overlay) = &mut self.surface {
            overlay.draw(
                self.parent,
                self.dpi,
                self.closing,
                ms / if self.closing { 380. } else { 1100. },
            );
        }
    }
}
impl Drop for Gust {
    fn drop(&mut self) {
        unsafe {
            if self.closing {
                let _ = ShowWindow(self.parent, SW_HIDE);
            }
            let _ = SetLayeredWindowAttributes(self.parent, COLORREF(0), 255, LWA_ALPHA);
            if self.added_layer {
                let current = GetWindowLongPtrW(self.parent, GWL_EXSTYLE);
                SetWindowLongPtrW(
                    self.parent,
                    GWL_EXSTYLE,
                    current & !(WS_EX_LAYERED.0 as isize),
                );
            }
        }
    }
}
