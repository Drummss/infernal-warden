//! UI tests: draw the app's views in a headless window, drive them with the kit's click
//! and key helpers, and compare what they draw with screenshots kept in the repository.
//!
//! [`Ui::new`] starts an app with the real theme, icons and fonts but no platform window,
//! so a test sees what the window would show. Elements are found by their `ElementId`
//! through [`gpui_kit::test::TestWindowExt`].
//!
//! [`Ui::assert_snapshot`] renders the window and compares it with
//! `apps/viewer/snapshots/<name>.png`. A missing screenshot is written on first run and
//! the test fails, so a new one is looked at before it is committed. When a view changes
//! on purpose, rerun with `UPDATE_SNAPSHOTS=1` to replace its screenshot. On a mismatch
//! the test writes what it drew and a diff, highlighted in red, under
//! `target/ui-snapshots/`.
//!
//! Text is shaped and drawn by cosmic-text rather than DirectWrite, so it is close to the
//! app but not identical. It draws only the Windows fonts in [`FONTS`], the families the
//! app uses, so screenshots don't depend on what else is installed. Leaving out the
//! colour emoji font also keeps symbols such as ✓ in Segoe UI Symbol: GPUI's wgpu
//! renderer fails on a colour glyph from cosmic-text, and the device it shares with every
//! test then fails them all.
//!
//! Screenshots only match on a machine with the same graphics driver, and drawing one
//! needs a graphics adapter at all. With `SKIP_SNAPSHOTS=1`, which the checks on GitHub
//! set, no renderer is made and [`Ui::assert_snapshot`] compares nothing, while
//! everything else a test does (its clicks, and what it reads of the view) still runs.

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::{
    AnyElement, AnyWindowHandle, App, AppContext as _, Context, HeadlessAppContext, IntoElement,
    ParentElement as _, PlatformTextSystem as _, Render, Styled as _, Window, WindowHandle,
    base::Root, div, px, size, test::TestWindowExt as _,
};
use image::{Rgba, RgbaImage};

use crate::{
    assets::AppAssets,
    theme::{self, color},
};

/// A channel may differ by this much before a pixel counts as changed, which absorbs
/// rounding in the GPU's blending. Any changed pixel fails the comparison: a recoloured
/// 13 px icon is a few hundred pixels, too few for a share of the window to notice.
const CHANNEL_TOLERANCE: u8 = 8;

/// The fonts text is drawn with, from the Windows fonts folder: Segoe UI, the app's type,
/// Segoe UI Symbol for symbols it lacks, and Consolas, the code font.
const FONTS: &[&str] = &[
    "segoeui.ttf",
    "segoeuib.ttf",
    "segoeuii.ttf",
    "segoeuil.ttf",
    "segoeuisl.ttf",
    "seguisb.ttf",
    "seguisym.ttf",
    "consola.ttf",
    "consolab.ttf",
];

/// A headless app with the viewer's theme and assets.
pub struct Ui {
    pub cx: HeadlessAppContext,
}

impl Ui {
    pub fn new() -> Self {
        let text_system =
            Arc::new(gpui_renderer_wgpu::CosmicTextSystem::new_without_system_fonts("Segoe UI"));
        let folder = Path::new(&std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into()))
            .join("Fonts");
        let fonts = FONTS
            .iter()
            .map(|name| {
                let path = folder.join(name);
                std::fs::read(&path)
                    .map(Cow::Owned)
                    .unwrap_or_else(|error| panic!("can't read {}: {error}", path.display()))
            })
            .collect();
        text_system
            .add_fonts(fonts)
            .expect("the Windows fonts load");
        let mut cx = HeadlessAppContext::with_platform(text_system, Arc::new(AppAssets), || {
            if skips_snapshots() {
                return Ok(None);
            }
            gpui_renderer_wgpu::WgpuHeadlessRenderer::new().map(|renderer| {
                Some(Box::new(renderer) as Box<dyn gpui_kit::PlatformHeadlessRenderer>)
            })
        });
        cx.update(|cx| {
            gpui_kit::init(cx);
            theme::apply(cx);
        });
        Self { cx }
    }

    /// Opens a `width` by `height` window showing the view `build` makes, inside the kit's
    /// root as the app's own windows are.
    pub fn open<V: Render>(
        &mut self,
        width: f32,
        height: f32,
        build: impl FnOnce(&mut Window, &mut App) -> gpui_kit::Entity<V>,
    ) -> WindowHandle<Root> {
        let window = self
            .cx
            .open_window(size(px(width), px(height)), |window, cx| {
                let view = build(window, cx);
                cx.new(|cx| Root::new(view, window, cx))
            })
            .expect("the headless window opens");
        self.settle(window.into());
        window
    }

    /// Opens a window as [`Ui::open`] does, and returns its view too, for a test to read
    /// its state.
    pub fn open_view<V: Render>(
        &mut self,
        width: f32,
        height: f32,
        build: impl FnOnce(&mut Window, &mut App) -> gpui_kit::Entity<V>,
    ) -> (AnyWindowHandle, gpui_kit::Entity<V>) {
        let built = std::rc::Rc::new(std::cell::RefCell::new(None));
        let keep = built.clone();
        let window = self.open(width, height, move |window, cx| {
            let view = build(window, cx);
            *keep.borrow_mut() = Some(view.clone());
            view
        });
        let view = built
            .borrow_mut()
            .take()
            .expect("the window built its view");
        (window.into(), view)
    }

    /// Opens a window showing what `draw` returns on the app's ground, for the parts of a
    /// view that are plain functions rather than views of their own.
    pub fn preview(
        &mut self,
        width: f32,
        height: f32,
        draw: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    ) -> WindowHandle<Root> {
        self.open(width, height, |_, cx| cx.new(|_| Preview(Box::new(draw))))
    }

    /// Runs pending work and draws a frame, so the window shows the current state.
    pub fn settle(&mut self, window: AnyWindowHandle) {
        self.cx.run_until_parked();
        self.window(window, |window, cx| window.render_frame(cx));
    }

    /// Runs `f` against the window, as a test's clicks and queries do.
    pub fn window<R>(
        &mut self,
        window: AnyWindowHandle,
        f: impl FnOnce(&mut Window, &mut App) -> R,
    ) -> R {
        self.cx
            .update_window(window, |_, window, cx| f(window, cx))
            .expect("the window is open")
    }

    /// Renders the window to an image.
    pub fn screenshot(&mut self, window: AnyWindowHandle) -> RgbaImage {
        self.settle(window);
        self.cx
            .capture_screenshot(window)
            .expect("the headless renderer draws the window")
    }

    /// Compares the window with the screenshot saved as `name`; see the module's notes.
    #[track_caller]
    pub fn assert_snapshot(&mut self, window: AnyWindowHandle, name: &str) {
        if skips_snapshots() {
            self.settle(window);
            return;
        }
        let actual = self.screenshot(window);
        let expected_path = snapshots_dir().join(format!("{name}.png"));
        let update = std::env::var_os("UPDATE_SNAPSHOTS").is_some_and(|value| value != "0");
        if update || !expected_path.exists() {
            std::fs::create_dir_all(snapshots_dir()).expect("the snapshots folder can be made");
            actual.save(&expected_path).expect("the screenshot saves");
            assert!(
                update,
                "no screenshot was saved for {name}, so this run saved one at {}. Look at it, \
                 then run the test again.",
                expected_path.display()
            );
            return;
        }
        let expected = image::open(&expected_path)
            .unwrap_or_else(|error| panic!("can't read {}: {error}", expected_path.display()))
            .to_rgba8();
        if let Some(mismatch) = compare(&expected, &actual) {
            let out = failures_dir();
            std::fs::create_dir_all(&out).expect("the failures folder can be made");
            let actual_path = out.join(format!("{name}.actual.png"));
            actual.save(&actual_path).expect("the screenshot saves");
            let mut message = format!(
                "{name} no longer matches {}: {mismatch}. It drew {}",
                expected_path.display(),
                actual_path.display()
            );
            if expected.dimensions() == actual.dimensions() {
                let diff_path = out.join(format!("{name}.diff.png"));
                diff(&expected, &actual)
                    .save(&diff_path)
                    .expect("the diff saves");
                message.push_str(&format!(
                    ", and the changes are marked in {}",
                    diff_path.display()
                ));
            }
            message.push_str(". If the change is intended, rerun with UPDATE_SNAPSHOTS=1.");
            panic!("{message}");
        }
    }
}

/// Whether this run leaves screenshots out; see the module's notes.
fn skips_snapshots() -> bool {
    std::env::var_os("SKIP_SNAPSHOTS").is_some_and(|value| value != "0")
}

/// A view that draws a closure's element, padded, in the app's colours and type.
struct Preview(Box<Draw>);

type Draw = dyn Fn(&mut Window, &mut App) -> AnyElement;

impl Render for Preview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .p(px(16.))
            .bg(color(theme::GROUND))
            .text_color(color(theme::TEXT))
            .text_size(theme::BODY)
            .child((self.0)(window, cx))
    }
}

fn snapshots_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("snapshots")
}

fn failures_dir() -> PathBuf {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("the viewer sits two folders down in the workspace");
    workspace.join("target").join("ui-snapshots")
}

fn changed(a: &Rgba<u8>, b: &Rgba<u8>) -> bool {
    a.0.iter()
        .zip(b.0.iter())
        .any(|(a, b)| a.abs_diff(*b) > CHANNEL_TOLERANCE)
}

/// Why `actual` doesn't match `expected`, if it doesn't.
fn compare(expected: &RgbaImage, actual: &RgbaImage) -> Option<String> {
    if expected.dimensions() != actual.dimensions() {
        return Some(format!(
            "it is {:?} pixels, not {:?}",
            actual.dimensions(),
            expected.dimensions()
        ));
    }
    let total = expected.pixels().len();
    let different = expected
        .pixels()
        .zip(actual.pixels())
        .filter(|(a, b)| changed(a, b))
        .count();
    (different > 0).then(|| format!("{different} of {total} pixels changed"))
}

/// `actual` dimmed, with the pixels that changed in red.
fn diff(expected: &RgbaImage, actual: &RgbaImage) -> RgbaImage {
    RgbaImage::from_fn(actual.width(), actual.height(), |x, y| {
        let (a, b) = (expected.get_pixel(x, y), actual.get_pixel(x, y));
        if changed(a, b) {
            Rgba([255, 0, 0, 255])
        } else {
            let [r, g, b, _] = b.0;
            Rgba([r / 3, g / 3, b / 3, 255])
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(value: u8) -> RgbaImage {
        RgbaImage::from_pixel(10, 10, Rgba([value, value, value, 255]))
    }

    #[test]
    fn small_differences_still_match() {
        assert!(compare(&solid(100), &solid(100 + CHANNEL_TOLERANCE)).is_none());
        assert!(compare(&solid(100), &solid(120)).is_some());
        assert!(compare(&solid(100), &RgbaImage::new(5, 5)).is_some());
    }
}
