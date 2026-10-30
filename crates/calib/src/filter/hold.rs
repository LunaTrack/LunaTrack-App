//! The "no filter" filter.

use super::AxisFilter;

/// Outputs the last raw sample unchanged (0 before the first one).
#[derive(Debug, Default)]
pub struct Hold {
    last: f32,
}

impl AxisFilter for Hold {
    fn ingest(&mut self, x: f32, _t: f64) {
        self.last = x;
    }

    fn output(&mut self, _t: f64) -> f32 {
        self.last
    }

    fn reset(&mut self) {
        self.last = 0.0;
    }
}
