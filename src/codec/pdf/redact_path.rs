//! Cutting a drawn shape where a redaction box covers part of it.
//!
//! A page's background, a table's rules and a coloured panel behind a heading
//! are paths far bigger than any box drawn over a few words, so almost every
//! redaction covers part of one. Removing the whole path would erase what lies
//! outside the box; covering it would leave its geometry under the cover. This
//! takes the part under the box out of the path itself.
//!
//! A fill is cut by clipping its outline against the outside of the box. That
//! outside is split into four convex pieces, each an intersection of
//! half-planes, and the path is clipped to each: clipping a closed outline to
//! a half-plane keeps every winding number on the kept side and gives zero on
//! the other, so the four pieces together, written as one path under the same
//! fill rule, paint exactly what the original painted outside the box. Being
//! one path, there are no seams where the pieces meet.
//!
//! A stroke is cut at the box's edges: each segment is split where it crosses
//! them, the pieces inside are dropped and the rest stay as they were, so a
//! dashed line keeps its rhythm by starting each piece at its own dash phase.
//!
//! Curves are split exactly (de Casteljau at the crossing parameters), never
//! flattened, so what is kept is the original curve.

use super::content::Operation;
use super::edit::pdf_number;

/// Tolerance on a signed distance, in the path's own units.
const EPSILON: f64 = 1e-7;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    fn lerp(self, other: Point, t: f64) -> Point {
        Point::new(self.x + (other.x - self.x) * t, self.y + (other.y - self.y) * t)
    }

    fn distance(self, other: Point) -> f64 {
        (other.x - self.x).hypot(other.y - self.y)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Segment {
    Line(Point, Point),
    Cubic(Point, Point, Point, Point),
}

impl Segment {
    fn start(self) -> Point {
        match self {
            Segment::Line(start, _) | Segment::Cubic(start, ..) => start,
        }
    }

    fn end(self) -> Point {
        match self {
            Segment::Line(_, end) | Segment::Cubic(.., end) => end,
        }
    }

    fn at(self, t: f64) -> Point {
        match self {
            Segment::Line(a, b) => a.lerp(b, t),
            Segment::Cubic(a, b, c, d) => {
                let ab = a.lerp(b, t);
                let bc = b.lerp(c, t);
                let cd = c.lerp(d, t);
                ab.lerp(bc, t).lerp(bc.lerp(cd, t), t)
            }
        }
    }

    /// The stretch from `t0` to `t1` as a segment of its own.
    fn between(self, t0: f64, t1: f64) -> Segment {
        match self {
            Segment::Line(a, b) => Segment::Line(a.lerp(b, t0), a.lerp(b, t1)),
            Segment::Cubic(..) => {
                let right = if t0 <= 0.0 { self } else { split(self, t0).1 };
                if t1 >= 1.0 {
                    return right;
                }
                let local = if t0 <= 0.0 { t1 } else { (t1 - t0) / (1.0 - t0) };
                split(right, local).0
            }
        }
    }

    fn points(self) -> Vec<Point> {
        match self {
            Segment::Line(a, b) => vec![a, b],
            Segment::Cubic(a, b, c, d) => vec![a, b, c, d],
        }
    }

    fn length(self) -> f64 {
        match self {
            Segment::Line(a, b) => a.distance(b),
            Segment::Cubic(..) => {
                const STEPS: usize = 32;
                (0..STEPS)
                    .map(|step| {
                        self.at(step as f64 / STEPS as f64)
                            .distance(self.at((step + 1) as f64 / STEPS as f64))
                    })
                    .sum()
            }
        }
    }
}

/// De Casteljau's split of a cubic at `t`.
fn split(segment: Segment, t: f64) -> (Segment, Segment) {
    let Segment::Cubic(a, b, c, d) = segment else {
        let point = segment.at(t);
        return (
            Segment::Line(segment.start(), point),
            Segment::Line(point, segment.end()),
        );
    };
    let ab = a.lerp(b, t);
    let bc = b.lerp(c, t);
    let cd = c.lerp(d, t);
    let abc = ab.lerp(bc, t);
    let bcd = bc.lerp(cd, t);
    let middle = abc.lerp(bcd, t);
    (
        Segment::Cubic(a, ab, abc, middle),
        Segment::Cubic(middle, bcd, cd, d),
    )
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Subpath {
    start: Point,
    segments: Vec<Segment>,
    closed: bool,
}

impl Subpath {
    fn end(&self) -> Point {
        self.segments.last().map_or(self.start, |segment| segment.end())
    }

    /// The segments a fill bounds, or a closed stroke draws: the explicit ones
    /// and, if the outline does not come back to its start, the closing line.
    fn closed_segments(&self) -> Vec<Segment> {
        let mut segments = self.segments.clone();
        if self.end().distance(self.start) > EPSILON {
            segments.push(Segment::Line(self.end(), self.start));
        }
        segments
    }

    fn bounds(&self) -> (Point, Point) {
        let mut low = self.start;
        let mut high = self.start;
        for point in self.segments.iter().flat_map(|segment| segment.points()) {
            low = Point::new(low.x.min(point.x), low.y.min(point.y));
            high = Point::new(high.x.max(point.x), high.y.max(point.y));
        }
        (low, high)
    }
}

/// A path as its construction operators built it, in its own user space.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Path {
    subpaths: Vec<Subpath>,
}

impl Path {
    /// Rebuild the path the construction operators `m l c v y h re` describe.
    /// `None` when they do not form one: an operand missing, or a segment
    /// with no current point.
    pub(crate) fn from_operations(operations: &[Operation]) -> Option<Path> {
        let mut subpaths = Vec::new();
        let mut current: Option<Subpath> = None;
        let mut point: Option<Point> = None;
        let number = |operation: &Operation, index: usize| operation.number(index);
        let at = |operation: &Operation, index: usize| -> Option<Point> {
            Some(Point::new(number(operation, index)?, number(operation, index + 1)?))
        };
        for operation in operations {
            match operation.operator.as_str() {
                "m" => {
                    let start = at(operation, 0)?;
                    subpaths.extend(current.take());
                    current = Some(Subpath {
                        start,
                        segments: Vec::new(),
                        closed: false,
                    });
                    point = Some(start);
                }
                "l" | "c" | "v" | "y" => {
                    let from = point?;
                    let segment = match operation.operator.as_str() {
                        "l" => Segment::Line(from, at(operation, 0)?),
                        "c" => Segment::Cubic(from, at(operation, 0)?, at(operation, 2)?, at(operation, 4)?),
                        "v" => Segment::Cubic(from, from, at(operation, 0)?, at(operation, 2)?),
                        _ => {
                            let end = at(operation, 2)?;
                            Segment::Cubic(from, at(operation, 0)?, end, end)
                        }
                    };
                    // After `h`, a segment starts a new subpath at the point
                    // the closed one began.
                    let subpath = current.get_or_insert_with(|| Subpath {
                        start: from,
                        segments: Vec::new(),
                        closed: false,
                    });
                    subpath.segments.push(segment);
                    point = Some(segment.end());
                }
                "h" => {
                    if let Some(mut subpath) = current.take() {
                        subpath.closed = true;
                        point = Some(subpath.start);
                        subpaths.push(subpath);
                    }
                }
                "re" => {
                    let (x, y) = (number(operation, 0)?, number(operation, 1)?);
                    let (width, height) = (number(operation, 2)?, number(operation, 3)?);
                    subpaths.extend(current.take());
                    let corners = [
                        Point::new(x, y),
                        Point::new(x + width, y),
                        Point::new(x + width, y + height),
                        Point::new(x, y + height),
                    ];
                    subpaths.push(Subpath {
                        start: corners[0],
                        segments: (0..3)
                            .map(|index| Segment::Line(corners[index], corners[index + 1]))
                            .collect(),
                        closed: true,
                    });
                    point = Some(corners[0]);
                }
                _ => return None,
            }
        }
        subpaths.extend(current);
        Some(Path {
            subpaths: subpaths
                .into_iter()
                .filter(|subpath| !subpath.segments.is_empty())
                .collect(),
        })
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.subpaths.is_empty()
    }

    /// The same path with every subpath closed, as `s`, `b` and `b*` treat it.
    pub(crate) fn closed(&self) -> Path {
        Path {
            subpaths: self
                .subpaths
                .iter()
                .map(|subpath| Subpath {
                    closed: true,
                    ..subpath.clone()
                })
                .collect(),
        }
    }

    /// What this path fills outside `quad`, as a path filled by the same rule.
    pub(crate) fn fill_outside(&self, quad: &[Point; 4]) -> Path {
        let Some(edges) = convex_edges(quad) else {
            return self.clone();
        };
        let (quad_low, quad_high) = quad_bounds(quad);
        let mut out = Vec::new();
        for subpath in &self.subpaths {
            let (low, high) = subpath.bounds();
            if high.x < quad_low.x || low.x > quad_high.x || high.y < quad_low.y || low.y > quad_high.y {
                // Clear of the box: its winding is untouched inside the box
                // (zero) and outside it (its own), so it stays as it is.
                out.push(subpath.clone());
                continue;
            }
            let outline = Subpath {
                segments: subpath.closed_segments(),
                closed: true,
                ..subpath.clone()
            };
            for piece in 0..4 {
                let mut clipped = Some(outline.clone());
                clipped = clipped.and_then(|outline| clip(&outline, edges[piece].flipped()));
                for inside in &edges[..piece] {
                    clipped = clipped.and_then(|outline| clip(&outline, *inside));
                }
                out.extend(clipped);
            }
        }
        Path { subpaths: out }
    }

    /// What this path strokes outside `quad`: each piece is a subpath of its
    /// own, with how far along its original subpath it starts, which is the
    /// dash phase it has to resume at.
    #[cfg(test)]
    pub(crate) fn stroke_outside(&self, quad: &[Point; 4]) -> Vec<StrokePiece> {
        self.subpaths
            .iter()
            .flat_map(|subpath| stroke_subpath_outside(subpath, quad))
            .collect()
    }

    /// The path written as construction operators.
    pub(crate) fn write(&self, out: &mut Vec<u8>) {
        for subpath in &self.subpaths {
            write_subpath(subpath, out);
        }
    }
}

/// One stretch of a stroke left after a cut.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct StrokePiece {
    pub(crate) subpath: Subpath,
    /// Distance along the original subpath at which this piece begins.
    pub(crate) offset: f64,
}

impl StrokePiece {
    /// The pieces this piece leaves outside `quad`, their offsets measured
    /// along the original subpath.
    pub(crate) fn outside(&self, quad: &[Point; 4]) -> Vec<StrokePiece> {
        stroke_subpath_outside(&self.subpath, quad)
            .into_iter()
            .map(|piece| StrokePiece {
                offset: piece.offset + self.offset,
                ..piece
            })
            .collect()
    }

    pub(crate) fn whole(path: &Path) -> Vec<StrokePiece> {
        path.subpaths
            .iter()
            .map(|subpath| StrokePiece {
                subpath: subpath.clone(),
                offset: 0.0,
            })
            .collect()
    }

    pub(crate) fn write(&self, out: &mut Vec<u8>) {
        write_subpath(&self.subpath, out);
    }
}

fn write_subpath(subpath: &Subpath, out: &mut Vec<u8>) {
    let point = |out: &mut Vec<u8>, point: Point| {
        out.extend_from_slice(pdf_number(point.x).as_bytes());
        out.push(b' ');
        out.extend_from_slice(pdf_number(point.y).as_bytes());
        out.push(b' ');
    };
    point(out, subpath.start);
    out.extend_from_slice(b"m\n");
    for segment in &subpath.segments {
        match *segment {
            Segment::Line(_, end) => {
                point(out, end);
                out.extend_from_slice(b"l\n");
            }
            Segment::Cubic(_, first, second, end) => {
                point(out, first);
                point(out, second);
                point(out, end);
                out.extend_from_slice(b"c\n");
            }
        }
    }
    if subpath.closed {
        out.extend_from_slice(b"h\n");
    }
}

fn stroke_subpath_outside(subpath: &Subpath, quad: &[Point; 4]) -> Vec<StrokePiece> {
    let whole = || {
        vec![StrokePiece {
            subpath: subpath.clone(),
            offset: 0.0,
        }]
    };
    let Some(edges) = convex_edges(quad) else {
        return whole();
    };
    let (quad_low, quad_high) = quad_bounds(quad);
    let (low, high) = subpath.bounds();
    if high.x < quad_low.x || low.x > quad_high.x || high.y < quad_low.y || low.y > quad_high.y {
        return whole();
    }
    let segments = if subpath.closed {
        subpath.closed_segments()
    } else {
        subpath.segments.clone()
    };

    // Every segment cut where it crosses any of the box's edges, each piece
    // marked by whether its middle is inside the box.
    let mut pieces: Vec<(Segment, bool, f64)> = Vec::new();
    let mut travelled = 0.0;
    for segment in segments {
        let mut cuts: Vec<f64> = edges
            .iter()
            .flat_map(|edge| crossings(segment, *edge))
            .collect();
        cuts.push(0.0);
        cuts.push(1.0);
        cuts.sort_by(f64::total_cmp);
        cuts.dedup_by(|a, b| (*a - *b).abs() < 1e-12);
        for window in cuts.windows(2) {
            let piece = segment.between(window[0], window[1]);
            let middle = segment.at((window[0] + window[1]) / 2.0);
            let inside = edges.iter().all(|edge| edge.side(middle) > EPSILON);
            pieces.push((piece, inside, travelled));
            travelled += piece.length();
        }
    }
    if !pieces.iter().any(|(_, inside, _)| *inside) {
        return whole();
    }

    // Consecutive kept pieces are one stroke, so their joins stay joins.
    let mut runs: Vec<(Vec<Segment>, f64)> = Vec::new();
    let mut open = false;
    for (piece, inside, offset) in &pieces {
        if *inside {
            open = false;
            continue;
        }
        if open {
            if let Some(run) = runs.last_mut() {
                run.0.push(*piece);
            }
        } else {
            runs.push((vec![*piece], *offset));
            open = true;
        }
    }
    // A closed outline cut once is one stroke from the cut round to the cut,
    // passing through where it was started.
    if subpath.closed
        && runs.len() > 1
        && pieces.first().is_some_and(|(_, inside, _)| !inside)
        && pieces.last().is_some_and(|(_, inside, _)| !inside)
    {
        let first = runs.remove(0);
        if let Some(last) = runs.last_mut() {
            last.0.extend(first.0);
        }
    }
    runs.into_iter()
        .map(|(segments, offset)| StrokePiece {
            subpath: Subpath {
                start: segments[0].start(),
                segments,
                closed: false,
            },
            offset,
        })
        .collect()
}

/// A half-plane: the side of the line through `a` and `b` on which `side` is
/// positive.
#[derive(Debug, Clone, Copy)]
struct Edge {
    a: Point,
    /// Unit direction from `a`.
    direction: Point,
    sign: f64,
}

impl Edge {
    fn new(a: Point, b: Point) -> Option<Edge> {
        let length = a.distance(b);
        (length > EPSILON).then(|| Edge {
            a,
            direction: Point::new((b.x - a.x) / length, (b.y - a.y) / length),
            sign: 1.0,
        })
    }

    /// Signed distance from the line, positive on the kept side.
    fn side(self, point: Point) -> f64 {
        self.sign * (self.direction.x * (point.y - self.a.y) - self.direction.y * (point.x - self.a.x))
    }

    fn flipped(self) -> Edge {
        Edge {
            sign: -self.sign,
            ..self
        }
    }
}

/// The quad's edges as half-planes that keep its inside, or `None` for a box
/// with no area.
fn convex_edges(quad: &[Point; 4]) -> Option<[Edge; 4]> {
    let area: f64 = (0..4)
        .map(|index| {
            let (a, b) = (quad[index], quad[(index + 1) % 4]);
            a.x * b.y - b.x * a.y
        })
        .sum::<f64>()
        / 2.0;
    if area.abs() < EPSILON {
        return None;
    }
    let order: [usize; 4] = if area > 0.0 { [0, 1, 2, 3] } else { [0, 3, 2, 1] };
    let edge = |index: usize| Edge::new(quad[order[index]], quad[order[(index + 1) % 4]]);
    Some([edge(0)?, edge(1)?, edge(2)?, edge(3)?])
}

fn quad_bounds(quad: &[Point; 4]) -> (Point, Point) {
    let low = quad
        .iter()
        .fold(quad[0], |low, point| Point::new(low.x.min(point.x), low.y.min(point.y)));
    let high = quad
        .iter()
        .fold(quad[0], |high, point| Point::new(high.x.max(point.x), high.y.max(point.y)));
    (low, high)
}

/// Where along `segment` it crosses the edge's line, strictly between its ends.
fn crossings(segment: Segment, edge: Edge) -> Vec<f64> {
    let values: Vec<f64> = segment.points().into_iter().map(|point| edge.side(point)).collect();
    let value = |t: f64| edge.side(segment.at(t));
    let mut found = Vec::new();
    match values.as_slice() {
        [start, end] => {
            if (*start > 0.0 && *end < 0.0) || (*start < 0.0 && *end > 0.0) {
                found.push(start / (start - end));
            }
        }
        [f0, f1, f2, f3] => {
            // The distance along a cubic is a cubic in t; between the roots
            // of its derivative it is monotone, so each stretch holds at most
            // one crossing, found by bisection where the sign changes.
            let (d0, d1, d2) = (f1 - f0, f2 - f1, f3 - f2);
            let (a, b, c) = (d0 - 2.0 * d1 + d2, 2.0 * (d1 - d0), d0);
            let mut stops = vec![0.0];
            stops.extend(quadratic_roots(a, b, c).into_iter().filter(|t| *t > 0.0 && *t < 1.0));
            stops.push(1.0);
            stops.sort_by(f64::total_cmp);
            for window in stops.windows(2) {
                let (mut low, mut high) = (window[0], window[1]);
                let (mut at_low, at_high) = (value(low), value(high));
                if !((at_low > 0.0 && at_high < 0.0) || (at_low < 0.0 && at_high > 0.0)) {
                    continue;
                }
                for _ in 0..64 {
                    let middle = (low + high) / 2.0;
                    let at_middle = value(middle);
                    if (at_middle > 0.0) == (at_low > 0.0) {
                        low = middle;
                        at_low = at_middle;
                    } else {
                        high = middle;
                    }
                }
                found.push((low + high) / 2.0);
            }
        }
        _ => {}
    }
    found.retain(|t| *t > 1e-12 && *t < 1.0 - 1e-12);
    found
}

fn quadratic_roots(a: f64, b: f64, c: f64) -> Vec<f64> {
    let scale = a.abs().max(b.abs()).max(c.abs());
    if scale == 0.0 {
        return Vec::new();
    }
    if a.abs() < 1e-12 * scale {
        return if b.abs() < 1e-12 * scale { Vec::new() } else { vec![-c / b] };
    }
    let discriminant = b * b - 4.0 * a * c;
    if discriminant < 0.0 {
        return Vec::new();
    }
    let root = discriminant.sqrt();
    // The stable pair: no cancellation between -b and the root.
    let q = -0.5 * (b + b.signum() * root);
    let mut roots = vec![q / a];
    if q != 0.0 {
        roots.push(c / q);
    }
    roots
}

/// The part of a closed outline on the kept side of `edge`, closed again
/// along the edge's line; `None` when nothing of it is on that side.
fn clip(outline: &Subpath, edge: Edge) -> Option<Subpath> {
    let segments = outline.closed_segments();
    if segments.iter().flat_map(|segment| segment.points()).all(|point| edge.side(point) >= -EPSILON) {
        return Some(outline.clone());
    }
    let mut kept: Vec<Segment> = Vec::new();
    let mut first: Option<Point> = None;
    for segment in segments {
        let mut cuts = crossings(segment, edge);
        cuts.insert(0, 0.0);
        cuts.push(1.0);
        for window in cuts.windows(2) {
            let middle = segment.at((window[0] + window[1]) / 2.0);
            if edge.side(middle) < -EPSILON {
                continue;
            }
            let piece = segment.between(window[0], window[1]);
            match kept.last() {
                // Out and back in: both ends lie on the edge's line, so the
                // straight line between them runs along it.
                Some(previous) if previous.end().distance(piece.start()) > EPSILON => {
                    kept.push(Segment::Line(previous.end(), piece.start()));
                }
                None => first = Some(piece.start()),
                _ => {}
            }
            kept.push(piece);
        }
    }
    let start = first?;
    Some(Subpath {
        start,
        segments: kept,
        closed: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::pdf::content::parse_content;

    fn path(program: &str) -> Path {
        Path::from_operations(&parse_content(program.as_bytes())).expect("a path")
    }

    fn square(left: f64, bottom: f64, right: f64, top: f64) -> [Point; 4] {
        [
            Point::new(left, bottom),
            Point::new(right, bottom),
            Point::new(right, top),
            Point::new(left, top),
        ]
    }

    /// The filled area by the nonzero rule, measured on a fine grid.
    fn filled_area(path: &Path, inside_box: &[Point; 4]) -> (f64, f64) {
        let flat: Vec<Vec<Point>> = path
            .subpaths
            .iter()
            .map(|subpath| {
                let mut points = vec![subpath.start];
                for segment in subpath.closed_segments() {
                    for step in 1..=16 {
                        points.push(segment.at(step as f64 / 16.0));
                    }
                }
                points
            })
            .collect();
        let winding = |x: f64, y: f64| -> i32 {
            let mut total = 0;
            for polygon in &flat {
                for pair in polygon.windows(2) {
                    let (a, b) = (pair[0], pair[1]);
                    if a.y <= y && b.y > y && (b.x - a.x) * (y - a.y) - (x - a.x) * (b.y - a.y) > 0.0 {
                        total += 1;
                    } else if a.y > y && b.y <= y && (b.x - a.x) * (y - a.y) - (x - a.x) * (b.y - a.y) < 0.0 {
                        total -= 1;
                    }
                }
            }
            total
        };
        let (low, high) = quad_bounds(inside_box);
        let (mut inside, mut outside) = (0.0, 0.0);
        let step = 0.25;
        let mut y = -50.0 + step / 2.0;
        while y < 150.0 {
            let mut x = -50.0 + step / 2.0;
            while x < 150.0 {
                if winding(x, y) != 0 {
                    if x > low.x && x < high.x && y > low.y && y < high.y {
                        inside += step * step;
                    } else {
                        outside += step * step;
                    }
                }
                x += step;
            }
            y += step;
        }
        (inside, outside)
    }

    #[test]
    fn a_box_in_the_middle_of_a_rectangle_leaves_a_hole() {
        let background = path("0 0 100 100 re");
        let hole = square(20.0, 30.0, 60.0, 50.0);
        let cut = background.fill_outside(&hole);
        let (inside, outside) = filled_area(&cut, &hole);
        assert_eq!(inside, 0.0);
        assert!((outside - (10_000.0 - 800.0)).abs() < 1.0, "{outside}");
    }

    #[test]
    fn a_curved_shape_keeps_its_curve_outside_the_box() {
        // A circle of radius 40 about (50, 50), drawn as four Béziers.
        let k = 40.0 * 0.552_284_75;
        let circle = path(&format!(
            "90 50 m 90 {a} {b} 90 50 90 c {c} 90 10 {a} 10 50 c 10 {d} {c} 10 50 10 c {b} 10 90 {d} 90 50 c h",
            a = 50.0 + k,
            b = 50.0 + k,
            c = 50.0 - k,
            d = 50.0 - k
        ));
        let full = filled_area(&circle, &square(0.0, 0.0, 0.0, 0.0)).1;
        let band = square(-10.0, 45.0, 110.0, 55.0);
        let cut = circle.fill_outside(&band);
        let (inside, outside) = filled_area(&cut, &band);
        assert_eq!(inside, 0.0);
        // The band takes a strip about 10 high and 80 wide out of the disc.
        assert!((full - outside - 799.0).abs() < 12.0, "{full} {outside}");
    }

    #[test]
    fn a_rule_through_the_box_is_cut_into_two() {
        let rule = path("0 10 m 100 10 l");
        let pieces = rule.stroke_outside(&square(40.0, 0.0, 60.0, 20.0));
        assert_eq!(pieces.len(), 2);
        assert_eq!(pieces[0].subpath.start, Point::new(0.0, 10.0));
        assert!((pieces[0].subpath.end().x - 40.0).abs() < 1e-9);
        assert!((pieces[1].subpath.start.x - 60.0).abs() < 1e-9);
        assert!((pieces[1].offset - 60.0).abs() < 1e-9);
    }

    #[test]
    fn a_closed_border_cut_once_stays_one_stroke() {
        let border = path("0 0 100 100 re");
        let pieces = border.stroke_outside(&square(40.0, -5.0, 60.0, 5.0));
        assert_eq!(pieces.len(), 1, "{pieces:?}");
        assert_eq!(pieces[0].subpath.start, Point::new(60.0, 0.0));
        assert!(pieces[0].subpath.end().distance(Point::new(40.0, 0.0)) < 1e-9);
    }

    #[test]
    fn a_shape_clear_of_the_box_is_left_alone() {
        let shape = path("0 0 m 10 0 l 10 10 l h");
        let cut = shape.fill_outside(&square(50.0, 50.0, 60.0, 60.0));
        assert_eq!(cut, shape);
        let pieces = shape.stroke_outside(&square(50.0, 50.0, 60.0, 60.0));
        assert_eq!(pieces.len(), 1);
        assert_eq!(pieces[0].subpath, shape.subpaths[0]);
    }
}
