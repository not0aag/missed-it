//! End to end on a six-stop feed small enough to check by hand.
//!
//! Route 1 runs Depot (A) to Main Square north (C), arriving 08:20, and the same bus carries on as
//! route 3 to University (F). Route 2 leaves Main Square south (D), about 100 m away, for the
//! Hospital (E) at 08:22 and again at 08:40. The walk takes 101 seconds, so the 08:22 works on
//! paper with 19 seconds to spare.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use missed_it::csa::{Leg, Query, Router};
use missed_it::date::{Date, parse_clock};
use missed_it::delay::DelayModel;
use missed_it::gtfs::Feed;
use missed_it::sim::{self, Day, Settings};
use missed_it::timetable::{Footpaths, Timetable, Walking};

fn feed() -> Feed {
    Feed::load(Path::new("tests/data/tiny")).unwrap()
}

fn day(feed: &Feed, date: &str) -> Timetable {
    let walks = Footpaths::near(feed, Walking::default());
    Timetable::new(feed, Date::parse(date).unwrap(), walks)
}

fn stop(feed: &Feed, id: &str) -> u32 {
    feed.find_stops(id)[0]
}

fn at(s: &str) -> i32 {
    parse_clock(s).unwrap()
}

#[test]
fn loads_the_feed() {
    let f = feed();
    assert_eq!(f.stops.len(), 6, "the station row is not a stop");
    assert_eq!(f.trips.len(), 5);
    assert_eq!(f.timezone, "America/New_York");
    assert_eq!(f.find_stops("main square").len(), 2);
    assert_eq!(f.find_stops("103"), vec![stop(&f, "C")]);
    let t5 = f.trips.iter().find(|t| t.id == "t5").unwrap();
    let t1 = f.trips.iter().position(|t| t.id == "t1").unwrap() as u32;
    assert_eq!(t5.continues, Some(t1));
    // The middle stop of the trip past midnight has no times. It gets the midpoint and is not a
    // timepoint; the stops around it are, because their times are given.
    let t9 = f.trips.iter().find(|t| t.id == "t9").unwrap();
    let st = &f.stop_times[t9.stop_times.clone()];
    assert_eq!((st[1].arr, st[1].dep), (24 * 3600 + 300, 24 * 3600 + 300));
    assert_eq!(st.iter().map(|s| s.timepoint).collect::<Vec<_>>(), [true, false, true]);
}

#[test]
fn walks_only_between_close_stops() {
    let f = feed();
    let w = Footpaths::near(&f, Walking::default());
    let (c, d) = (stop(&f, "C"), stop(&f, "D"));
    assert_eq!(w.between(c, d), Some(101));
    assert_eq!(w.between(d, c), Some(101));
    assert_eq!(w.len(), 2);
}

#[test]
fn tight_change_versus_buffer() {
    let f = feed();
    let tt = day(&f, "2026-12-14");
    let mut r = Router::new(&tt);
    let q = Query {
        from: stop(&f, "A"),
        to: stop(&f, "E"),
        depart: at("07:55"),
        buffer: 0,
    };
    let fast = r.route(&tt, q).unwrap();
    assert_eq!(fast.arrive, at("08:35"));
    assert_eq!(fast.transfers(), 1);
    let safe = r.route(&tt, Query { buffer: 60, ..q }).unwrap();
    assert_eq!(safe.arrive, at("08:54"));

    let d = Day { feed: &f, tt: &tt };
    let settings = Settings {
        model: DelayModel::default(),
        seed: 3,
        samples: 2000,
        parallel: true,
    };
    let scored = sim::compare(d, settings, q, &[0, 60]);
    assert_eq!(scored.len(), 2);
    let tight = scored.iter().find(|s| s.buffer == 0).unwrap();
    let made = tight.made(1);
    // Both buses are late by similar amounts, so 19 seconds of slack is close to a coin toss.
    assert!((0.3..0.8).contains(&made), "{made}");
    // A rider who misses the 08:22 takes the 08:40, which is the safe plan. With the same delays in
    // every sample, trying for the tight change is never worse, so it ranks first.
    let safe = scored.iter().find(|s| s.buffer == 60).unwrap();
    assert!(tight.arrivals().iter().zip(safe.arrivals()).all(|(t, s)| *t <= s));
    assert_eq!(scored[0].buffer, 0);
}

#[test]
fn stays_aboard_when_the_bus_changes_route() {
    let f = feed();
    let tt = day(&f, "2026-12-14");
    let mut r = Router::new(&tt);
    let q = Query {
        from: stop(&f, "A"),
        to: stop(&f, "F"),
        depart: at("07:55"),
        buffer: 300,
    };
    let j = r.route(&tt, q).unwrap();
    assert_eq!(j.arrive, at("08:35"));
    assert_eq!(j.transfers(), 0);
    assert!(matches!(j.legs[1], Leg::Ride { stay: true, .. }));
    // Lateness carries over, so a rider who stays aboard can never miss the second bus.
    let d = Day { feed: &f, tt: &tt };
    let settings = Settings {
        model: DelayModel {
            scale: 3.0,
            ..DelayModel::default()
        },
        seed: 9,
        samples: 500,
        parallel: true,
    };
    let out = sim::evaluate(d, settings, q, &j);
    assert!(out.iter().all(|o| o.misses == 0));
}

#[test]
fn trips_after_midnight_run_on_the_next_morning() {
    let f = feed();
    let tt = day(&f, "2026-12-15");
    let mut r = Router::new(&tt);
    let j = r
        .route(
            &tt,
            Query {
                from: stop(&f, "B"),
                to: stop(&f, "C"),
                depart: 0,
                buffer: 0,
            },
        )
        .unwrap();
    assert_eq!(j.arrive, at("00:20"));
    // Christmas is removed from the calendar. Only the bus that left on Christmas Eve still runs,
    // after midnight.
    let none = day(&f, "2026-12-25");
    assert!(none.conns.iter().all(|c| c.dep < 3600 || c.dep >= 86_400));
    assert!(none.conns.iter().any(|c| (0..3600).contains(&c.dep)));
}

#[test]
fn on_time_buses_make_every_change() {
    let f = feed();
    let tt = day(&f, "2026-12-14");
    let d = Day { feed: &f, tt: &tt };
    let q = Query {
        from: stop(&f, "A"),
        to: stop(&f, "E"),
        depart: at("07:55"),
        buffer: 0,
    };
    let plan = Router::new(&tt).route(&tt, q).unwrap();
    let settings = Settings {
        model: DelayModel {
            scale: 0.0,
            ..DelayModel::default()
        },
        seed: 1,
        samples: 50,
        parallel: true,
    };
    assert!(
        sim::evaluate(d, settings, q, &plan)
            .iter()
            .all(|o| o.arrive == plan.arrive && o.misses == 0)
    );
}

#[test]
fn same_numbers_on_one_thread_or_many() {
    let f = feed();
    let tt = day(&f, "2026-12-14");
    let d = Day { feed: &f, tt: &tt };
    let q = Query {
        from: stop(&f, "A"),
        to: stop(&f, "E"),
        depart: at("07:55"),
        buffer: 0,
    };
    let plan = Router::new(&tt).route(&tt, q).unwrap();
    let par = Settings {
        model: DelayModel::default(),
        seed: 11,
        samples: 3000,
        parallel: true,
    };
    let a = sim::evaluate(d, par, q, &plan);
    let b = sim::evaluate(d, Settings { parallel: false, ..par }, q, &plan);
    assert_eq!(a, b);
    assert_eq!(
        sim::hindsight(d, par, q, 7200),
        sim::hindsight(d, Settings { parallel: false, ..par }, q, 7200)
    );
}
