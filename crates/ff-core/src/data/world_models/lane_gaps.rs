//! Lane counts read through short holes in the lane layer.
//!
//! The lane layer stores a segment only where OpenStreetMap tags the lanes,
//! so a wide road can have a stretch of a few hundred feet with no record.
//! Read through the leg's own count there, a five-lane freeway "narrowed to
//! two lanes" for 0.2 mile west of Phoenix and moved the truck out of the
//! left lane (brief 6 drive, 2026-12-10). A hole shorter than
//! [`SHORT_LANE_GAP_MI`] between two segments reads the lower count of its
//! two sides instead, so it can never invent a lane. Longer holes and the
//! ends of a leg keep the leg's count. The stored data does not change.

use super::{LaneSegment, Leg};

/// The longest hole in the lane layer read from the segments either side of
/// it. One mile is the bar the lane tool already uses for an off-and-on
/// (`OFF_AND_ON_MAX_MI` in ff-tools), where the truck never leaves the road.
pub const SHORT_LANE_GAP_MI: f64 = 1.0;

/// A stretch of a leg with a known lane count, in leg miles.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LanePiece {
    pub start_mi: f64,
    pub end_mi: f64,
    /// Lanes on the truck's side for the direction asked for.
    pub lanes: i64,
    pub divided: bool,
}

impl Leg {
    /// (lanes on the truck's side, divided) at `offset` leg miles, for a truck
    /// driving the leg `forward` (a to b) or back. None where the lane layer
    /// has no segment and no short hole covers the mile.
    pub fn lanes_toward(&self, offset: f64, forward: bool) -> Option<(i64, bool)> {
        // Called every frame and for every vehicle in traffic, so one pass
        // with no allocation: the segment under the mile, or the nearest
        // segment ending before it and the nearest starting after it.
        let mut before: Option<&LaneSegment> = None;
        let mut after: Option<&LaneSegment> = None;
        for segment in self.lane_segments() {
            if segment.start_mi <= offset && offset <= segment.end_mi {
                return Some((segment.your_side_toward(forward), segment.divided()));
            }
            if segment.end_mi < offset && before.is_none_or(|b| segment.end_mi > b.end_mi) {
                before = Some(segment);
            }
            if segment.start_mi > offset && after.is_none_or(|a| segment.start_mi < a.start_mi) {
                after = Some(segment);
            }
        }
        let (before, after) = (before?, after?);
        if after.start_mi - before.end_mi >= SHORT_LANE_GAP_MI {
            return None;
        }
        let (b, a) = (
            before.your_side_toward(forward),
            after.your_side_toward(forward),
        );
        Some(if a < b {
            (a, after.divided())
        } else {
            (b, before.divided())
        })
    }

    /// The leg's lane segments in leg-mile order, with each hole shorter
    /// than [`SHORT_LANE_GAP_MI`] between two of them filled by the lower
    /// count of its two sides.
    pub fn lane_pieces_toward(&self, forward: bool) -> Vec<LanePiece> {
        let mut segments: Vec<&LaneSegment> = self.lane_segments().iter().collect();
        segments.sort_by(|a, b| a.start_mi.total_cmp(&b.start_mi));
        let mut pieces: Vec<LanePiece> = Vec::with_capacity(segments.len() * 2);
        for segment in segments {
            let piece = LanePiece {
                start_mi: segment.start_mi,
                end_mi: segment.end_mi,
                lanes: segment.your_side_toward(forward),
                divided: segment.divided(),
            };
            if let Some(before) = pieces.last().copied() {
                let hole = piece.start_mi - before.end_mi;
                if hole > 0.0 && hole < SHORT_LANE_GAP_MI {
                    let lower = if piece.lanes < before.lanes {
                        piece
                    } else {
                        before
                    };
                    pieces.push(LanePiece {
                        start_mi: before.end_mi,
                        end_mi: piece.start_mi,
                        lanes: lower.lanes,
                        divided: lower.divided,
                    });
                }
            }
            pieces.push(piece);
        }
        pieces
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::world_models::CorridorDetail;

    fn segment(start_mi: f64, end_mi: f64, lanes: i64) -> LaneSegment {
        LaneSegment {
            start_mi,
            end_mi,
            lanes,
            oneway: true,
            ..Default::default()
        }
    }

    fn leg(segments: Vec<LaneSegment>) -> Leg {
        let mut leg =
            Leg::new("a", "b", 40.0, "I-10", "flat", Vec::new()).with_detail(CorridorDetail {
                lane_segments: segments,
                ..Default::default()
            });
        leg.lanes = 2;
        leg
    }

    #[test]
    fn a_short_hole_reads_the_lower_side_and_a_long_one_reads_nothing() {
        // Buckeye to Phoenix, mile 18.8 to 19.0: five lanes, a hole, six.
        let leg = leg(vec![
            segment(17.3, 18.8, 5),
            segment(19.0, 19.7, 6),
            segment(21.0, 22.0, 3),
            segment(22.9, 30.0, 4),
        ]);
        assert_eq!(leg.lanes_toward(18.9, true), Some((5, true)));
        assert_eq!(leg.lanes_toward(18.9, false), Some((5, true)));
        // 1.3 miles: not short, so the leg's own count answers there.
        assert_eq!(leg.lanes_toward(20.3, true), None);
        // The lower side wins whichever side it is on.
        assert_eq!(leg.lanes_toward(22.5, true), Some((3, true)));
        // Past the last segment: the leg's end, not a hole.
        assert_eq!(leg.lanes_toward(35.0, true), None);
        assert_eq!(leg.lanes_toward(19.2, true), Some((6, true)));
    }
}
