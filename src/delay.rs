//! A made-up but explicit model of how late buses run.
//!
//! There is no observed delay data in a static GTFS feed, so this model is an assumption, and the
//! README shows how the answers move when its parameters move. What it does capture are the three
//! things about bus lateness that matter for a missed connection:
//!
//! 1. Buses leave the first stop a little late, never early. The start delay is exponential, or
//!    the lateness the vehicle brings from its previous trip if that is worse.
//! 2. Lateness builds up along the route. Each hop adds a random amount whose mean and variance grow
//!    with the scheduled running time of the hop, a random walk with drift.
//! 3. A bus that is early at a timepoint waits there until its scheduled time, and between
//!    timepoints it may run early. Timepoints are the times the schedule promises, and the GTFS
//!    `timepoint` column says which stops they are.
//!
//! Every draw comes from a counter-based stream keyed by (seed, sample, run), so the delays of a
//! run in a sample do not depend on which other runs were looked at, in which order, or on which
//! thread.

use crate::gtfs::StopTime;

/// Parameters of the delay model. Times are in seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DelayModel {
    /// Mean of the exponential delay leaving the first stop.
    pub start_mean: f64,
    /// Lateness gained per scheduled minute of running, on average.
    pub drift: f64,
    /// Standard deviation gained per square root of a scheduled minute.
    pub sigma: f64,
    /// Multiplies all three above. 0 means buses keep exactly to time.
    pub scale: f64,
}

impl Default for DelayModel {
    fn default() -> Self {
        DelayModel {
            start_mean: 90.0,
            drift: 1.0,
            sigma: 25.0,
            scale: 1.0,
        }
    }
}

impl DelayModel {
    /// The realized arrival and departure times of one run's stops. `times` are the scheduled stop
    /// times, `offset` the run's day offset, and `key` identifies the run within the sample.
    /// `ready` is when the vehicle got to the first stop at the end of its previous trip, if it ran
    /// one.
    #[allow(clippy::too_many_arguments)]
    pub fn realize(
        &self,
        seed: u64,
        sample: u64,
        key: u64,
        times: &[StopTime],
        offset: i32,
        ready: Option<i32>,
        out: &mut Vec<(i32, i32)>,
    ) {
        out.clear();
        out.reserve(times.len());
        let mut rng = Rng::keyed(seed, sample, key);
        let k = self.scale;
        let mut delay = if k > 0.0 {
            rng.exponential() * self.start_mean * k
        } else {
            0.0
        };
        if let (Some(r), Some(first)) = (ready, times.first()) {
            delay = delay.max(f64::from(r - first.dep - offset));
        }
        let mut prev_dep = i32::MIN;
        for (i, st) in times.iter().enumerate() {
            if i > 0 {
                let minutes = f64::from(st.arr - times[i - 1].dep) / 60.0;
                if k > 0.0 {
                    delay += k * (self.drift * minutes + self.sigma * minutes.sqrt() * rng.normal());
                }
            }
            // A bus cannot reach a stop before it left the previous one.
            let arr = (st.arr + offset + delay.round() as i32).max(prev_dep);
            delay = f64::from(arr - st.arr - offset);
            let mut dep = arr + (st.dep - st.arr);
            if st.timepoint && dep < st.dep + offset {
                dep = st.dep + offset;
                delay = f64::from(dep - st.dep - offset);
            }
            out.push((arr, dep));
            prev_dep = dep;
        }
    }
}

/// SplitMix64 (Steele, Lea and Flood, "Fast splittable pseudorandom number generators", OOPSLA
/// 2014). Small, fast, and good enough that its output passes BigCrush, which is plenty for a
/// simulation that draws a few thousand numbers per stream.
#[derive(Clone, Debug)]
pub struct Rng(u64);

const GOLDEN: u64 = 0x9e37_79b9_7f4a_7c15;

fn mix(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

impl Rng {
    /// A generator seeded directly.
    pub fn new(seed: u64) -> Rng {
        Rng(seed)
    }

    /// A generator for one (seed, sample, key) triple. The three are hashed in turn so that
    /// neighbouring samples and keys give unrelated streams.
    pub fn keyed(seed: u64, sample: u64, key: u64) -> Rng {
        Rng(mix(mix(mix(seed ^ GOLDEN) ^ sample) ^ key))
    }

    /// The next 64 random bits.
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(GOLDEN);
        mix(self.0)
    }

    /// Uniform on [0, 1), with 53 random bits.
    pub fn uniform(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 * (1.0 / (1u64 << 53) as f64)
    }

    /// Uniform integer in `0..n`. Lemire's multiply and shift; the bias for the small `n` used here
    /// is below 2^-40.
    pub fn below(&mut self, n: u64) -> u64 {
        ((u128::from(self.next_u64()) * u128::from(n)) >> 64) as u64
    }

    /// Exponential with mean 1.
    pub fn exponential(&mut self) -> f64 {
        -(1.0 - self.uniform()).ln()
    }

    /// Standard normal, by the Box-Muller transform. One of each pair is thrown away, which keeps
    /// the generator stateless apart from its counter.
    pub fn normal(&mut self) -> f64 {
        let u = 1.0 - self.uniform();
        let v = self.uniform();
        (-2.0 * u.ln()).sqrt() * (std::f64::consts::TAU * v).cos()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(arr: i32, dep: i32, timepoint: bool) -> StopTime {
        StopTime {
            stop: 0,
            arr,
            dep,
            timepoint,
            pickup: true,
            drop_off: true,
        }
    }

    fn trip() -> Vec<StopTime> {
        vec![
            st(0, 0, true),
            st(300, 300, false),
            st(600, 660, true),
            st(900, 900, false),
            st(1500, 1500, true),
        ]
    }

    #[test]
    fn scale_zero_keeps_to_time() {
        let m = DelayModel {
            scale: 0.0,
            ..DelayModel::default()
        };
        let mut out = Vec::new();
        m.realize(1, 2, 3, &trip(), 86_400, None, &mut out);
        let want: Vec<(i32, i32)> = trip().iter().map(|s| (s.arr + 86_400, s.dep + 86_400)).collect();
        assert_eq!(out, want);
    }

    #[test]
    fn holds_at_timepoints_and_never_goes_backwards() {
        let m = DelayModel {
            start_mean: 30.0,
            drift: -20.0,
            sigma: 60.0,
            scale: 1.0,
        };
        let t = trip();
        let mut out = Vec::new();
        let mut early_between = 0;
        for sample in 0..2000 {
            m.realize(7, sample, 0, &t, 0, None, &mut out);
            for (i, (&(a, d), s)) in out.iter().zip(&t).enumerate() {
                assert!(d >= a);
                if i > 0 {
                    assert!(a >= out[i - 1].1);
                }
                if s.timepoint {
                    assert!(d >= s.dep, "left timepoint {i} early in sample {sample}");
                } else if d < s.dep {
                    early_between += 1;
                }
            }
        }
        // With a strong negative drift, buses do run early between timepoints.
        assert!(early_between > 500, "{early_between}");
    }

    #[test]
    fn streams_depend_only_on_their_key() {
        let m = DelayModel::default();
        let (mut a, mut b) = (Vec::new(), Vec::new());
        m.realize(42, 5, 9, &trip(), 0, None, &mut a);
        m.realize(42, 6, 9, &trip(), 0, None, &mut b);
        m.realize(42, 5, 9, &trip(), 0, None, &mut b);
        assert_eq!(a, b);
        m.realize(42, 5, 10, &trip(), 0, None, &mut b);
        assert_ne!(a, b);
    }

    #[test]
    fn late_vehicle_starts_late() {
        let m = DelayModel {
            scale: 0.0,
            ..DelayModel::default()
        };
        let mut out = Vec::new();
        m.realize(1, 1, 1, &trip(), 0, Some(200), &mut out);
        assert_eq!(out[0], (200, 200));
        // The timepoint at 600/660 absorbs the 200 seconds.
        assert_eq!(out[2], (800, 860));
        m.realize(1, 1, 1, &trip(), 0, Some(-50), &mut out);
        assert_eq!(out[0], (0, 0));
    }

    #[test]
    fn moments() {
        let mut r = Rng::new(1);
        let n = 200_000;
        let (mut s1, mut s2, mut e) = (0.0, 0.0, 0.0);
        for _ in 0..n {
            let x = r.normal();
            s1 += x;
            s2 += x * x;
            e += r.exponential();
        }
        let n = f64::from(n);
        assert!((s1 / n).abs() < 0.01);
        assert!((s2 / n - 1.0).abs() < 0.02);
        assert!((e / n - 1.0).abs() < 0.01);
        let mut counts = [0u32; 7];
        for _ in 0..70_000 {
            counts[r.below(7) as usize] += 1;
        }
        assert!(counts.iter().all(|&c| (9_400..10_600).contains(&c)), "{counts:?}");
    }
}
