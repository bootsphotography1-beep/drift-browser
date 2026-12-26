//! Cherry petal gust for window open and close.
//! Petals are CAShapeLayers on a container layer added directly to the
//! content view's layer above the WKWebView children. CALayers never
//! participate in hit testing, so the overlay is click-through by
//! construction. Core Animation composites every frame on the GPU; tick
//! only writes layer properties, which are cheap. The parent window's
//! opacity fades in over the first 420ms on open and out on close.

use objc2::rc::Retained;
use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSAppearanceCustomization, NSAppearanceName, NSAppearanceNameAqua, NSAppearanceNameDarkAqua,
    NSWindow,
};
use objc2_core_foundation::{CFRetained, CGPoint};
use objc2_core_graphics::{CGColor, CGMutablePath, CGPath};
use objc2_foundation::NSArray;
use objc2_quartz_core::{CALayer, CAShapeLayer, CATransaction, CATransform3D};
use std::time::Duration;
use tao::platform::macos::WindowExtMacOS;

/// Fraction of the gust each petal spends in flight.
const LEN: f64 = 0.62;
const COUNT: usize = 22;
/// Opening fade-in duration; the gust itself runs longer.
const FADE_IN: Duration = Duration::from_millis(420);

/// One petal's fixed flight parameters, matching the JS prototype's ranges.
struct Petal {
    layer: Retained<CAShapeLayer>,
    x: f64,
    y: f64,
    late: f64,
    size: f64,
    turn: f64,
    spin: f64,
    sway: f64,
}

/// Deterministic PRNG matching the JS prototype's seed sequence so the
/// native gust flies the same paths as the canvas original.
struct Rng(u32);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 = ((self.0 as u64 * 16807) % 2147483647) as u32;
        self.0 as f64 / 2147483647.0
    }
}

fn clamp(v: f64) -> f64 {
    v.clamp(0.0, 1.0)
}

/// Build the petal or leaf outline as an immutable CGPath, centered near
/// the origin. The curves match the canvas bezier paths in gale.js.
fn petal_path(leaf: bool) -> CFRetained<CGPath> {
    let mutable = CGMutablePath::new();
    let m: &CGMutablePath = &*mutable;
    unsafe {
        if leaf {
            CGMutablePath::move_to_point(Some(m), std::ptr::null(), 0.0, -11.0);
            CGMutablePath::add_curve_to_point(
                Some(m),
                std::ptr::null(),
                6.0,
                -5.0,
                6.0,
                5.0,
                0.0,
                11.0,
            );
            CGMutablePath::add_curve_to_point(
                Some(m),
                std::ptr::null(),
                -6.0,
                5.0,
                -6.0,
                -5.0,
                0.0,
                -11.0,
            );
        } else {
            CGMutablePath::move_to_point(Some(m), std::ptr::null(), 0.0, -7.0);
            CGMutablePath::add_curve_to_point(
                Some(m),
                std::ptr::null(),
                6.0,
                -5.0,
                6.0,
                4.0,
                0.0,
                8.0,
            );
            CGMutablePath::add_curve_to_point(
                Some(m),
                std::ptr::null(),
                -6.0,
                4.0,
                -6.0,
                -5.0,
                0.0,
                -7.0,
            );
        }
    }
    CGMutablePath::close_subpath(Some(m));
    // CGMutablePath derefs to CGPath; copy to an immutable path for the layer.
    let path_ref: &CGPath = m;
    CGPath::new_copy(Some(path_ref)).expect("CGPath copy failed")
}

/// Petal fill color, matching the JS prototype's light and dark palettes.
fn petal_color(leaf: bool, shade: f64, dark: bool) -> CFRetained<CGColor> {
    let (r, g, b): (f64, f64, f64) = match (leaf, dark, shade > 0.5) {
        (true, false, true) => (0.498, 0.604, 0.388), // #7f9a63
        (true, false, false) => (0.580, 0.671, 0.455), // #94ab74
        (true, true, _) => (0.333, 0.408, 0.290),     // #55684a
        (false, false, true) => (0.949, 0.663, 0.729), // #f2a9ba
        (false, false, false) => (0.973, 0.776, 0.816), // #f8c6d0
        (false, true, true) => (0.710, 0.400, 0.498), // #b5667f
        (false, true, false) => (0.580, 0.314, 0.416), // #94506a
    };
    CGColor::new_generic_rgb(r, g, b, 1.0)
}

pub struct Gust {
    container: Option<Retained<CALayer>>,
    petals: Vec<Petal>,
    window: Option<Retained<NSWindow>>,
    closing: bool,
    duration: Duration,
}

impl Gust {
    pub fn new(window: &tao::window::Window, closing: bool, reduced: bool) -> Self {
        let duration = if closing {
            Duration::from_millis(380)
        } else {
            Duration::from_millis(1100)
        };

        // AppKit calls require the main thread; without it the gust is inert.
        if MainThreadMarker::new().is_none() {
            return Self {
                container: None,
                petals: Vec::new(),
                window: None,
                closing,
                duration,
            };
        }

        let ns_window = unsafe { Retained::retain(window.ns_window() as *mut NSWindow) };
        let Some(ns_window) = ns_window else {
            return Self {
                container: None,
                petals: Vec::new(),
                window: None,
                closing,
                duration,
            };
        };

        // Set initial opacity; tick animates from here. On open the window
        // starts transparent and fades in; on close it starts opaque.
        ns_window.setAlphaValue(if closing { 1.0 } else { 0.0 });

        if reduced {
            return Self {
                container: None,
                petals: Vec::new(),
                window: Some(ns_window),
                closing,
                duration,
            };
        }

        let Some(content) = ns_window.contentView() else {
            return Self {
                container: None,
                petals: Vec::new(),
                window: Some(ns_window),
                closing,
                duration,
            };
        };

        // Detect dark mode from the window's effective appearance so petal
        // colors match the JS prototype's light and dark palettes.
        let dark = {
            let appearance = ns_window.effectiveAppearance();
            let dark_name: &NSAppearanceName = unsafe { NSAppearanceNameDarkAqua };
            let names = NSArray::from_slice(&[dark_name, unsafe { NSAppearanceNameAqua }]);
            appearance
                .bestMatchFromAppearancesWithNames(&names)
                .as_deref()
                == Some(dark_name)
        };

        // Ensure the content view is layer-backed, then add a container
        // layer above every WKWebView child via zPosition. CALayers never
        // receive hits, so no click-through subclass is needed.
        content.setWantsLayer(true);
        let Some(parent_layer) = content.layer() else {
            return Self {
                container: None,
                petals: Vec::new(),
                window: Some(ns_window),
                closing,
                duration,
            };
        };

        let container = CALayer::new();
        container.setZPosition(1000.0);
        container.setFrame(content.bounds());
        parent_layer.addSublayer(&container);

        // Build petals with the same deterministic sequence as the prototype.
        let mut rng = Rng(7);
        let mut petals = Vec::with_capacity(COUNT);
        for i in 0..COUNT {
            let x = rng.next();
            let y = rng.next();
            let late = rng.next();
            let size = 0.75 + rng.next() * 0.72;
            let turn = rng.next() * 6.3;
            let spin = 2.0 + rng.next() * 4.0;
            let sway = rng.next() * 6.3;
            let shade = rng.next();
            let leaf = i % 6 == 5;

            let layer = CAShapeLayer::new();
            let path = petal_path(leaf);
            layer.setPath(Some(&path));
            let color = petal_color(leaf, shade, dark);
            layer.setFillColor(Some(&color));
            layer.setOpacity(0.0);
            container.addSublayer(&layer);

            petals.push(Petal {
                layer,
                x,
                y,
                late,
                size,
                turn,
                spin,
                sway,
            });
        }

        Self {
            container: Some(container),
            petals,
            window: Some(ns_window),
            closing,
            duration,
        }
    }

    pub fn tick(&mut self, elapsed: Duration) {
        // Window opacity: fade in over the first 420ms on open, out over
        // the full duration on close. Written directly each tick so no
        // animation context or transaction is needed.
        if let Some(window) = &self.window {
            let alpha = if self.closing {
                1.0 - (elapsed.as_secs_f64() / self.duration.as_secs_f64()).min(1.0)
            } else {
                (elapsed.as_secs_f64() / FADE_IN.as_secs_f64()).min(1.0)
            };
            window.setAlphaValue(alpha);
        }

        let Some(container) = &self.container else {
            return;
        };
        let Some(window) = &self.window else {
            return;
        };
        let Some(content) = window.contentView() else {
            return;
        };

        // Track the content view's size so resizes during the gust stay
        // covered. Bounds is NSRect, which aliases CGRect.
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        container.setFrame(content.bounds());

        let v = elapsed.as_secs_f64() / self.duration.as_secs_f64();
        if v <= 0.0 || v >= 1.0 {
            for petal in &self.petals {
                petal.layer.setOpacity(0.0);
            }
            CATransaction::commit();
            return;
        }

        let bounds = content.bounds();
        let w = bounds.size.width;
        let h = bounds.size.height;
        let flipped = content.isFlipped();
        let out = self.closing;

        for petal in &self.petals {
            let delay = if out {
                clamp(petal.x * 0.8 + petal.late * 0.2)
            } else {
                petal.late
            };
            let u = clamp((v - delay * (1.0 - LEN)) / LEN);
            if u <= 0.0 || u >= 1.0 {
                petal.layer.setOpacity(0.0);
                continue;
            }

            let go = if out {
                u * u * (2.0 - u)
            } else {
                u * (1.35 - 0.35 * u)
            };
            let x = if out {
                petal.x * 1.05 - 0.12 + go * 0.5
            } else {
                -0.1 - petal.x * 0.1 + go * 1.32
            };
            let y = petal.y * 1.05 - 0.05
                + (if out { -0.05 } else { 0.08 }) * u
                + (petal.sway + u * 5.0).sin() * 0.022;
            let alpha = if out {
                clamp((u * 5.0).min((1.0 - u) * 2.6))
            } else {
                clamp((u * 9.0).min((1.0 - u) * 7.0))
            };
            let t = petal.turn + u * petal.spin;

            let px = x * w;
            let py = if flipped { y * h } else { (1.0 - y) * h };
            petal.layer.setPosition(CGPoint::new(px, py));
            petal.layer.setOpacity(alpha as f32);

            // Rotate around Z, then scale Y by the flip factor for the
            // same 3D tumble as the canvas original. CATransform3D methods
            // chain left-to-right matching canvas transform order.
            let sy = petal.size * (0.35 + 0.65 * (t * 1.3).cos().abs());
            let transform =
                CATransform3D::new_rotation(t, 0.0, 0.0, 1.0).scale(petal.size, sy, 1.0);
            petal.layer.setTransform(transform);
        }
        CATransaction::commit();
    }
}

impl Drop for Gust {
    fn drop(&mut self) {
        if let Some(container) = &self.container {
            container.removeFromSuperlayer();
        }
        // Never flash the closing window while WebKit releases its children.
        if let Some(window) = &self.window {
            window.setAlphaValue(if self.closing { 0.0 } else { 1.0 });
        }
    }
}
