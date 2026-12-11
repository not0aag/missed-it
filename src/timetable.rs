//! One day's timetable as a sorted list of connections, plus walking links between nearby stops.
//!
//! A connection is one vehicle moving from one stop to the next without stopping. The Connection
//! Scan Algorithm needs nothing else: every connection of the day in order of departure, and for
//! each stop the stops a rider can walk to.

use crate::date::Date;
use crate::gtfs::Feed;

/// A trip as it runs on a particular day. Trips from the previous service day that run past
/// midnight are shifted back by 24 hours so that every time is on the query day's clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Run {
    /// Index into [`Feed::trips`].
    pub trip: u32,
    /// Seconds added to the feed's times: -86400, 0 or 86400.
    pub offset: i32,
}

/// One hop of one run, from a stop to the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Connection {
    /// Scheduled departure from `from`.
    pub dep: i32,
    /// Scheduled arrival at `to`.
    pub arr: i32,
    /// Stop departed.
    pub from: u32,
    /// Stop reached.
    pub to: u32,
    /// Index into [`Timetable::runs`].
    pub run: u32,
    /// Position of `from` within the trip's stop times; `to` is at `hop + 1`.
    pub hop: u32,
    /// Riders may board at `from`.
    pub board: bool,
    /// Riders may get off at `to`.
    pub alight: bool,
}

/// How riders walk between stops.
#[derive(Clone, Copy, Debug)]
pub struct Walking {
    /// Longest walk between two stops, in metres of straight line.
    pub max_metres: f64,
    /// Walking speed in metres per second.
    pub speed: f64,
    /// Street distance over straight-line distance. Grid streets give about 1.3.
    pub detour: f64,
}

impl Default for Walking {
    fn default() -> Self {
        Walking {
            max_metres: 400.0,
            speed: 1.3,
            detour: 1.3,
        }
    }
}

/// Walking links, stored as one list per stop.
#[derive(Clone, Debug, Default)]
pub struct Footpaths {
    start: Vec<u32>,
    links: Vec<(u32, i32)>,
}

impl Footpaths {
    /// Builds footpaths from explicit `(from, to, seconds)` links. Each link is one way.
    pub fn from_links(n_stops: usize, mut links: Vec<(u32, u32, i32)>) -> Footpaths {
        links.sort_unstable();
        let mut start = vec![0u32; n_stops + 1];
        for &(a, _, _) in &links {
            start[a as usize + 1] += 1;
        }
        for i in 0..n_stops {
            start[i + 1] += start[i];
        }
        Footpaths {
            start,
            links: links.into_iter().map(|(_, b, s)| (b, s)).collect(),
        }
    }

    /// Links every pair of stops within `walking.max_metres` of each other, in both directions.
    pub fn near(feed: &Feed, walking: Walking) -> Footpaths {
        let n = feed.stops.len();
        // Sweep stops in order of latitude so each stop only looks at its band of neighbours.
        let mut order: Vec<u32> = (0..n as u32).collect();
        order.sort_by(|&a, &b| feed.stops[a as usize].lat.total_cmp(&feed.stops[b as usize].lat));
        let band = walking.max_metres / METRES_PER_DEGREE;
        let mut links = Vec::new();
        for (k, &a) in order.iter().enumerate() {
            let sa = &feed.stops[a as usize];
            for &b in &order[k + 1..] {
                let sb = &feed.stops[b as usize];
                if sb.lat - sa.lat > band {
                    break;
                }
                let d = metres(sa.lat, sa.lon, sb.lat, sb.lon);
                if d <= walking.max_metres {
                    let secs = (d * walking.detour / walking.speed).ceil().max(1.0) as i32;
                    links.push((a, b, secs));
                    links.push((b, a, secs));
                }
            }
        }
        Footpaths::from_links(n, links)
    }

    /// The stops reachable on foot from `stop`, with walking times in seconds.
    pub fn from(&self, stop: u32) -> &[(u32, i32)] {
        let s = stop as usize;
        &self.links[self.start[s] as usize..self.start[s + 1] as usize]
    }

    /// Walking time from `a` to `b`, if they are linked.
    pub fn between(&self, a: u32, b: u32) -> Option<i32> {
        self.from(a).iter().find(|l| l.0 == b).map(|l| l.1)
    }

    /// Number of one-way links.
    pub fn len(&self) -> usize {
        self.links.len()
    }

    /// Whether there are no links at all.
    pub fn is_empty(&self) -> bool {
        self.links.is_empty()
    }
}

/// How far past the query day's midnight the timetable reaches, so that a late evening query can
/// still find the first buses of the next morning.
pub const LOOKAHEAD: i32 = 30 * 3600;

const METRES_PER_DEGREE: f64 = 6_371_008.8 * std::f64::consts::PI / 180.0;

/// Distance in metres on a sphere of the Earth's mean radius. Equirectangular, which is within a
/// fraction of a millimetre of the haversine formula over a few hundred metres.
pub fn metres(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let x = (lon2 - lon1) * ((lat1 + lat2) / 2.0).to_radians().cos();
    let y = lat2 - lat1;
    x.hypot(y) * METRES_PER_DEGREE
}

/// Everything the router needs for one day.
#[derive(Clone, Debug)]
pub struct Timetable {
    /// The query day.
    pub date: Date,
    /// Number of stops in the feed.
    pub n_stops: usize,
    /// Runs on this day, including late runs of yesterday and early runs of tomorrow.
    pub runs: Vec<Run>,
    /// Connections sorted by departure time.
    pub conns: Vec<Connection>,
    /// For each run, the run of the same vehicle that ends where this one starts, or `u32::MAX`.
    pub prev_run: Vec<u32>,
    /// Walking links.
    pub walks: Footpaths,
}

impl Timetable {
    /// Builds the timetable for `date`. Includes the previous and next service days so that a
    /// query near midnight sees the trips that cross it.
    pub fn new(feed: &Feed, date: Date, walks: Footpaths) -> Timetable {
        let mut runs = Vec::new();
        let mut conns = Vec::new();
        for (day, offset) in [(date.add_days(-1), -86_400), (date, 0), (date.add_days(1), 86_400)] {
            let active: Vec<bool> = feed.services.iter().map(|s| s.runs_on(day)).collect();
            for (ti, trip) in feed.trips.iter().enumerate() {
                if !active[trip.service as usize] {
                    continue;
                }
                let st = &feed.stop_times[trip.stop_times.clone()];
                // Keep runs still going at midnight and runs that start before the lookahead ends.
                if st[st.len() - 1].arr + offset < 0 || st[0].dep + offset >= LOOKAHEAD {
                    continue;
                }
                let run = runs.len() as u32;
                runs.push(Run {
                    trip: ti as u32,
                    offset,
                });
                for (hop, w) in st.windows(2).enumerate() {
                    conns.push(Connection {
                        dep: w[0].dep + offset,
                        arr: w[1].arr + offset,
                        from: w[0].stop,
                        to: w[1].stop,
                        run,
                        hop: hop as u32,
                        board: w[0].pickup,
                        alight: w[1].drop_off,
                    });
                }
            }
        }
        sort_connections(&mut conns);
        let index: std::collections::HashMap<Run, u32> = runs.iter().enumerate().map(|(i, &r)| (r, i as u32)).collect();
        let prev_run = runs
            .iter()
            .map(|r| {
                feed.trips[r.trip as usize]
                    .continues
                    .and_then(|p| {
                        index
                            .get(&Run {
                                trip: p,
                                offset: r.offset,
                            })
                            .copied()
                    })
                    .unwrap_or(u32::MAX)
            })
            .collect();
        Timetable {
            date,
            n_stops: feed.stops.len(),
            runs,
            conns,
            prev_run,
            walks,
        }
    }

    /// Builds a timetable straight from connections, for tests and synthetic networks.
    /// `prev_run` links runs of the same vehicle as in [`Timetable::prev_run`]; pass an empty
    /// vector for none.
    pub fn from_parts(
        date: Date,
        n_stops: usize,
        runs: Vec<Run>,
        mut conns: Vec<Connection>,
        mut prev_run: Vec<u32>,
        walks: Footpaths,
    ) -> Self {
        sort_connections(&mut conns);
        prev_run.resize(runs.len(), u32::MAX);
        Timetable {
            date,
            n_stops,
            runs,
            conns,
            prev_run,
            walks,
        }
    }

    /// Index of the first connection departing at or after `t`.
    pub fn first_after(&self, t: i32) -> usize {
        self.conns.partition_point(|c| c.dep < t)
    }
}

/// Sorts by departure, then arrival, then position in the trip, so that a run's zero-length hops
/// stay in order.
pub fn sort_connections(conns: &mut [Connection]) {
    conns.sort_unstable_by_key(|c| (c.dep, c.arr, c.run, c.hop));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distance_matches_haversine_nearby() {
        // Two points about 300 m apart in downtown Chattanooga.
        let (a, b): ((f64, f64), (f64, f64)) = ((35.043764, -85.309437), (35.046000, -85.307300));
        let hav = {
            let (p1, p2) = (a.0.to_radians(), b.0.to_radians());
            let dp = p2 - p1;
            let dl = (b.1 - a.1).to_radians();
            let h = (dp / 2.0).sin().powi(2) + p1.cos() * p2.cos() * (dl / 2.0).sin().powi(2);
            2.0 * 6_371_008.8 * h.sqrt().asin()
        };
        assert!((metres(a.0, a.1, b.0, b.1) - hav).abs() < 0.001, "{hav}");
    }

    #[test]
    fn footpath_lists() {
        let f = Footpaths::from_links(4, vec![(2, 0, 30), (0, 1, 10), (0, 3, 20)]);
        assert_eq!(f.from(0), &[(1, 10), (3, 20)]);
        assert_eq!(f.from(1), &[]);
        assert_eq!(f.from(2), &[(0, 30)]);
        assert_eq!(f.between(0, 3), Some(20));
        assert_eq!(f.between(3, 0), None);
        assert_eq!(f.len(), 3);
    }
}
