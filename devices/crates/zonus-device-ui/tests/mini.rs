//! A picture painted with zonus-ui as a mini view: what it draws into the host's pixels, where its
//! handle is, what a drag sets, and what a render costs. Through the SDK's `MiniView`, with a
//! detached context standing for the device.

use std::time::Instant;

use zonus_device_sdk::{EditorContext, MiniView, ParamSpec};
use zonus_device_ui::mini::{MiniPicture, PictureMiniView};
use zonus_ui::{Colour, PaintCtx, Point, Rect, Size};

static PARAMS: [ParamSpec; 1] = [ParamSpec::float(
    "threshold",
    "Threshold",
    -60.0,
    0.0,
    -20.0,
)];

/// A compressor's transfer curve at 4:1 above its threshold, the threshold a handle on the curve.
#[derive(Default)]
struct Curve {
    threshold: f32,
}

impl Curve {
    fn y_of(db: f32, h: f32) -> f32 {
        h * (db / -60.0)
    }
}

impl MiniPicture for Curve {
    fn update(&mut self, device: &EditorContext) {
        self.threshold = device.value(0) as f32;
    }

    fn paint(&self, ctx: &mut PaintCtx) {
        let s = ctx.size();
        let pts: Vec<Point> = (0..=60)
            .map(|i| {
                let x_db = -60.0 + i as f32;
                let y_db = if x_db < self.threshold {
                    x_db
                } else {
                    self.threshold + (x_db - self.threshold) / 4.0
                };
                Point::new(s.w * i as f32 / 60.0, Self::y_of(y_db, s.h))
            })
            .collect();
        ctx.polyline(&pts, 2.0, Colour::rgb(0x7fc8ff));
        let at = Point::new(
            s.w * (self.threshold + 60.0) / 60.0,
            Self::y_of(self.threshold, s.h),
        );
        ctx.rounded(
            Rect::new(at.x - 3.0, at.y - 3.0, 6.0, 6.0),
            3.0,
            Colour::rgb(0xffffff),
        );
    }

    fn handle_at(&self, size: Size, at: Point) -> Option<i32> {
        let x = size.w * (self.threshold + 60.0) / 60.0;
        let y = Self::y_of(self.threshold, size.h);
        ((at.x - x).abs() <= 5.0 && (at.y - y).abs() <= 5.0).then_some(0)
    }

    fn drag_to(&self, handle: i32, size: Size, at: Point) -> Vec<(&'static str, f64)> {
        if handle != 0 {
            return Vec::new();
        }
        vec![(
            "threshold",
            f64::from((at.x / size.w * 60.0 - 60.0).clamp(-60.0, 0.0)),
        )]
    }
}

fn pixel(buf: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
    buf[((y * w + x) * 4) as usize..][..4].try_into().unwrap()
}

#[test]
fn the_picture_lands_in_the_hosts_pixels_in_b_g_r_a() {
    let device = EditorContext::detached(&PARAMS);
    let mut mini = PictureMiniView::<Curve>::default();
    let (w, h) = (60u32, 40u32);
    let mut buf = vec![0u8; (w * h * 4) as usize];
    assert!(mini.render(&device, &mut buf, w, h, (w * 4) as usize, 0xff10_2030));
    // The threshold (-20 dB) sits at x 40, y 13.3: the handle, white. Below it the curve is the
    // diagonal: at x 10, -50 dB, y 33.3.
    let (corner, handle, curve) = (
        pixel(&buf, w, 59, 39),
        pixel(&buf, w, 40, 13),
        pixel(&buf, w, 10, 33),
    );
    println!("corner {corner:?}, the handle {handle:?}, the curve at (10, 33) {curve:?}");
    assert_eq!(
        corner,
        [0x30, 0x20, 0x10, 0xff],
        "the host's background, B G R A"
    );
    assert_eq!(handle, [0xff, 0xff, 0xff, 0xff]);
    assert!(
        curve[0] > 0xa0 && curve[2] > 0x60,
        "the curve's blue (B {}, R {})",
        curve[0],
        curve[2]
    );
}

#[test]
fn the_handle_follows_the_value_and_a_drag_names_what_it_sets() {
    let device = EditorContext::detached(&PARAMS);
    let mut mini = PictureMiniView::<Curve>::default();
    let found = mini.handle_at(&device, 60, 40, 40, 13);
    let missed = mini.handle_at(&device, 60, 40, 10, 30);
    let drag = mini.drag_to(&device, 0, 60, 40, 30, 20);
    println!("handle at the threshold {found:?}, elsewhere {missed:?}; dragged to x 30: {drag:?}");
    assert_eq!((found, missed), (Some(0), None));
    assert_eq!(drag, [("threshold", -30.0)]);
    assert_eq!(
        device.value(0),
        PARAMS[0].default,
        "a drag sets nothing itself"
    );
    assert_eq!(device.value(0), -20.0);
    // The device's value moved (as the host applies it): the handle is where the value says.
    device.set(0, -40.0);
    let moved = mini.handle_at(&device, 60, 40, 20, 27);
    println!(
        "after the threshold went to -40: handle at x 20 {moved:?}, at the old place {:?}",
        mini.handle_at(&device, 60, 40, 40, 13)
    );
    assert_eq!(moved, Some(0));
}

#[test]
fn sizes_and_instances_share_one_ui_and_a_render_costs_microseconds() {
    let device = EditorContext::detached(&PARAMS);
    let mut a = PictureMiniView::<Curve>::default();
    let mut b = PictureMiniView::<Curve>::default();
    // The first render on the thread makes its Ui.
    let t = Instant::now();
    let mut buf = vec![0u8; 240 * 160 * 4];
    assert!(a.render(&device, &mut buf, 60, 40, 240, 0xff00_0000));
    let first = t.elapsed();
    assert!(
        b.render(&device, &mut buf, 120, 80, 480, 0xff00_0000),
        "a second instance, another size"
    );
    assert!(
        a.render(&device, &mut buf, 240, 160, 960, 0xff00_0000),
        "the first, resized"
    );
    let mut times: Vec<f64> = (0..200)
        .map(|_| {
            let t = Instant::now();
            b.render(&device, &mut buf, 120, 80, 480, 0xff00_0000);
            t.elapsed().as_secs_f64() * 1e6
        })
        .collect();
    times.sort_by(f64::total_cmp);
    println!(
        "first render (the thread's Ui made) {:.1} ms; then 120 x 80: median {:.0} us, worst {:.0} us",
        first.as_secs_f64() * 1e3,
        times[100],
        times[199]
    );
    assert!(
        times[100] < 2000.0,
        "a mixer of 64 live slots must fit a meter tick"
    );
    drop(a);
    assert!(
        b.render(&device, &mut buf, 120, 80, 480, 0xff00_0000),
        "one instance gone, the other draws"
    );
}
