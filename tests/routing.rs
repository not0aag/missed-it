//! The Connection Scan router against a slow fixpoint computation on thousands of random networks.
//!
//! The fixpoint knows nothing about scan order: it keeps applying "a connection is ridden if the
//! rider can board it or was already aboard" and "walk once after a ride" until nothing changes.
//! If CSA's single pass over sorted connections ever misses an itinerary or invents one, the two
//! disagree.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use missed_it::csa::{Itinerary, Leg, NEVER, Query, Router};
use missed_it::date::Date;
use missed_it::delay::Rng;
use missed_it::timetable::{Connection, Footpaths, Run, Timetable};

const NONE: u32 = u32::MAX;

struct Net {
    tt: Timetable,
}

fn random_net(rng: &mut Rng) -> Net {
    let n_stops = 3 + rng.below(12) as usize;
    let n_runs = 1 + rng.below(14) as usize;
    let mut runs = Vec::new();
    let mut conns = Vec::new();
    let mut prev_run = Vec::new();
    // (last stop, last arrival) of each run, for linking vehicles.
    let mut ends: Vec<(u32, i32)> = Vec::new();
    for r in 0..n_runs {
        let len = 2 + rng.below(5) as usize;
        let mut t = rng.below(120) as i32 * 10;
        let mut stop = rng.below(n_stops as u64) as u32;
        let mut link = NONE;
        // Sometimes continue an earlier run as the same vehicle.
        if r > 0 && rng.below(4) == 0 {
            let p = rng.below(r as u64) as usize;
            let (s, a) = ends[p];
            if prev_run.iter().all(|&x| x != p as u32) {
                stop = s;
                t = a + rng.below(4) as i32 * 30;
                link = p as u32;
            }
        }
        for hop in 0..len - 1 {
            let mut next = rng.below(n_stops as u64) as u32;
            if next == stop {
                next = (next + 1) % n_stops as u32;
            }
            let dep = t;
            let arr = dep + 1 + rng.below(30) as i32 * 10;
            conns.push(Connection {
                dep,
                arr,
                from: stop,
                to: next,
                run: r as u32,
                hop: hop as u32,
                board: rng.below(10) != 0,
                alight: rng.below(10) != 0,
            });
            // Dwell at the stop sometimes.
            t = arr + rng.below(3) as i32 * 20;
            stop = next;
        }
        let last_arr = conns.last().unwrap().arr;
        // The vehicle must leave the next run's first stop no earlier than it got there, which the
        // dwell above ensures.
        ends.push((stop, last_arr));
        runs.push(Run {
            trip: r as u32,
            offset: 0,
        });
        prev_run.push(link);
    }
    let mut links = Vec::new();
    for _ in 0..rng.below(2 * n_stops as u64) {
        let (a, b) = (rng.below(n_stops as u64) as u32, rng.below(n_stops as u64) as u32);
        if a != b && !links.iter().any(|&(x, y, _)| x == a && y == b) {
            links.push((a, b, 1 + rng.below(40) as i32 * 10));
        }
    }
    let tt = Timetable::from_parts(
        Date::new(2026, 12, 14).unwrap(),
        n_stops,
        runs,
        conns,
        prev_run,
        Footpaths::from_links(n_stops, links),
    );
    Net { tt }
}

/// Earliest arrival at every stop by fixpoint iteration.
fn fixpoint(tt: &Timetable, from: u32, depart: i32, buffer: i32, banned: &[u32]) -> Vec<i32> {
    let n = tt.n_stops;
    let mut origin = vec![NEVER; n];
    origin[from as usize] = depart;
    for &(s, w) in tt.walks.from(from) {
        origin[s as usize] = origin[s as usize].min(depart + w);
    }
    let mut ride = vec![NEVER; n];
    let mut walk = vec![NEVER; n];
    let mut aboard = vec![false; tt.conns.len()];
    // Position of each run's connections, by hop.
    let mut by_run: Vec<Vec<usize>> = vec![Vec::new(); tt.runs.len()];
    for (i, c) in tt.conns.iter().enumerate() {
        by_run[c.run as usize].push(i);
    }
    for v in &mut by_run {
        v.sort_by_key(|&i| tt.conns[i].hop);
    }
    loop {
        let mut changed = false;
        // Backwards, to make sure nothing depends on scanning in time order.
        for i in (0..tt.conns.len()).rev() {
            let c = tt.conns[i];
            if c.dep < depart || aboard[i] {
                continue;
            }
            let ready =
                origin[c.from as usize].min(ride[c.from as usize].min(walk[c.from as usize]).saturating_add(buffer));
            let boards = c.board && ready <= c.dep && !banned.contains(&c.run);
            let stays_on = c.hop > 0 && aboard[by_run[c.run as usize][c.hop as usize - 1]];
            let p = tt.prev_run[c.run as usize];
            let continues = c.hop == 0 && p != NONE && by_run[p as usize].last().is_some_and(|&l| aboard[l]);
            if boards || stays_on || continues {
                aboard[i] = true;
                changed = true;
            }
        }
        for (i, c) in tt.conns.iter().enumerate() {
            if aboard[i] && c.alight && c.arr < ride[c.to as usize] {
                ride[c.to as usize] = c.arr;
                changed = true;
            }
        }
        for (s, &r) in ride.iter().enumerate() {
            if r == NEVER {
                continue;
            }
            for &(t, w) in tt.walks.from(s as u32) {
                if r + w < walk[t as usize] {
                    walk[t as usize] = r + w;
                    changed = true;
                }
            }
        }
        if !changed {
            return (0..n).map(|s| origin[s].min(ride[s]).min(walk[s])).collect();
        }
    }
}

/// The fewest vehicles a rider must board to reach `to` by `arrive`, found round by round: round
/// `k` may board only from stops reached in rounds before it, and its own vehicles carry on
/// through stays and continuations by fixpoint.
fn fewest_boardings(tt: &Timetable, q: Query, banned: &[u32], arrive: i32) -> usize {
    let n = tt.n_stops;
    let mut origin = vec![NEVER; n];
    origin[q.from as usize] = q.depart;
    for &(s, w) in tt.walks.from(q.from) {
        origin[s as usize] = origin[s as usize].min(q.depart + w);
    }
    if origin[q.to as usize] <= arrive {
        return 0;
    }
    let mut by_run: Vec<Vec<usize>> = vec![Vec::new(); tt.runs.len()];
    for (i, c) in tt.conns.iter().enumerate() {
        by_run[c.run as usize].push(i);
    }
    for v in &mut by_run {
        v.sort_by_key(|&i| tt.conns[i].hop);
    }
    let (mut ride, mut walk) = (vec![NEVER; n], vec![NEVER; n]);
    for k in 1..=tt.runs.len() {
        let mut aboard = vec![false; tt.conns.len()];
        loop {
            let mut changed = false;
            for i in (0..tt.conns.len()).rev() {
                let c = tt.conns[i];
                if c.dep < q.depart || aboard[i] {
                    continue;
                }
                let f = c.from as usize;
                let ready = origin[f].min(ride[f].min(walk[f]).saturating_add(q.buffer));
                let boards = c.board && ready <= c.dep && !banned.contains(&c.run);
                let stays_on = c.hop > 0 && aboard[by_run[c.run as usize][c.hop as usize - 1]];
                let p = tt.prev_run[c.run as usize];
                let continues = c.hop == 0 && p != NONE && by_run[p as usize].last().is_some_and(|&l| aboard[l]);
                if boards || stays_on || continues {
                    aboard[i] = true;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        let mut new_ride = ride.clone();
        for (i, c) in tt.conns.iter().enumerate() {
            if aboard[i] && c.alight {
                new_ride[c.to as usize] = new_ride[c.to as usize].min(c.arr);
            }
        }
        for (s, &r) in new_ride.iter().enumerate() {
            if r == NEVER {
                continue;
            }
            for &(t, w) in tt.walks.from(s as u32) {
                walk[t as usize] = walk[t as usize].min(r + w);
            }
        }
        ride = new_ride;
        if ride[q.to as usize].min(walk[q.to as usize]) <= arrive {
            return k;
        }
    }
    panic!("{q:?} not reached by {arrive}");
}

/// Checks that an itinerary can really be taken: each leg starts where the last one ended, walks
/// use real links, boardings respect the buffer, and the times add up to the claimed arrival.
fn check(tt: &Timetable, q: Query, j: &Itinerary) {
    let mut at = q.from;
    let mut t = q.depart;
    let mut ridden = false;
    let mut last_run = NONE;
    for (i, leg) in j.legs.iter().enumerate() {
        let stays_on = matches!(j.legs.get(i + 1), Some(Leg::Ride { stay: true, .. }));
        match *leg {
            Leg::Walk { from, to, secs } => {
                assert_eq!(from, at);
                assert_eq!(tt.walks.between(from, to), Some(secs), "no such walk");
                t += secs;
                at = to;
            }
            Leg::Ride {
                run,
                board,
                alight,
                stay,
            } => {
                let (b, a) = (tt.conns[board as usize], tt.conns[alight as usize]);
                assert_eq!((b.run, a.run), (run, run));
                assert!(b.hop <= a.hop);
                assert_eq!(b.from, at);
                if stays_on {
                    // Rides to the end of the run, and the vehicle carries on.
                    assert!(tt.conns.iter().all(|c| c.run != run || c.hop <= a.hop));
                } else {
                    assert!(a.alight);
                }
                if stay {
                    assert_eq!(tt.prev_run[run as usize], last_run);
                    assert_eq!(b.hop, 0);
                } else {
                    assert!(b.board);
                    let need = if ridden { t + q.buffer } else { t };
                    assert!(need <= b.dep, "boarded run {run} at {} but ready at {need}", b.dep);
                }
                t = a.arr;
                at = a.to;
                ridden = true;
                last_run = run;
            }
        }
    }
    assert_eq!(at, q.to);
    assert_eq!(t, j.arrive);
}

#[test]
fn csa_agrees_with_fixpoint_on_random_networks() {
    let mut rng = Rng::new(20_261_214);
    let mut reached = 0;
    for _ in 0..4000 {
        let net = random_net(&mut rng);
        let tt = &net.tt;
        let mut router = Router::new(tt);
        let from = rng.below(tt.n_stops as u64) as u32;
        let depart = rng.below(1200) as i32;
        let buffer = [0, 30, 120][rng.below(3) as usize];
        let want = fixpoint(tt, from, depart, buffer, &[]);
        let got = router.earliest_all(tt, from, depart, buffer);
        assert_eq!(got, want, "from {from} at {depart}, buffer {buffer}");
        for to in 0..tt.n_stops as u32 {
            let q = Query {
                from,
                to,
                depart,
                buffer,
            };
            match router.route(tt, q) {
                None => assert_eq!(want[to as usize], NEVER),
                Some(j) => {
                    assert_eq!(j.arrive, want[to as usize]);
                    check(tt, q, &j);
                    let boardings = j
                        .legs
                        .iter()
                        .filter(|l| matches!(l, Leg::Ride { stay: false, .. }))
                        .count();
                    assert_eq!(boardings, fewest_boardings(tt, q, &[], j.arrive), "{q:?} {j:?}");
                    reached += 1;
                }
            }
        }
    }
    // Make sure the generator makes networks worth testing.
    assert!(reached > 10_000, "{reached}");
}

#[test]
fn banned_runs_agree_with_fixpoint() {
    let mut rng = Rng::new(7);
    for _ in 0..2000 {
        let net = random_net(&mut rng);
        let tt = &net.tt;
        let mut router = Router::new(tt);
        let banned: Vec<u32> = (0..tt.runs.len() as u32).filter(|_| rng.below(3) == 0).collect();
        let (from, to) = (rng.below(tt.n_stops as u64) as u32, rng.below(tt.n_stops as u64) as u32);
        let q = Query {
            from,
            to,
            depart: rng.below(600) as i32,
            buffer: 60,
        };
        let want = fixpoint(tt, from, q.depart, q.buffer, &banned)[to as usize];
        let got = router.route_avoiding(tt, q, &banned);
        assert_eq!(got.as_ref().map_or(NEVER, |j| j.arrive), want);
        if let Some(j) = got {
            check(tt, q, &j);
            let boardings = j
                .legs
                .iter()
                .filter(|l| matches!(l, Leg::Ride { stay: false, .. }))
                .count();
            assert_eq!(boardings, fewest_boardings(tt, q, &banned, j.arrive), "{q:?} {j:?}");
            // A banned run is never boarded, though a rider may stay aboard into it.
            assert!(
                j.legs
                    .iter()
                    .all(|l| !matches!(l, Leg::Ride { run, stay: false, .. } if banned.contains(run)))
            );
        }
    }
}
