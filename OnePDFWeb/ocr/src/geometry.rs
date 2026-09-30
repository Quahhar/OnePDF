//! Points, rotated rectangles and projective maps.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    pub fn distance(self, other: Point) -> f64 {
        (self.x - other.x).hypot(self.y - other.y)
    }
}

/// Four corners in reading order: top-left, top-right, bottom-right,
/// bottom-left, as the text is written.
pub type Quad = [Point; 4];

/// An axis-aligned box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

impl Rect {
    pub fn around(points: &[Point]) -> Rect {
        let mut rect = Rect {
            left: f64::INFINITY,
            top: f64::INFINITY,
            right: f64::NEG_INFINITY,
            bottom: f64::NEG_INFINITY,
        };
        for point in points {
            rect.left = rect.left.min(point.x);
            rect.top = rect.top.min(point.y);
            rect.right = rect.right.max(point.x);
            rect.bottom = rect.bottom.max(point.y);
        }
        rect
    }

    pub fn union(self, other: Rect) -> Rect {
        Rect {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }

    pub fn width(self) -> f64 {
        self.right - self.left
    }

    pub fn height(self) -> f64 {
        self.bottom - self.top
    }
}

/// The convex hull of integer points, counter-clockwise in image coordinates
/// (y down), without collinear points. Andrew's monotone chain.
pub fn convex_hull(points: &mut [(i32, i32)]) -> Vec<(i32, i32)> {
    points.sort_unstable();
    let cross = |o: (i32, i32), a: (i32, i32), b: (i32, i32)| {
        (i64::from(a.0) - i64::from(o.0)) * (i64::from(b.1) - i64::from(o.1))
            - (i64::from(a.1) - i64::from(o.1)) * (i64::from(b.0) - i64::from(o.0))
    };
    if points.len() < 3 {
        let mut unique = points.to_vec();
        unique.dedup();
        return unique;
    }
    let mut hull: Vec<(i32, i32)> = Vec::with_capacity(points.len() * 2);
    for &point in points.iter() {
        while hull.len() >= 2 && cross(hull[hull.len() - 2], hull[hull.len() - 1], point) <= 0 {
            hull.pop();
        }
        hull.push(point);
    }
    let lower = hull.len() + 1;
    for &point in points.iter().rev().skip(1) {
        while hull.len() >= lower && cross(hull[hull.len() - 2], hull[hull.len() - 1], point) <= 0 {
            hull.pop();
        }
        hull.push(point);
    }
    hull.pop();
    hull
}

/// A rectangle at any angle: `width` runs along `direction`, `height`
/// perpendicular to it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RotatedRect {
    pub center: Point,
    pub width: f64,
    pub height: f64,
    /// Radians from the x axis to the side `width` is measured along.
    pub angle: f64,
}

impl RotatedRect {
    /// The smallest-area rectangle holding every hull point: rotating
    /// calipers: an optimal rectangle has a side on a hull edge.
    pub fn enclosing(hull: &[(i32, i32)]) -> Option<RotatedRect> {
        let points: Vec<Point> = hull.iter().map(|&(x, y)| Point::new(f64::from(x), f64::from(y))).collect();
        match points.len() {
            0 => return None,
            1 => {
                return Some(RotatedRect {
                    center: points[0],
                    width: 0.0,
                    height: 0.0,
                    angle: 0.0,
                })
            }
            _ => {}
        }
        let mut best: Option<(f64, RotatedRect)> = None;
        for i in 0..points.len() {
            let a = points[i];
            let b = points[(i + 1) % points.len()];
            let length = a.distance(b);
            if length == 0.0 {
                continue;
            }
            let (ux, uy) = ((b.x - a.x) / length, (b.y - a.y) / length);
            let (mut min_u, mut max_u, mut min_v, mut max_v) =
                (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
            for p in &points {
                let u = p.x * ux + p.y * uy;
                let v = -p.x * uy + p.y * ux;
                min_u = min_u.min(u);
                max_u = max_u.max(u);
                min_v = min_v.min(v);
                max_v = max_v.max(v);
            }
            let area = (max_u - min_u) * (max_v - min_v);
            if best.as_ref().is_none_or(|(best_area, _)| area < *best_area) {
                let (cu, cv) = ((min_u + max_u) / 2.0, (min_v + max_v) / 2.0);
                best = Some((
                    area,
                    RotatedRect {
                        center: Point::new(cu * ux - cv * uy, cu * uy + cv * ux),
                        width: max_u - min_u,
                        height: max_v - min_v,
                        angle: uy.atan2(ux),
                    },
                ));
            }
        }
        best.map(|(_, rect)| rect)
    }

    pub fn shorter_side(&self) -> f64 {
        self.width.min(self.height)
    }

    /// The same rectangle, `distance` larger on every side.
    pub fn grown(&self, distance: f64) -> RotatedRect {
        RotatedRect {
            width: self.width + 2.0 * distance,
            height: self.height + 2.0 * distance,
            ..*self
        }
    }

    pub fn corners(&self) -> [Point; 4] {
        let (cos, sin) = (self.angle.cos(), self.angle.sin());
        let (hw, hh) = (self.width / 2.0, self.height / 2.0);
        let at = |u: f64, v: f64| Point::new(self.center.x + u * cos - v * sin, self.center.y + u * sin + v * cos);
        [at(-hw, -hh), at(hw, -hh), at(hw, hh), at(-hw, hh)]
    }
}

/// Order four corners the way PaddleOCR does before cropping a line: the two
/// leftmost make the left side, each side's upper point first.
pub fn order_quad(corners: [Point; 4]) -> Quad {
    let mut points = corners;
    points.sort_by(|a, b| a.x.total_cmp(&b.x));
    let (top_left, bottom_left) = if points[1].y > points[0].y {
        (points[0], points[1])
    } else {
        (points[1], points[0])
    };
    let (top_right, bottom_right) = if points[3].y > points[2].y {
        (points[2], points[3])
    } else {
        (points[3], points[2])
    };
    [top_left, top_right, bottom_right, bottom_left]
}

/// A projective map of the plane.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Homography([f64; 9]);

impl Homography {
    /// The map taking each `from` corner to the matching `to` corner, or `None`
    /// when three of either set are collinear.
    pub fn between(from: &Quad, to: &Quad) -> Option<Homography> {
        // h33 = 1; eight unknowns, two equations a corner.
        let mut system = [[0.0f64; 9]; 8];
        for (i, (p, q)) in from.iter().zip(to).enumerate() {
            system[2 * i] = [p.x, p.y, 1.0, 0.0, 0.0, 0.0, -q.x * p.x, -q.x * p.y, q.x];
            system[2 * i + 1] = [0.0, 0.0, 0.0, p.x, p.y, 1.0, -q.y * p.x, -q.y * p.y, q.y];
        }
        let h = solve(&mut system)?;
        Some(Homography([h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7], 1.0]))
    }

    pub fn apply(&self, p: Point) -> Point {
        let m = &self.0;
        let w = m[6] * p.x + m[7] * p.y + m[8];
        Point::new((m[0] * p.x + m[1] * p.y + m[2]) / w, (m[3] * p.x + m[4] * p.y + m[5]) / w)
    }

    pub fn inverse(&self) -> Option<Homography> {
        let m = &self.0;
        let cofactor = [
            m[4] * m[8] - m[5] * m[7],
            m[2] * m[7] - m[1] * m[8],
            m[1] * m[5] - m[2] * m[4],
            m[5] * m[6] - m[3] * m[8],
            m[0] * m[8] - m[2] * m[6],
            m[2] * m[3] - m[0] * m[5],
            m[3] * m[7] - m[4] * m[6],
            m[1] * m[6] - m[0] * m[7],
            m[0] * m[4] - m[1] * m[3],
        ];
        let determinant = m[0] * cofactor[0] + m[1] * cofactor[3] + m[2] * cofactor[6];
        if determinant.abs() < 1e-12 {
            return None;
        }
        Some(Homography(cofactor.map(|value| value / determinant)))
    }
}

/// Gaussian elimination with partial pivoting on an 8×9 augmented matrix.
fn solve(system: &mut [[f64; 9]; 8]) -> Option<[f64; 8]> {
    for column in 0..8 {
        let pivot = (column..8).max_by(|&a, &b| system[a][column].abs().total_cmp(&system[b][column].abs()))?;
        if system[pivot][column].abs() < 1e-12 {
            return None;
        }
        system.swap(column, pivot);
        for row in 0..8 {
            if row != column {
                let factor = system[row][column] / system[column][column];
                if factor != 0.0 {
                    let pivot_row = system[column];
                    for (value, pivot) in system[row][column..].iter_mut().zip(&pivot_row[column..]) {
                        *value -= factor * pivot;
                    }
                }
            }
        }
    }
    let mut solution = [0.0; 8];
    for (i, value) in solution.iter_mut().enumerate() {
        *value = system[i][8] / system[i][i];
    }
    Some(solution)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    #[test]
    fn hull_drops_interior_and_collinear_points() {
        let mut points = vec![(0, 0), (2, 0), (4, 0), (4, 2), (2, 1), (0, 2), (4, 1)];
        let hull = convex_hull(&mut points);
        assert_eq!(hull.len(), 4);
        for corner in [(0, 0), (4, 0), (4, 2), (0, 2)] {
            assert!(hull.contains(&corner), "{hull:?}");
        }
    }

    #[test]
    fn enclosing_rect_follows_a_tilted_line() {
        // A 10×2 bar tilted by 30°.
        let angle = 30f64.to_radians();
        let bar = RotatedRect {
            center: Point::new(50.0, 50.0),
            width: 40.0,
            height: 8.0,
            angle,
        };
        let mut points: Vec<(i32, i32)> = Vec::new();
        for i in 0..=40 {
            for j in 0..=8 {
                let (u, v) = (f64::from(i) - 20.0, f64::from(j) - 4.0);
                let x = 50.0 + u * angle.cos() - v * angle.sin();
                let y = 50.0 + u * angle.sin() + v * angle.cos();
                points.push((x.round() as i32, y.round() as i32));
            }
        }
        let hull = convex_hull(&mut points);
        let found = RotatedRect::enclosing(&hull).unwrap();
        let (long, short) = (found.width.max(found.height), found.width.min(found.height));
        assert!((long - bar.width).abs() < 2.0, "{found:?}");
        assert!((short - bar.height).abs() < 2.0, "{found:?}");
        let found_angle = if found.width >= found.height { found.angle } else { found.angle + std::f64::consts::FRAC_PI_2 };
        let difference = (found_angle - angle).rem_euclid(std::f64::consts::PI);
        assert!(!(0.05..=std::f64::consts::PI - 0.05).contains(&difference), "{found:?}");
    }

    #[test]
    fn quad_order_is_reading_order() {
        let quad = order_quad([Point::new(10.0, 5.0), Point::new(0.0, 5.0), Point::new(10.0, 0.0), Point::new(0.0, 0.0)]);
        assert_eq!(quad, [Point::new(0.0, 0.0), Point::new(10.0, 0.0), Point::new(10.0, 5.0), Point::new(0.0, 5.0)]);
    }

    #[test]
    fn homography_maps_corners_and_inverts() {
        let from = [Point::new(3.0, 7.0), Point::new(103.0, 12.0), Point::new(101.0, 52.0), Point::new(1.0, 47.0)];
        let to = [Point::new(0.0, 0.0), Point::new(100.0, 0.0), Point::new(100.0, 40.0), Point::new(0.0, 40.0)];
        let h = Homography::between(&from, &to).unwrap();
        for (p, q) in from.iter().zip(&to) {
            let mapped = h.apply(*p);
            assert!(close(mapped.x, q.x) && close(mapped.y, q.y), "{mapped:?} vs {q:?}");
        }
        let back = h.inverse().unwrap();
        let round_trip = back.apply(h.apply(Point::new(40.0, 30.0)));
        assert!(close(round_trip.x, 40.0) && close(round_trip.y, 30.0));
    }
}
