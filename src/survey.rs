//! Many random trips across the network, to see how often the fastest plan on paper is the wrong
//! one to follow.

use std::sync::atomic::{AtomicUsize, Ordering};

use rayon::prelude::*;

use crate::csa::{Itinerary, NEVER, Query, Router};
use crate::delay::Rng;
use crate::report::change_slack;
use crate::sim::{Day, Scored, Settings, compare, evaluate, hindsight, percentile};

/// Arrival statistics of one plan, in seconds after departure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stats {
    /// Scheduled travel time.
    pub scheduled: i32,
    /// Median simulated travel time.
    pub p50: i32,
    /// 90th percentile simulated travel time.
    pub p90: i32,
}

/// One random trip.
#[derive(Clone, Debug)]
pub struct Row {
    /// The query, with the buffer of the fastest plan (zero).
    pub query: Query,
    /// Changes in the fastest plan.
    pub transfers: usize,
    /// The fastest plan on paper.
    pub fastest: Stats,
    /// The plan with the earliest 90th percentile arrival.
    pub best: Stats,
    /// The buffer the best plan was made with.
    pub best_buffer: i32,
    /// Travel time with every bus's real times known in advance, if computed.
    pub hindsight: Option<Stats>,
    /// For each change in the fastest plan: scheduled slack, samples that reached it, samples
    /// that made it.
    pub changes: Vec<(i32, u32, u32)>,
}

fn stats(arr: &[i32], depart: i32, scheduled: i32) -> Stats {
    let rel = |t: i32| if t == NEVER { NEVER } else { t - depart };
    Stats {
        scheduled: scheduled - depart,
        p50: rel(percentile(arr, 50.0)),
        p90: rel(percentile(arr, 90.0)),
    }
}

/// Picks `n` random trips between stops served on the day, leaving between `start` and `end`,
/// whose fastest plan has at least one change and takes at most `max_secs`, and compares plans
/// made with each of `buffers` for each. `progress` is called after each trip, from any thread.
#[allow(clippy::too_many_arguments)]
pub fn run(
    day: Day<'_>,
    settings: Settings,
    n: usize,
    (start, end): (i32, i32),
    max_secs: i32,
    buffers: &[i32],
    with_hindsight: bool,
    progress: impl Fn(usize) + Sync,
) -> Vec<Row> {
    let tt = day.tt;
    let mut served = vec![false; tt.n_stops];
    for c in &tt.conns {
        if (0..86_400).contains(&c.dep) {
            served[c.from as usize] |= c.board;
            served[c.to as usize] |= c.alight;
        }
    }
    let stops: Vec<u32> = (0..tt.n_stops as u32).filter(|&s| served[s as usize]).collect();
    // Pick the trips first, one after another, so that the set does not depend on threads.
    let mut rng = Rng::keyed(settings.seed, u64::MAX, 0);
    let mut router = Router::new(tt);
    let mut picked: Vec<(Query, Itinerary)> = Vec::new();
    for _ in 0..n.saturating_mul(50) {
        if picked.len() == n || stops.len() < 2 {
            break;
        }
        let from = stops[rng.below(stops.len() as u64) as usize];
        let to = stops[rng.below(stops.len() as u64) as usize];
        let depart = start + rng.below((end - start).max(1) as u64) as i32;
        let q = Query {
            from,
            to,
            depart,
            buffer: 0,
        };
        let Some(fast) = router.route(tt, q) else { continue };
        if from == to || fast.transfers() == 0 || fast.arrive - depart > max_secs {
            continue;
        }
        picked.push((q, fast));
    }
    let done = AtomicUsize::new(0);
    let settings = Settings {
        parallel: false,
        ..settings
    };
    picked
        .into_par_iter()
        .map(|(q, fast)| {
            let row = ride_one(day, settings, q, fast, buffers, with_hindsight);
            progress(done.fetch_add(1, Ordering::Relaxed) + 1);
            row
        })
        .collect()
}

fn ride_one(day: Day<'_>, settings: Settings, q: Query, fast: Itinerary, buffers: &[i32], with_hindsight: bool) -> Row {
    let depart = q.depart;
    let scored = compare(day, settings, q, buffers);
    // Ridden on its own, because compare may have merged it with a variant of itself.
    let f = Scored {
        buffer: 0,
        outcomes: evaluate(day, settings, q, &fast),
        itinerary: fast,
    };
    let best = &scored[0];
    let mut changes = Vec::new();
    for (k, slack) in change_slack(day, &f.itinerary).into_iter().enumerate() {
        let k = k as u32 + 1;
        let reached = f
            .outcomes
            .iter()
            .filter(|o| o.first_miss.is_none_or(|m| m >= k))
            .count() as u32;
        let made = f.outcomes.iter().filter(|o| o.first_miss.is_none_or(|m| m > k)).count() as u32;
        changes.push((slack, reached, made));
    }
    let hs = with_hindsight.then(|| {
        let h = hindsight(day, settings, q, 2 * (f.itinerary.arrive - depart) + 3600);
        stats(&h, depart, f.itinerary.arrive)
    });
    Row {
        query: q,
        transfers: f.itinerary.transfers(),
        fastest: stats(&f.arrivals(), depart, f.itinerary.arrive),
        best: stats(&best.arrivals(), depart, best.itinerary.arrive),
        best_buffer: best.buffer,
        hindsight: hs,
        changes,
    }
}
