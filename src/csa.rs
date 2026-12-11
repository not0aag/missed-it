//! Earliest arrival routing with the Connection Scan Algorithm.
//!
//! Dibbelt, Pajor, Strasser and Wagner, "Connection Scan Algorithm", ACM Journal of Experimental
//! Algorithmics (2018). The idea fits in a sentence: walk through every connection of the day
//! once, in order of departure, and a connection is usable if its vehicle has already been boarded
//! or the rider can be at its stop in time.
//!
//! Two rules here differ from the paper's simplest version.
//!
//! * Changing vehicles costs a buffer, the minimum time a rider wants between getting off one bus
//!   and the scheduled departure of the next. Staying on the same bus costs nothing, and neither
//!   does the first boarding.
//! * Walking links are not assumed to be transitively closed. A rider may walk once before the
//!   first ride, once between two rides and once after the last ride, and each walk is a single
//!   link. To keep that exact, each stop has three labels: reached from the origin on foot, reached
//!   by getting off a vehicle, and reached on foot after getting off a vehicle somewhere else.
//!   Walks are only taken from the middle kind.
//!
//! The scan finds the earliest arrival but not which of several equally early plans to give the
//! rider, and on a network where buses come every half hour there are usually several. So
//! [`Router::route`] then scans again in rounds, one per vehicle boarded, until a round makes
//! the same arrival, and so returns a plan with the fewest boardings. Where the rider can catch
//! a vehicle at more than one stop the same way, the plan boards at the last of them, which
//! leaves the most time to make the change.

use crate::timetable::{Connection, Timetable};

/// A time that is never reached.
pub const NEVER: i32 = i32::MAX;
const NONE: u32 = u32::MAX;

/// A routing request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Query {
    /// Origin stop.
    pub from: u32,
    /// Destination stop.
    pub to: u32,
    /// Time the rider is at the origin, in seconds after midnight.
    pub depart: i32,
    /// Seconds a rider insists on between getting off one vehicle and the scheduled departure of
    /// the next.
    pub buffer: i32,
}

/// One part of an itinerary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leg {
    /// Walk between two stops.
    Walk {
        /// Stop walked from.
        from: u32,
        /// Stop walked to.
        to: u32,
        /// Walking time in seconds.
        secs: i32,
    },
    /// Ride one run from the departure of connection `board` to the arrival of connection
    /// `alight`.
    Ride {
        /// Index into [`Timetable::runs`].
        run: u32,
        /// Index into [`Timetable::conns`] of the first connection ridden.
        board: u32,
        /// Index into [`Timetable::conns`] of the last connection ridden.
        alight: u32,
        /// The rider was already aboard: the vehicle of the previous ride carries on as this run.
        stay: bool,
    },
}

/// A route from origin to destination with its scheduled times.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Itinerary {
    /// When the rider leaves the origin.
    pub depart: i32,
    /// Scheduled arrival at the destination.
    pub arrive: i32,
    /// Walks and rides in order.
    pub legs: Vec<Leg>,
}

impl Itinerary {
    /// The rides, without the walks.
    pub fn rides(&self) -> impl Iterator<Item = (u32, u32, u32)> + '_ {
        self.legs.iter().filter_map(|l| match *l {
            Leg::Ride { run, board, alight, .. } => Some((run, board, alight)),
            Leg::Walk { .. } => None,
        })
    }

    /// Number of changes between vehicles. Staying aboard while the bus changes route number is
    /// not a change.
    pub fn transfers(&self) -> usize {
        let boardings = self
            .legs
            .iter()
            .filter(|l| matches!(l, Leg::Ride { stay: false, .. }))
            .count();
        boardings.saturating_sub(1)
    }

    /// The runs ridden, in order. Two itineraries with the same runs and stops are the same plan.
    pub fn signature(&self) -> Vec<(u32, u32, u32)> {
        self.rides().collect()
    }
}

/// Labels of one scan: per stop the arrival by vehicle and on foot after a vehicle, and per run
/// where it was first boarded.
#[derive(Clone, Debug)]
struct Labels {
    ride_arr: Vec<i32>,
    ride_exit: Vec<u32>,
    walk_arr: Vec<i32>,
    walk_from: Vec<u32>,
    walk_secs: Vec<i32>,
    entered: Vec<u32>,
    stayed: Vec<bool>,
    last: Vec<u32>,
}

impl Labels {
    fn new(tt: &Timetable) -> Labels {
        let n = tt.n_stops;
        Labels {
            ride_arr: vec![NEVER; n],
            ride_exit: vec![NONE; n],
            walk_arr: vec![NEVER; n],
            walk_from: vec![NONE; n],
            walk_secs: vec![0; n],
            entered: vec![NONE; tt.runs.len()],
            stayed: vec![false; tt.runs.len()],
            last: vec![NONE; tt.runs.len()],
        }
    }

    fn reset(&mut self) {
        self.ride_arr.fill(NEVER);
        self.walk_arr.fill(NEVER);
        self.entered.fill(NONE);
        self.stayed.fill(false);
    }

    /// Takes connection `i` if its run is aboard or can be boarded by `ready`, and updates the
    /// arrival labels. Returns whether the run is aboard.
    fn relax(&mut self, tt: &Timetable, i: usize, ready: impl Fn(&Labels, usize) -> i32, banned: &[u32]) -> bool {
        let c: &Connection = &tt.conns[i];
        let run = c.run as usize;
        if self.entered[run] == NONE {
            let prev = tt.prev_run[run];
            if c.hop == 0 && prev != NONE && self.entered[prev as usize] != NONE {
                // Still aboard: the vehicle carries on as this run.
                self.stayed[run] = true;
            } else if !c.board || ready(self, c.from as usize) > c.dep || banned.contains(&c.run) {
                return false;
            }
            self.entered[run] = i as u32;
        }
        self.last[run] = i as u32;
        let to = c.to as usize;
        if !c.alight || c.arr >= self.ride_arr[to] {
            return true;
        }
        self.ride_arr[to] = c.arr;
        self.ride_exit[to] = i as u32;
        for &(s, w) in tt.walks.from(c.to) {
            let t = c.arr + w;
            if t < self.walk_arr[s as usize] {
                self.walk_arr[s as usize] = t;
                self.walk_from[s as usize] = c.to;
                self.walk_secs[s as usize] = w;
            }
        }
        true
    }
}

/// Where unwinding found the rider before a stop: on foot from the origin, or off a vehicle in
/// some round.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    Origin,
    /// Off the vehicle of connection `exit`, scanned in round `round`, then maybe a walk.
    Ride {
        round: usize,
        exit: u32,
        walked: bool,
    },
}

/// Most vehicles a plan is allowed to board before the router stops looking for one with fewer
/// changes and settles for any earliest arrival.
const MAX_ROUNDS: usize = 12;

/// Reusable working memory for queries on one timetable.
///
/// Routing takes two kinds of scan. A plain scan, where a rider may board any number of vehicles,
/// finds the earliest arrival. Then scans in rounds, where round `k` may only board a vehicle
/// from a stop reached in an earlier round, find the fewest boardings that still make that
/// arrival. Without the rounds the router returns whichever of several equally fast plans the scan
/// happened to settle on, and on a network of buses an hour apart that is often one with an
/// extra change, a one-stop ride or a walk around the block.
#[derive(Clone, Debug)]
pub struct Router {
    origin: Vec<i32>,
    flat: Labels,
    rounds: Vec<Labels>,
    /// Best arrival by vehicle, and on foot after a vehicle, over the rounds scanned so far.
    best_ride: Vec<i32>,
    best_walk: Vec<i32>,
}

impl Router {
    /// Allocates labels for every stop and run of `tt`.
    pub fn new(tt: &Timetable) -> Router {
        Router {
            origin: vec![NEVER; tt.n_stops],
            flat: Labels::new(tt),
            rounds: Vec::new(),
            best_ride: vec![NEVER; tt.n_stops],
            best_walk: vec![NEVER; tt.n_stops],
        }
    }

    fn set_origin(&mut self, tt: &Timetable, from: u32, depart: i32) {
        self.origin.fill(NEVER);
        self.origin[from as usize] = depart;
        for &(s, w) in tt.walks.from(from) {
            let t = depart + w;
            if t < self.origin[s as usize] {
                self.origin[s as usize] = t;
            }
        }
    }

    fn flat_arrival(&self, s: usize) -> i32 {
        self.origin[s].min(self.flat.ride_arr[s]).min(self.flat.walk_arr[s])
    }

    /// The plain scan from `from` at `depart`. With a `target`, stops as soon as no later
    /// connection can improve the arrival there. Runs listed in `banned` are never boarded.
    fn scan(&mut self, tt: &Timetable, from: u32, depart: i32, buffer: i32, target: Option<u32>, banned: &[u32]) {
        self.set_origin(tt, from, depart);
        self.flat.reset();
        let origin = &self.origin;
        let ready = |l: &Labels, s: usize| origin[s].min(l.ride_arr[s].min(l.walk_arr[s]).saturating_add(buffer));
        let mut best = target.map_or(NEVER, |t| origin[t as usize]);
        for i in tt.first_after(depart)..tt.conns.len() {
            if tt.conns[i].dep >= best {
                break;
            }
            if self.flat.relax(tt, i, ready, banned) {
                if let Some(t) = target {
                    let t = t as usize;
                    best = best.min(self.flat.ride_arr[t]).min(self.flat.walk_arr[t]);
                }
            }
        }
    }

    /// Scans round `k` (0-based: round 0 boards from stops reached on foot from the origin),
    /// considering connections departing before `bound`.
    fn scan_round(&mut self, tt: &Timetable, k: usize, depart: i32, buffer: i32, bound: i32, banned: &[u32]) {
        if self.rounds.len() <= k {
            self.rounds.push(Labels::new(tt));
        }
        let (origin, best_ride, best_walk) = (&self.origin, &self.best_ride, &self.best_walk);
        let ready = |_: &Labels, s: usize| origin[s].min(best_ride[s].min(best_walk[s]).saturating_add(buffer));
        let labels = &mut self.rounds[k];
        labels.reset();
        for i in tt.first_after(depart)..tt.conns.len() {
            if tt.conns[i].dep >= bound {
                break;
            }
            labels.relax(tt, i, ready, banned);
        }
        for s in 0..tt.n_stops {
            self.best_ride[s] = self.best_ride[s].min(labels.ride_arr[s]);
            self.best_walk[s] = self.best_walk[s].min(labels.walk_arr[s]);
        }
    }

    /// Earliest scheduled arrival at every stop, `NEVER` where unreachable.
    pub fn earliest_all(&mut self, tt: &Timetable, from: u32, depart: i32, buffer: i32) -> Vec<i32> {
        self.scan(tt, from, depart, buffer, None, &[]);
        (0..tt.n_stops).map(|s| self.flat_arrival(s)).collect()
    }

    /// The earliest arriving itinerary with the fewest vehicles boarded, or `None` if the
    /// destination cannot be reached today.
    pub fn route(&mut self, tt: &Timetable, q: Query) -> Option<Itinerary> {
        self.route_avoiding(tt, q, &[])
    }

    /// Like [`Router::route`], but never boards the runs in `banned`. A rider who has just watched
    /// a bus leave without them uses this to plan again.
    pub fn route_avoiding(&mut self, tt: &Timetable, q: Query, banned: &[u32]) -> Option<Itinerary> {
        self.scan(tt, q.from, q.depart, q.buffer, Some(q.to), banned);
        let to = q.to as usize;
        let arrive = self.flat_arrival(to);
        if arrive == NEVER {
            return None;
        }
        let mut legs = None;
        if self.origin[to] > arrive {
            self.best_ride.fill(NEVER);
            self.best_walk.fill(NEVER);
            // A connection departing at the arrival time can still matter if it takes no time.
            let bound = arrive.saturating_add(1);
            for k in 0..MAX_ROUNDS {
                self.scan_round(tt, k, q.depart, q.buffer, bound, banned);
                if self.best_ride[to].min(self.best_walk[to]) == arrive {
                    legs = self.unwind_rounds(tt, q, k, banned);
                    break;
                }
            }
        }
        let legs = match legs {
            Some(legs) => legs,
            None if self.origin[to] <= arrive => self.walk_only(q),
            None => self.unwind_flat(tt, q)?,
        };
        Some(Itinerary {
            depart: q.depart,
            arrive,
            legs,
        })
    }

    fn walk_only(&self, q: Query) -> Vec<Leg> {
        if q.from == q.to {
            return Vec::new();
        }
        vec![Leg::Walk {
            from: q.from,
            to: q.to,
            secs: self.origin[q.to as usize] - q.depart,
        }]
    }

    /// How the rider got to stop `s` using rounds up to `max_round`: the time they are ready to
    /// board there and where they came from. `pad` is the change buffer, or 0 at the destination.
    /// Ties go to the origin, then to earlier rounds, so fewer vehicles.
    fn source(&self, s: usize, pad: i32, max_round: Option<usize>) -> (i32, Source) {
        let mut best = (self.origin[s], Source::Origin);
        let Some(max_round) = max_round else { return best };
        for (round, l) in self.rounds[..=max_round].iter().enumerate() {
            let r = l.ride_arr[s].saturating_add(pad);
            let w = l.walk_arr[s].saturating_add(pad);
            if r < best.0 && r <= w {
                best = (
                    r,
                    Source::Ride {
                        round,
                        exit: l.ride_exit[s],
                        walked: false,
                    },
                );
            } else if w < best.0 && w < r {
                let exit = l.ride_exit[l.walk_from[s] as usize];
                best = (
                    w,
                    Source::Ride {
                        round,
                        exit,
                        walked: true,
                    },
                );
            }
        }
        best
    }

    /// The last connection of `run` at or before `alight`, and not before `low`, where a rider
    /// could have got on with the vehicles of rounds before `round`. The scan boards a vehicle
    /// at the first stop it can, which is right for finding arrival times and wrong for telling
    /// someone where to get on: a rider who can reach the bus at two stops should board where it
    /// comes later, after more time to make the change. Only stops reached the same way as the
    /// first one count, so moving the boarding never adds a change.
    #[allow(clippy::too_many_arguments)]
    fn latest_boarding(
        &self,
        tt: &Timetable,
        round: usize,
        run: u32,
        low: u32,
        alight: u32,
        pad: i32,
        before: Source,
    ) -> Option<u32> {
        let earlier = round.checked_sub(1);
        let before_run = match before {
            Source::Origin => None,
            Source::Ride { exit, .. } => Some(tt.conns[exit as usize].run),
        };
        (low..=alight).rev().find(|&i| {
            let c = &tt.conns[i as usize];
            if c.run != run || !c.board {
                return false;
            }
            let (ready, src) = self.source(c.from as usize, pad, earlier);
            ready <= c.dep
                && match src {
                    Source::Origin => before_run.is_none(),
                    Source::Ride { exit, .. } => Some(tt.conns[exit as usize].run) == before_run,
                }
        })
    }

    /// Follows the round labels back from the destination, where round `last` first made the
    /// earliest arrival.
    fn unwind_rounds(&self, tt: &Timetable, q: Query, last: usize, banned: &[u32]) -> Option<Vec<Leg>> {
        let mut legs = Vec::new();
        let mut stop = q.to as usize;
        let mut pad = 0;
        let mut max_round = Some(last);
        loop {
            let (_, src) = self.source(stop, pad, max_round);
            let Source::Ride { round, exit, walked } = src else {
                if stop != q.from as usize {
                    legs.push(Leg::Walk {
                        from: q.from,
                        to: stop as u32,
                        secs: self.origin[stop] - q.depart,
                    });
                }
                legs.reverse();
                return Some(legs);
            };
            let l = &self.rounds[round];
            if walked {
                legs.push(Leg::Walk {
                    from: l.walk_from[stop],
                    to: stop as u32,
                    secs: l.walk_secs[stop],
                });
            }
            let mut alight = exit;
            let mut run = tt.conns[alight as usize].run;
            loop {
                let entered = l.entered[run as usize];
                let stayed = l.stayed[run as usize];
                let later = if banned.contains(&run) || stayed {
                    None
                } else {
                    let from = tt.conns[entered as usize].from as usize;
                    let (_, before) = self.source(from, q.buffer, round.checked_sub(1));
                    self.latest_boarding(tt, round, run, entered, alight, q.buffer, before)
                };
                let board = later.unwrap_or(entered);
                legs.push(Leg::Ride {
                    run,
                    board,
                    alight,
                    stay: stayed,
                });
                if !stayed {
                    stop = tt.conns[board as usize].from as usize;
                    break;
                }
                run = tt.prev_run[run as usize];
                alight = l.last[run as usize];
            }
            pad = q.buffer;
            max_round = round.checked_sub(1);
            if legs.len() > 4 * MAX_ROUNDS {
                debug_assert!(false, "itinerary unwinding did not reach the origin");
                return None;
            }
        }
    }

    /// Follows the plain scan's labels back from the destination. Used only when no plan within
    /// [`MAX_ROUNDS`] boardings makes the earliest arrival.
    fn unwind_flat(&self, tt: &Timetable, q: Query) -> Option<Vec<Leg>> {
        let l = &self.flat;
        let mut legs = Vec::new();
        let mut stop = q.to as usize;
        // At the destination any label will do. Before boarding, the change buffer counts.
        let mut pad = 0;
        // Each round adds a ride and maybe a walk, and no run is ridden twice.
        for _ in 0..=tt.runs.len() {
            let o = self.origin[stop];
            let r = l.ride_arr[stop].saturating_add(pad);
            let w = l.walk_arr[stop].saturating_add(pad);
            if o <= r && o <= w {
                if stop != q.from as usize {
                    legs.push(Leg::Walk {
                        from: q.from,
                        to: stop as u32,
                        secs: o - q.depart,
                    });
                }
                legs.reverse();
                return Some(legs);
            }
            if w < r {
                let from = l.walk_from[stop];
                legs.push(Leg::Walk {
                    from,
                    to: stop as u32,
                    secs: l.walk_secs[stop],
                });
                stop = from as usize;
            }
            let mut alight = l.ride_exit[stop];
            let mut run = tt.conns[alight as usize].run;
            loop {
                let board = l.entered[run as usize];
                let stay = l.stayed[run as usize];
                legs.push(Leg::Ride {
                    run,
                    board,
                    alight,
                    stay,
                });
                if !stay {
                    stop = tt.conns[board as usize].from as usize;
                    break;
                }
                run = tt.prev_run[run as usize];
                alight = l.last[run as usize];
            }
            pad = q.buffer;
        }
        debug_assert!(false, "itinerary unwinding did not reach the origin");
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::date::Date;
    use crate::timetable::{Footpaths, Run};

    fn conn(run: u32, hop: u32, from: u32, to: u32, dep: i32, arr: i32) -> Connection {
        Connection {
            dep,
            arr,
            from,
            to,
            run,
            hop,
            board: true,
            alight: true,
        }
    }

    /// Stops 0 to 4. Run 0 goes 0 -> 1 -> 2, run 1 leaves 2 for 3 two minutes after run 0 arrives,
    /// run 2 leaves 2 for 3 ten minutes later, and stop 4 is a short walk from stop 3.
    fn network() -> Timetable {
        let runs = (0..3).map(|i| Run { trip: i, offset: 0 }).collect();
        let conns = vec![
            conn(0, 0, 0, 1, 1000, 1300),
            conn(0, 1, 1, 2, 1300, 1600),
            conn(1, 0, 2, 3, 1720, 2000),
            conn(2, 0, 2, 3, 2320, 2600),
        ];
        let walks = Footpaths::from_links(5, vec![(3, 4, 90), (4, 3, 90)]);
        Timetable::from_parts(Date::new(2026, 12, 14).unwrap(), 5, runs, conns, vec![], walks)
    }

    #[test]
    fn buffer_chooses_the_later_connection() {
        let tt = network();
        let mut r = Router::new(&tt);
        let q = Query {
            from: 0,
            to: 4,
            depart: 900,
            buffer: 60,
        };
        let j = r.route(&tt, q).unwrap();
        assert_eq!(j.arrive, 2090);
        assert_eq!(j.transfers(), 1);
        assert!(matches!(
            j.legs.last(),
            Some(Leg::Walk {
                from: 3,
                to: 4,
                secs: 90
            })
        ));
        let j = r.route(&tt, Query { buffer: 180, ..q }).unwrap();
        assert_eq!(j.arrive, 2690);
        assert_eq!(j.signature()[1].0, 2);
    }

    #[test]
    fn banned_runs_are_not_boarded() {
        let tt = network();
        let mut r = Router::new(&tt);
        let q = Query {
            from: 0,
            to: 3,
            depart: 900,
            buffer: 0,
        };
        assert_eq!(r.route_avoiding(&tt, q, &[1]).unwrap().arrive, 2600);
        assert!(r.route_avoiding(&tt, q, &[0]).is_none());
    }

    #[test]
    fn no_buffer_on_the_first_boarding() {
        let tt = network();
        let mut r = Router::new(&tt);
        let j = r
            .route(
                &tt,
                Query {
                    from: 0,
                    to: 2,
                    depart: 1000,
                    buffer: 600,
                },
            )
            .unwrap();
        assert_eq!(j.arrive, 1600);
    }

    #[test]
    fn walking_only() {
        let tt = network();
        let mut r = Router::new(&tt);
        let j = r
            .route(
                &tt,
                Query {
                    from: 3,
                    to: 4,
                    depart: 5000,
                    buffer: 0,
                },
            )
            .unwrap();
        assert_eq!(j.arrive, 5090);
        assert_eq!(
            j.legs,
            vec![Leg::Walk {
                from: 3,
                to: 4,
                secs: 90
            }]
        );
        let j = r
            .route(
                &tt,
                Query {
                    from: 3,
                    to: 3,
                    depart: 5000,
                    buffer: 0,
                },
            )
            .unwrap();
        assert!(j.legs.is_empty());
    }

    #[test]
    fn too_late() {
        let tt = network();
        let mut r = Router::new(&tt);
        assert!(
            r.route(
                &tt,
                Query {
                    from: 0,
                    to: 3,
                    depart: 1001,
                    buffer: 0
                }
            )
            .is_none()
        );
    }

    #[test]
    fn waits_for_the_bus_rather_than_riding_out_to_meet_it() {
        // Run 1 passes the origin, stop 0, at 400. Run 0 leaves the origin at 100 for stop 1,
        // where run 1 starts at 250. The scan reaches run 1 first at stop 1, but the rider should
        // just wait for it at stop 0.
        let runs = (0..2).map(|i| Run { trip: i, offset: 0 }).collect();
        let conns = vec![
            conn(0, 0, 0, 1, 100, 200),
            conn(1, 0, 1, 0, 250, 400),
            conn(1, 1, 0, 2, 400, 600),
        ];
        let tt = Timetable::from_parts(
            Date::new(2026, 12, 14).unwrap(),
            3,
            runs,
            conns,
            vec![],
            Footpaths::from_links(3, vec![]),
        );
        let mut r = Router::new(&tt);
        let q = Query {
            from: 0,
            to: 2,
            depart: 50,
            buffer: 0,
        };
        let j = r.route(&tt, q).unwrap();
        assert_eq!(j.arrive, 600);
        assert_eq!(j.transfers(), 0);
        assert_eq!(
            j.rides()
                .map(|(run, board, _)| (run, tt.conns[board as usize].from))
                .collect::<Vec<_>>(),
            [(1, 0)]
        );
    }

    #[test]
    fn changes_at_the_last_stop_the_two_buses_share() {
        // Runs 0 and 1 both serve stops 1 and 2. Changing at stop 1 leaves 10 s; staying on run 0
        // to stop 2 leaves a minute. Both reach stop 3 at 400 with one change.
        let runs = (0..2).map(|i| Run { trip: i, offset: 0 }).collect();
        let conns = vec![
            conn(0, 0, 0, 1, 100, 200),
            conn(0, 1, 1, 2, 200, 250),
            conn(1, 0, 1, 2, 210, 310),
            conn(1, 1, 2, 3, 310, 400),
        ];
        let tt = Timetable::from_parts(
            Date::new(2026, 12, 14).unwrap(),
            4,
            runs,
            conns,
            vec![],
            Footpaths::from_links(4, vec![]),
        );
        let q = Query {
            from: 0,
            to: 3,
            depart: 50,
            buffer: 0,
        };
        let j = Router::new(&tt).route(&tt, q).unwrap();
        assert_eq!(j.arrive, 400);
        let boards: Vec<_> = j
            .rides()
            .map(|(run, board, _)| (run, tt.conns[board as usize].from))
            .collect();
        assert_eq!(boards, [(0, 0), (1, 2)]);
    }
}
