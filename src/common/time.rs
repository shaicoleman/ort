//! Portable wall-clock and monotonic timing.

use core::ops::Sub;
use core::time::Duration;

use crate::OrtResult;

#[derive(Copy, Clone, PartialEq, PartialOrd)]
pub struct Instant(std::time::SystemTime);

impl Instant {
    pub fn new(inner: std::time::SystemTime) -> Self {
        Self(inner)
    }
}

impl Sub for Instant {
    type Output = Duration;

    fn sub(self, rhs: Self) -> Self::Output {
        self.0.duration_since(rhs.0).unwrap_or(Duration::ZERO)
    }
}

#[derive(Copy, Clone)]
pub struct Ticks(std::time::Instant);

impl Ticks {
    pub fn now() -> Self {
        Self(std::time::Instant::now())
    }
}

#[derive(Copy, Clone)]
pub struct TscCalibration;

pub fn tsc_calibration() -> OrtResult<TscCalibration> {
    Ok(TscCalibration)
}

pub fn elapsed_duration(start: Ticks, end: Ticks, _calibration: TscCalibration) -> Duration {
    end.0.saturating_duration_since(start.0)
}
