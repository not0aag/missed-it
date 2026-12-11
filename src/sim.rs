//! Riding a plan many times through simulated delays.
//!
//! In each sample every run gets its own realized times from the [`DelayModel`]. A rider then
//! follows the plan leg by leg. When a bus has already left by the time they reach the stop, they
//! count a miss and plan again from where they stand, with the scheduled timetable and without
//! the bus they just missed, because that is all a rider without live arrival data can do.
//!
//! The same samples, and so the same delays, are used for every plan compared for one query.
//! Differences between plans are then differences in the plans and not in the luck of the draw.

use std::collections::HashMap;

use rayon::prelude::*;

use crate::csa::{Itinerary, Leg, NEVER, Query, Router};
use crate::delay::DelayModel;
use crate::gtfs::Feed;
use crate::timetable::{Connection, Timetable, sort_connections};

/// Samples handed to a thread at a time. Each sample takes microseconds, so smaller batches spend
/// more time waking threads than riding buses.
const SAMPLES_PER_TASK: usize = 64;

/// Gives up after this many misses in one sample and counts the rider as stranded.
const MAX_MISSES: u32 = 12;

/// A feed and one day's timetable.
#[derive(Clone, Copy, Debug)]
pub struct Day<'a> {
    /// The feed.
    pub feed: &'a Feed,
    /// The day's timetable built from it.
    pub tt: &'a Timetable,
}

/// Settings for a Monte Carlo run.
#[derive(Clone, Copy, Debug)]
pub struct Settings {
    /// The delay model.
    pub model: DelayModel,
    /// Seed for every random draw.
    pub seed: u64,
    /// Number of samples.
    pub samples: u32,
    /// Spread the samples over threads. Turn this off when the caller is already parallel, as
    /// the survey is: rayon's nested tasks are correct but spend more time waking threads than
    /// working.
    pub parallel: bool,
}

/// Maps `f` over the samples, in parallel or not, keeping sample order. `init` makes per-thread
/// scratch space.
fn per_sample<T, S, R>(settings: Settings, init: impl Fn() -> S + Sync + Send, f: R) -> Vec<T>
where
    T: Send,
    R: Fn(&mut S, u32) -> T + Sync + Send,
{
    if settings.parallel {
        (0..settings.samples)
            .into_par_iter()
            .with_min_len(SAMPLES_PER_TASK)
            .map_init(init, f)
            .collect()
    } else {
        let mut scratch = init();
        (0..settings.samples).map(|s| f(&mut scratch, s)).collect()
    }
}

/// The realized times of trips in one sample, made on demand and kept.
struct Realized<'a> {
    day: Day<'a>,
    settings: Settings,
    sample: u64,
    cache: HashMap<(u32, i32), Vec<(i32, i32)>>,
}

impl<'a> Realized<'a> {
    fn new(day: Day<'a>, settings: Settings, sample: u64) -> Realized<'a> {
        Realized {
            day,
            settings,
            sample,
            cache: HashMap::new(),
        }
    }

    fn times(&mut self, run: u32) -> &[(i32, i32)] {
        let r = self.day.tt.runs[run as usize];
        self.trip_times(r.trip, r.offset)
    }

    /// A trip's realized times. A vehicle's earlier trips are realized first, because their
    /// lateness carries into this one.
    fn trip_times(&mut self, trip: u32, offset: i32) -> &[(i32, i32)] {
        let feed = self.day.feed;
        let mut chain = vec![trip];
        while let Some(p) = feed.trips[chain[chain.len() - 1] as usize].continues {
            if self.cache.contains_key(&(p, offset)) {
                break;
            }
            chain.push(p);
        }
        for &t in chain.iter().rev() {
            if self.cache.contains_key(&(t, offset)) {
                continue;
            }
            let trip = &feed.trips[t as usize];
            let ready = trip
                .continues
                .and_then(|p| self.cache.get(&(p, offset)))
                .and_then(|v| v.last())
                .map(|x| x.0);
            // The key must not depend on run numbering, which changes with the query date.
            let key = (u64::from(t) << 2) | (offset / 86_400 + 1) as u64;
            let mut out = Vec::with_capacity(trip.stop_times.len());
            self.settings.model.realize(
                self.settings.seed,
                self.sample,
                key,
                &feed.stop_times[trip.stop_times.clone()],
                offset,
                ready,
                &mut out,
            );
            self.cache.insert((t, offset), out);
        }
        &self.cache[&(trip, offset)]
    }
}

/// What happened to the rider in one sample.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Outcome {
    /// Arrival at the destination, or [`NEVER`] if stranded.
    pub arrive: i32,
    /// Buses missed along the way.
    pub misses: u32,
    /// Index of the first ride of the original plan that was missed, if any. Ride 0 is the first
    /// boarding, ride 1 the first change, and so on.
    pub first_miss: Option<u32>,
}

/// Follows `plan` through one sample's delays, replanning after each miss.
fn ride(day: Day<'_>, router: &mut Router, real: &mut Realized<'_>, q: Query, plan: &Itinerary) -> Outcome {
    let conns = &day.tt.conns;
    let mut itinerary = plan.clone();
    let mut t = q.depart;
    let mut banned = Vec::new();
    let mut first_miss = None;
    let mut original = true;
    'replan: loop {
        let legs: Vec<(u32, Leg)> = itinerary.rides_with_walks().collect();
        for (k, leg) in legs {
            match leg {
                Leg::Walk { secs, .. } => t += secs,
                Leg::Ride {
                    run,
                    board,
                    alight,
                    stay,
                } => {
                    let (b, a): (Connection, Connection) = (conns[board as usize], conns[alight as usize]);
                    let times = real.times(run);
                    let (dep, arr) = (times[b.hop as usize].1, times[a.hop as usize + 1].0);
                    // Lateness carries over from the previous trip, so a rider who stays aboard is
                    // always there when the bus leaves.
                    debug_assert!(!stay || t <= dep);
                    if stay || t <= dep {
                        t = arr;
                        continue;
                    }
                    if original {
                        first_miss = Some(k);
                    }
                    original = false;
                    banned.push(run);
                    let misses = banned.len() as u32;
                    if misses > MAX_MISSES {
                        return Outcome {
                            arrive: NEVER,
                            misses,
                            first_miss,
                        };
                    }
                    // The rider stands at the stop until the bus is due, then gives up on it.
                    t = t.max(b.dep);
                    let again = Query {
                        from: b.from,
                        depart: t,
                        ..q
                    };
                    match router.route_avoiding(day.tt, again, &banned) {
                        Some(j) => {
                            itinerary = j;
                            continue 'replan;
                        }
                        None => {
                            return Outcome {
                                arrive: NEVER,
                                misses,
                                first_miss,
                            };
                        }
                    }
                }
            }
        }
        return Outcome {
            arrive: t,
            misses: banned.len() as u32,
            first_miss,
        };
    }
}

impl Itinerary {
    /// Legs paired with the number of the boarding they belong to. A walk belongs to the boarding
    /// after it, and staying aboard to the boarding before it.
    fn rides_with_walks(&self) -> impl Iterator<Item = (u32, Leg)> + '_ {
        let mut k = 0;
        self.legs.iter().map(move |&l| match l {
            Leg::Ride { stay: true, .. } => (k.max(1) - 1, l),
            Leg::Ride { stay: false, .. } => {
                k += 1;
                (k - 1, l)
            }
            Leg::Walk { .. } => (k, l),
        })
    }
}

/// Rides `plan` once per sample, in parallel. Results are in sample order and do not depend on
/// the number of threads.
pub fn evaluate(day: Day<'_>, settings: Settings, q: Query, plan: &Itinerary) -> Vec<Outcome> {
    per_sample(
        settings,
        || Router::new(day.tt),
        |router, s| {
            let mut real = Realized::new(day, settings, u64::from(s));
            ride(day, router, &mut real, q, plan)
        },
    )
}

/// The earliest arrival a rider could manage in each sample if they knew every bus's real times in
/// advance and needed no buffer. No app can do this well; it is the bound that live arrival
/// predictions approach as they get better.
pub fn hindsight(day: Day<'_>, settings: Settings, q: Query, horizon: i32) -> Vec<i32> {
    let tt = day.tt;
    // Runs that are scheduled to be moving at some point in the window, allowing for lateness.
    let (lo, hi) = (q.depart - 3600, q.depart + horizon);
    let runs: Vec<u32> = (0..tt.runs.len() as u32)
        .filter(|&r| {
            let run = tt.runs[r as usize];
            let st = &day.feed.stop_times[day.feed.trips[run.trip as usize].stop_times.clone()];
            st[st.len() - 1].arr + run.offset >= lo && st[0].dep + run.offset <= hi
        })
        .collect();
    per_sample(
        settings,
        || (Router::new(tt), tt.clone()),
        |(router, real_tt), s| {
            let mut real = Realized::new(day, settings, u64::from(s));
            real_tt.conns.clear();
            for &r in &runs {
                let run = tt.runs[r as usize];
                let st = &day.feed.stop_times[day.feed.trips[run.trip as usize].stop_times.clone()];
                let times = real.times(r).to_vec();
                for hop in 0..st.len() - 1 {
                    real_tt.conns.push(Connection {
                        dep: times[hop].1,
                        arr: times[hop + 1].0,
                        from: st[hop].stop,
                        to: st[hop + 1].stop,
                        run: r,
                        hop: hop as u32,
                        board: st[hop].pickup,
                        alight: st[hop + 1].drop_off,
                    });
                }
            }
            sort_connections(&mut real_tt.conns);
            router
                .route(real_tt, Query { buffer: 0, ..q })
                .map_or(NEVER, |j| j.arrive)
        },
    )
}

/// The `p`th percentile (0 to 100) of `xs`, nearest rank. `xs` need not be sorted. `NEVER` sorts
/// last, so a percentile that lands among stranded samples comes back as `NEVER`.
pub fn percentile(xs: &[i32], p: f64) -> i32 {
    if xs.is_empty() {
        return NEVER;
    }
    let mut v = xs.to_vec();
    v.sort_unstable();
    let rank = ((p / 100.0) * v.len() as f64).ceil().max(1.0) as usize;
    v[rank.min(v.len()) - 1]
}

/// A plan and how it fared.
#[derive(Clone, Debug)]
pub struct Scored {
    /// Smallest change buffer that produced this plan.
    pub buffer: i32,
    /// The plan.
    pub itinerary: Itinerary,
    /// One outcome per sample.
    pub outcomes: Vec<Outcome>,
}

impl Scored {
    /// Arrival times, one per sample.
    pub fn arrivals(&self) -> Vec<i32> {
        self.outcomes.iter().map(|o| o.arrive).collect()
    }

    /// Fraction of samples in which the rider made boarding `k` of the plan, and so every change
    /// before it. Boarding 0 is the first bus.
    pub fn made(&self, k: u32) -> f64 {
        let n = self
            .outcomes
            .iter()
            .filter(|o| o.first_miss.is_none_or(|m| m > k))
            .count();
        n as f64 / self.outcomes.len().max(1) as f64
    }

    /// Fraction of samples in which everything went to plan.
    pub fn clean(&self) -> f64 {
        let n = self.outcomes.iter().filter(|o| o.misses == 0).count();
        n as f64 / self.outcomes.len().max(1) as f64
    }
}

/// The distinct plans found with each buffer in `buffers`, each ridden through the same samples.
/// Two plans that arrive at the same time in every sample are the same for the rider, and only
/// the one found with the smaller buffer is kept. Sorted by 90th percentile arrival, then median,
/// then scheduled arrival.
pub fn compare(day: Day<'_>, settings: Settings, q: Query, buffers: &[i32]) -> Vec<Scored> {
    let mut router = Router::new(day.tt);
    let mut plans: Vec<(i32, Itinerary)> = Vec::new();
    for &b in buffers {
        if let Some(j) = router.route(day.tt, Query { buffer: b, ..q }) {
            if !plans.iter().any(|(_, p)| p.signature() == j.signature()) {
                plans.push((b, j));
            }
        }
    }
    let rank = |s: &Scored| {
        let a = s.arrivals();
        (percentile(&a, 90.0), percentile(&a, 50.0), s.itinerary.arrive)
    };
    let mut scored: Vec<Scored> = plans
        .into_iter()
        .map(|(buffer, itinerary)| {
            // Replanning uses the same buffer the plan was made with.
            let outcomes = evaluate(day, settings, Query { buffer, ..q }, &itinerary);
            Scored {
                buffer,
                itinerary,
                outcomes,
            }
        })
        .collect();
    let mut seen: Vec<Vec<i32>> = Vec::new();
    scored.retain(|s| {
        let a = s.arrivals();
        if seen.contains(&a) {
            return false;
        }
        seen.push(a);
        true
    });
    scored.sort_by_cached_key(rank);
    scored
}

/// Departure lateness in seconds at every timepoint of every trip scheduled on the day, over
/// `settings.samples` samples. This is what the delay model claims about the network, in the form
/// operators report it.
pub fn timepoint_lateness(day: Day<'_>, settings: Settings) -> Vec<i32> {
    let feed = day.feed;
    let trips: Vec<u32> = (0..feed.trips.len() as u32)
        .filter(|&t| feed.services[feed.trips[t as usize].service as usize].runs_on(day.tt.date))
        .collect();
    let per_sample: Vec<Vec<i32>> = (0..settings.samples)
        .into_par_iter()
        .map(|s| {
            let mut real = Realized::new(day, settings, u64::from(s));
            let mut out = Vec::new();
            for &t in &trips {
                let st = &feed.stop_times[feed.trips[t as usize].stop_times.clone()];
                let times = real.trip_times(t, 0);
                out.extend(
                    st.iter()
                        .zip(times)
                        .filter(|(x, _)| x.timepoint)
                        .map(|(x, y)| y.1 - x.dep),
                );
            }
            out
        })
        .collect();
    per_sample.concat()
}
