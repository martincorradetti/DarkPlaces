//! How fast a demo is played, for the command `timedemo` and for benchmarks.
//!
//! Derived from `cl_demo.c`.

use std::cmp::Ordering;

/// Counts the frames, for the whole demo and for each second of it. A frame of the demo is
/// one message.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct Timer {
    /// When the first frame started that counts.
    pub start: f64,
    /// How many there were. This starts below zero, because the first ones don't count.
    pub frames: i32,
    /// When the next second starts, in the time of the demo.
    pub next_second: f64,
    /// How many frames there were in this second.
    pub second_frames: f64,
    /// When this second started.
    pub second_start: f64,
    /// The frames per second in the slowest second.
    pub slowest: f64,
    /// The same for the fastest one.
    pub fastest: f64,
    /// The sum of all seconds.
    pub total: f64,
    /// How many seconds there were.
    pub seconds: i32,
}

/// The smaller number, or the second one if they can't be compared.
fn least(a: f64, b: f64) -> f64 {
    if a < b { a } else { b }
}

/// The larger number, or the second one if they can't be compared.
fn most(a: f64, b: f64) -> f64 {
    if a > b { a } else { b }
}

impl Timer {
    /// Counts a frame. `now` is the real time, and `time` the one of the demo.
    pub fn frame(&mut self, now: f64, time: f64) {
        self.frames = self.frames.wrapping_add(1);
        self.second_frames += 1.0;
        if self.frames == 0 {
            // Loading everything took long, so it starts now.
            *self = Self {
                start: now,
                next_second: time + 1.0,
                second_start: now,
                ..Self::default()
            };
        }
        if time >= self.next_second {
            let speed = self.second_frames / (now - self.second_start);
            if self.seconds == 0 {
                (self.slowest, self.fastest) = (speed, speed);
            }
            self.second_start = now;
            self.slowest = least(self.slowest, speed);
            self.fastest = most(self.fastest, speed);
            self.total += speed;
            self.seconds = self.seconds.wrapping_add(1);
            self.second_frames = 0.0;
            self.next_second += 1.0;
        }
    }

    /// The results at the end of the demo.
    pub fn result(&self, now: f64) -> Speed {
        let time = now - self.start;
        let or_zero = |valid, value| if valid { value } else { 0.0 };
        Speed {
            frames: self.frames,
            time,
            average: or_zero(time > 0.0, f64::from(self.frames) / time),
            slowest: self.slowest,
            second: or_zero(self.seconds != 0, self.total / f64::from(self.seconds)),
            fastest: self.fastest,
        }
    }
}

/// How fast a demo was played.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Speed {
    /// How many frames it had.
    pub frames: i32,
    /// How long it took.
    pub time: f64,
    /// Frames per second.
    pub average: f64,
    /// Frames per second in the slowest second.
    pub slowest: f64,
    /// The average of all seconds.
    pub second: f64,
    /// Frames per second in the fastest second.
    pub fastest: f64,
}

/// What is best or worst in any of several runs. `None` if there are none.
fn extreme(runs: &[Speed], slow: fn(f64, f64) -> f64, fast: fn(f64, f64) -> f64) -> Option<Speed> {
    runs.iter().copied().reduce(|found, run| Speed {
        frames: slow(run.frames.into(), found.frames.into()) as i32,
        time: fast(run.time, found.time),
        average: slow(run.average, found.average),
        slowest: slow(run.slowest, found.slowest),
        second: slow(run.second, found.second),
        fastest: slow(run.fastest, found.fastest),
    })
}

/// The worst of each number in any of several runs. `None` if there are none.
pub fn worst(runs: &[Speed]) -> Option<Speed> {
    extreme(runs, least, most)
}

/// The best of each number.
pub fn best(runs: &[Speed]) -> Option<Speed> {
    extreme(runs, most, least)
}

/// The two runs in the middle, or twice the same, when they are sorted in this way.
fn middle(
    runs: &mut [Speed],
    order: impl FnMut(&Speed, &Speed) -> Ordering,
) -> Option<(Speed, Speed)> {
    runs.sort_unstable_by(order);
    let last = runs.len().checked_sub(1)?;
    Some((runs[last / 2], runs[runs.len() / 2]))
}

/// The median of each number. This changes the order of the runs. `None` if there are none.
pub fn median(runs: &mut [Speed]) -> Option<Speed> {
    let is_odd = runs.len() % 2 == 1;
    // Sorted as if there were no negative numbers.
    let (a, b) = middle(runs, |a, b| (a.frames as u32).cmp(&(b.frames as u32)))?;
    let frames = if is_odd {
        a.frames
    } else {
        a.frames.wrapping_add(b.frames) / 2
    };
    let mut number = |value: fn(&Speed) -> f64| {
        let (a, b) = middle(runs, |a, b| value(a).total_cmp(&value(b)))?;
        Some(if is_odd {
            value(&a)
        } else {
            (value(&a) + value(&b)) / 2.0
        })
    };
    Some(Speed {
        frames,
        time: number(|run| run.time)?,
        average: number(|run| run.average)?,
        slowest: number(|run| run.slowest)?,
        second: number(|run| run.second)?,
        fastest: number(|run| run.fastest)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seconds_are_counted_after_the_first_frames() {
        let mut timer = Timer {
            frames: -2,
            ..Timer::default()
        };
        for i in 0..42 {
            // The time in the demo is twice as fast.
            timer.frame(f64::from(i) * 0.125, f64::from(i) * 0.25);
        }
        assert_eq!((timer.frames, timer.start), (40, 0.125));
        let result = timer.result(5.125);
        assert_eq!((result.time, result.average), (5.0, 8.0));
        assert_eq!(
            (result.slowest, result.second, result.fastest),
            (8.0, 8.0, 8.0)
        );
        assert_eq!(timer.seconds, 10);
    }

    #[test]
    fn several_runs_have_a_summary() {
        let run = |number: i32| Speed {
            frames: number,
            time: f64::from(number),
            ..Speed::default()
        };
        let mut runs = [3, 1, 7, 2].map(run);
        let summary = |speed: Option<Speed>| speed.map(|speed| (speed.frames, speed.time));
        assert_eq!(summary(worst(&runs)), Some((1, 7.0)));
        assert_eq!(summary(best(&runs)), Some((7, 1.0)));
        assert_eq!(summary(median(&mut runs)), Some((2, 2.5)));
        assert_eq!(summary(median(&mut runs[1..])), Some((3, 3.0)));
        assert_eq!(median(&mut []), None);
    }
}
