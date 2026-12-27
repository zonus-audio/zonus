//! The polygon fill a picture's lobes and arrow heads are drawn with: its rows cover the shape.

use zonus_device_ui::parts::polygon_spans;
use zonus_ui::Point;

fn area(points: &[Point]) -> f32 {
    polygon_spans(points).iter().map(|r| r.w * r.h).sum()
}

#[test]
fn a_square_is_its_rows() {
    let square = [
        Point::new(2.0, 3.0),
        Point::new(12.0, 3.0),
        Point::new(12.0, 13.0),
        Point::new(2.0, 13.0),
    ];
    let spans = polygon_spans(&square);
    println!("{} rows, area {}", spans.len(), area(&square));
    assert_eq!(spans.len(), 10);
    assert!(spans.iter().all(|r| r.x == 2.0 && r.w == 10.0 && r.h == 1.0));
}

#[test]
fn a_triangle_and_a_concave_shape_cover_their_area() {
    let triangle = [
        Point::new(0.0, 0.0),
        Point::new(40.0, 0.0),
        Point::new(0.0, 30.0),
    ];
    // An arrow's notch: the even-odd rows leave the cut out.
    let notched = [
        Point::new(0.0, 0.0),
        Point::new(20.0, 10.0),
        Point::new(40.0, 0.0),
        Point::new(40.0, 20.0),
        Point::new(0.0, 20.0),
    ];
    let (t, n) = (area(&triangle), area(&notched));
    println!("triangle {t} (exact 600), notched {n} (exact 600)");
    assert!((t - 600.0).abs() < 1.0);
    assert!((n - 600.0).abs() < 1.0);
    assert!(polygon_spans(&[Point::new(0.0, 0.0), Point::new(5.0, 5.0)]).is_empty());
}
