use super::ui_point::*;

use flo_curves::geo::*;
use flo_curves::bezier::*;
use flo_curves::bezier::path::*;

use serde::*;
use std::vec;

///
/// A bezier path in the user interface
///
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct UiPath {
    points: (UiPoint, Vec<(UiPoint, UiPoint, UiPoint)>),
}

impl UiPath {
    ///
    /// Creates a UiPath from a set of curves
    ///
    pub fn from_curves(curves: &Vec<Curve<UiPoint>>) -> Self {
        let start_point = curves[0].start_point();
        let mut points  = vec![];

        for c in curves.iter() {
            let (_, (cp1, cp2), ep) = c.all_points();

            points.push((cp1, cp2, ep));
        }

        Self {
            points: (start_point, points)
        }
    }
}

impl Geo for UiPath {
    type Point = UiPoint;
}

impl BezierPath for UiPath {
    type PointIter  = vec::IntoIter<(UiPoint, UiPoint, UiPoint)>;

    ///
    /// Retrieves the initial point of this path
    /// 
    fn start_point(&self) -> UiPoint {
        self.points.0
    }

    ///
    /// Retrieves an iterator over the points in this path
    /// 
    fn points(&self) -> Self::PointIter {
        self.points.1.clone().into_iter()
    }
}

impl BezierPathFactory for UiPath {
    ///
    /// Creates a new instance of this path from a set of points
    /// 
    fn from_points<FromIter: IntoIterator<Item=(UiPoint, UiPoint, UiPoint)>>(start_point: Self::Point, points: FromIter) -> Self {
        UiPath {
            points: (start_point, points.into_iter().collect())
        }
    }
}
