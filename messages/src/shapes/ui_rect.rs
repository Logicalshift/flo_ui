use super::ui_path::*;
use super::ui_point::*;
use super::ui_size::*;

use flo_curves::geo::*;
use flo_curves::bezier::path::*;

use serde::*;

///
/// Represents a rectangular region in UI coordinates
///
#[derive(Copy, Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct UiRect(pub UiPoint, pub UiSize);

impl UiRect {
    ///
    /// Creates a rectangle from the specified origin and size
    ///
    #[inline]
    pub fn new(origin: UiPoint, size: UiSize) -> UiRect {
        UiRect(origin, size)
    }

    ///
    /// Returns the origin point of this rectangle
    ///
    #[inline]
    pub fn origin(&self) -> UiPoint {
        self.0
    }

    ///
    /// Returns the size of this rectangle
    ///
    #[inline]
    pub fn size(&self) -> UiSize {
        self.1
    }

    ///
    /// Returns true if the specified point is inside this rectangle
    ///
    #[inline]
    pub fn contains(&self, point: UiPoint) -> bool {
        point.in_bounds(self)
    }

    ///
    /// Returns true if this rectangle overlaps the specified rectangle
    ///
    #[inline]
    pub fn overlaps_rect(&self, target: &UiRect) -> bool {
        self.overlaps(target)
    }

    ///
    /// Returns the union of this rectangle and another rectangle
    ///
    #[inline]
    pub fn union_rect(&self, target: UiRect) -> UiRect {
        self.union_bounds(target)
    }

    ///
    /// Returns this rectangle expanded by the specified amount in each direction
    ///
    #[inline]
    pub fn expand(&self, amount: f64) -> UiRect {
        UiRect(
            UiPoint(self.0.0 - amount, self.0.1 - amount),
            UiSize(self.1.0 + amount*2.0, self.1.1 + amount*2.0),
        )
    }

    ///
    /// Returns this rectangle offset by the specified point
    ///
    #[inline]
    pub fn offset(&self, offset: UiPoint) -> UiRect {
        UiRect(self.0 + offset, self.1)
    }

    ///
    /// Returns a path that traces the outline of this rectangle
    ///
    /// The path consists of four straight line segments (represented as bezier curves with
    /// control points at the 1/3 and 2/3 points along each edge), running clockwise from
    /// the top-left corner and closing back at the start.
    ///
    pub fn to_path(&self) -> UiPath {
        let origin  = self.0;
        let size    = self.1;

        // The four corners of the rectangle
        let top_left        = origin;
        let top_right       = UiPoint(origin.0 + size.0, origin.1);
        let bottom_right    = UiPoint(origin.0 + size.0, origin.1 + size.1);
        let bottom_left     = UiPoint(origin.0, origin.1 + size.1);

        // Represents a straight line as a bezier curve, with the control points
        // placed at the 1/3 and 2/3 points along the line
        let line = |start: UiPoint, end: UiPoint| {
            let delta = end - start;

            (
                start + delta*(1.0/3.0),
                start + delta*(2.0/3.0),
                end,
            )
        };

        UiPath::from_points(top_left, [
            line(top_left, top_right),
            line(top_right, bottom_right),
            line(bottom_right, bottom_left),
            line(bottom_left, top_left),
        ])
    }
}

impl Geo for UiRect {
    type Point = UiPoint;
}

impl BoundingBox for UiRect {
    #[inline]
    fn from_min_max(min: UiPoint, max: UiPoint) -> UiRect {
        UiRect(min, UiSize(max.0 - min.0, max.1 - min.1))
    }

    #[inline]
    fn min(&self) -> UiPoint {
        self.0
    }

    #[inline]
    fn max(&self) -> UiPoint {
        UiPoint(self.0.0 + self.1.0, self.0.1 + self.1.1)
    }
}

impl HasBoundingBox for UiRect {
    fn get_bounding_box<Bounds: BoundingBox<Point=UiPoint>>(&self) -> Bounds {
        Bounds::from_min_max(self.min(), self.max())
    }
}

impl From<(UiPoint, UiSize)> for UiRect {
    #[inline]
    fn from((origin, size): (UiPoint, UiSize)) -> UiRect {
        UiRect(origin, size)
    }
}

impl From<UiRect> for (UiPoint, UiSize) {
    #[inline]
    fn from(rect: UiRect) -> (UiPoint, UiSize) {
        (rect.0, rect.1)
    }
}

impl From<UiRect> for Bounds<UiPoint> {
    #[inline]
    fn from(rect: UiRect) -> Bounds<UiPoint> {
        Bounds::from_min_max(rect.min(), rect.max())
    }
}

impl From<Bounds<UiPoint>> for UiRect {
    #[inline]
    fn from(bounds: Bounds<UiPoint>) -> UiRect {
        UiRect::from_min_max(bounds.min(), bounds.max())
    }
}
#[cfg(test)]
mod test {
    use super::*;
    use flo_curves::bezier::path::*;

    #[test]
    fn test_bounding_box() {
        let rect = UiRect(UiPoint(10.0, 20.0), UiSize(100.0, 50.0));

        // min/max
        assert_eq!(rect.min(), UiPoint(10.0, 20.0));
        assert_eq!(rect.max(), UiPoint(110.0, 70.0));

        // from_min_max round trip
        let rect2 = UiRect::from_min_max(UiPoint(10.0, 20.0), UiPoint(110.0, 70.0));
        assert_eq!(rect, rect2);

        // empty / is_empty
        let empty = <UiRect as BoundingBox>::empty();
        assert!(empty.is_empty());
        assert!(!rect.is_empty());

        // bounds_for_points
        let bounds = UiRect::bounds_for_points(vec![UiPoint(5.0, 5.0), UiPoint(-3.0, 10.0), UiPoint(7.0, 1.0)]);
        assert_eq!(bounds.min(), UiPoint(-3.0, 1.0));
        assert_eq!(bounds.max(), UiPoint(7.0, 10.0));

        // union_bounds
        let union = rect.union_bounds(UiRect(UiPoint(50.0, 60.0), UiSize(20.0, 20.0)));
        assert_eq!(union.min(), UiPoint(10.0, 20.0));
        assert_eq!(union.max(), UiPoint(110.0, 80.0));

        // overlaps
        assert!(rect.overlaps(&UiRect(UiPoint(50.0, 60.0), UiSize(20.0, 20.0))));
        assert!(!rect.overlaps(&UiRect(UiPoint(200.0, 200.0), UiSize(10.0, 10.0))));

        // contains
        assert!(rect.contains(UiPoint(50.0, 40.0)));
        assert!(!rect.contains(UiPoint(200.0, 40.0)));

        // HasBoundingBox
        let bounds: Bounds<UiPoint> = rect.get_bounding_box();
        assert_eq!(bounds, Bounds(UiPoint(10.0, 20.0), UiPoint(110.0, 70.0)));

        // Conversions
        let as_bounds: Bounds<UiPoint> = rect.into();
        assert_eq!(as_bounds, bounds);
        let back: UiRect = as_bounds.into();
        assert_eq!(back, rect);

        // transform_bounding_box_axis_aligned
        let transformed = transform_bounding_box_axis_aligned(&rect, &|p| p * 2.0);
        assert_eq!(transformed.min(), UiPoint(20.0, 40.0));
        assert_eq!(transformed.max(), UiPoint(220.0, 140.0));
    }

    #[test]
    fn test_to_path() {
        let rect = UiRect(UiPoint(10.0, 20.0), UiSize(100.0, 50.0));
        let path = rect.to_path();

        // The path starts at the top-left corner
        assert_eq!(path.start_point(), UiPoint(10.0, 20.0));

        // Four straight line segments
        let points: Vec<_> = path.points().collect();
        assert_eq!(points.len(), 4);

        // Helper matching the way to_path() computes control points
        let line = |start: UiPoint, end: UiPoint| {
            let delta = end - start;

            (
                start + delta*(1.0/3.0),
                start + delta*(2.0/3.0),
                end,
            )
        };

        let top_left      = UiPoint(10.0, 20.0);
        let top_right     = UiPoint(110.0, 20.0);
        let bottom_right  = UiPoint(110.0, 70.0);
        let bottom_left   = UiPoint(10.0, 70.0);

        // Top edge
        assert_eq!(points[0], line(top_left, top_right));

        // Right edge
        assert_eq!(points[1], line(top_right, bottom_right));

        // Bottom edge
        assert_eq!(points[2], line(bottom_right, bottom_left));

        // Left edge (closing back at the start)
        assert_eq!(points[3], line(bottom_left, top_left));

        // The path's bounding box matches the rectangle
        let bounds: Bounds<UiPoint> = path.bounding_box();
        assert_eq!(bounds.min(), UiPoint(10.0, 20.0));
        assert_eq!(bounds.max(), UiPoint(110.0, 70.0));
    }
}
