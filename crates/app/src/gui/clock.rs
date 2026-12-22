//! Time between frames. The screen shows them in an even rhythm although a thread never
//! wakes up evenly, so movement follows that rhythm and not the moment we woke up.

use std::time::Instant;

/// One long hitch must not throw anything across the view.
const LONGEST: f64 = 0.1;
/// How strongly a frame that came early or late pulls on the time and on the rhythm.
/// Together they settle within a fraction of a second and never swing.
const PULL: f64 = 0.1;
const DRIFT: f64 = PULL * PULL / 4.0;

#[derive(Debug, Default)]
pub struct Clock {
    last: Option<Instant>,
    rate: Option<u32>,
    /// Seconds from one frame to the next: first as the screen reports it, then as
    /// measured, because a graphics driver may set a slower pace.
    period: Option<f64>,
    error: f64,
}
impl Clock {
    pub fn set_rate(&mut self, millihertz: Option<u32>) {
        let rate = millihertz.filter(|r| *r > 20_000);
        if rate != self.rate {
            let period = rate.map(|r| 1000.0 / f64::from(r));
            *self = Self { last: self.last, rate, period, error: 0.0 };
        }
    }
    pub fn period(&self) -> f64 {
        self.period.unwrap_or(1.0 / 60.0)
    }
    /// The picture stood still, so the next frame starts a new count.
    pub fn rest(&mut self) {
        self.last = None;
        self.error = 0.0;
    }
    pub fn tick(&mut self) -> f64 {
        let now = Instant::now();
        let real = self.last.replace(now).map(|t| (now - t).as_secs_f64());
        self.smooth(real)
    }
    fn smooth(&mut self, real: Option<f64>) -> f64 {
        let Some(real) = real else { return self.period() };
        if real >= LONGEST {
            self.error = 0.0;
            return LONGEST;
        }
        let Some(period) = self.period else { return real };
        let wanted = real + self.error;
        let count = (wanted / period).round().max(1.0);
        let off = wanted - count * period;
        if off.abs() > 0.45 * period {
            // No rhythm to be found here.
            self.error = 0.0;
            return wanted.max(0.0);
        }
        let used = count * period + off * PULL;
        self.error = wanted - used;
        if count == 1.0 {
            let slowest = 1000.0 / f64::from(self.rate.unwrap_or(60_000)) * 1.5;
            self.period = Some((period + off * DRIFT).clamp(slowest / 3.0, slowest));
        }
        used
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Frames that come at `hertz`, each up to a fifth of a refresh early or late.
    fn run(clock: &mut Clock, hertz: f64, frames: i32) -> Vec<(f64, f64)> {
        let noise = |i: i32| f64::from(i * 7919 % 101) / 101.0 * 0.4 - 0.2;
        let step = |i: i32| (1.0 + noise(i + 1) - noise(i)) / hertz;
        (0..frames).map(|i| (step(i), clock.smooth(Some(step(i))))).collect()
    }
    #[test]
    fn small_delays_do_not_shake_the_picture_or_lose_time() {
        let mut clock = Clock::default();
        clock.set_rate(Some(155_000));
        // The reported rate, and a driver that holds programs at 150 frames.
        for hertz in [155.0, 150.0, 143.98] {
            let all = run(&mut clock, hertz, 1000);
            for (i, (_, dt)) in all.iter().enumerate().skip(150) {
                assert!((dt * hertz - 1.0).abs() < 0.04, "frame {i} moved by {} at {hertz}", dt * hertz);
            }
            let lost: f64 = all.iter().map(|(real, dt)| real - dt).sum();
            assert!(lost.abs() < 0.01, "lost {lost} s at {hertz}");
        }
        let period = clock.period();
        assert!((clock.smooth(Some(period * 3.02)) / period - 3.0).abs() < 0.1, "a missed refresh counts");
        assert_eq!(clock.smooth(Some(5.0)), LONGEST);
    }
}
