//! Writes the numbers behind the README's pictures as CSV files.
//!
//! ```text
//! cargo run --release --example readme_data -- FEED_DIR 2026-12-14 OUT_DIR
//! ```
//!
//! It runs the README's example trip (stop 814 to stop 2225 at 10:00, 2000 runs), the delay
//! model over every timepoint (200 runs) and the survey (400 trips, 1000 runs each), with the
//! same settings as the commands shown there, and writes:
//!
//! - `plans.csv`: every point along every leg of each plan;
//! - `outcomes.csv`: each plan's arrival in each run, and which ride was missed first;
//! - `lateness.csv`: how late timepoint departures leave, in 15-second bins;
//! - `changes.csv`: the slack of each change in the survey's fastest plans and how often it was
//!   made;
//! - `trips.csv`: the survey's fastest and best plans for each trip.

use std::fmt::Write as _;
use std::path::Path;

use missed_it::csa::{Leg, Query};
use missed_it::date::{Date, parse_clock};
use missed_it::delay::DelayModel;
use missed_it::gtfs::Feed;
use missed_it::report::change_slack;
use missed_it::sim::{self, Day, Settings};
use missed_it::survey;
use missed_it::timetable::{Footpaths, Timetable, Walking};

type Fallible<T> = Result<T, Box<dyn std::error::Error>>;

const BUFFERS: [i32; 7] = [0, 60, 120, 180, 300, 420, 600];

fn main() -> Fallible<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [feed_dir, date, out] = args.as_slice() else {
        return Err("usage: readme_data FEED_DIR DATE OUT_DIR".into());
    };
    let date = Date::parse(date).ok_or("bad date")?;
    let out = Path::new(out);
    std::fs::create_dir_all(out)?;
    let feed = Feed::load(Path::new(feed_dir))?;
    let tt = Timetable::new(&feed, date, Footpaths::near(&feed, Walking::default()));
    let day = Day { feed: &feed, tt: &tt };
    let settings = |samples| Settings {
        model: DelayModel::default(),
        seed: 1,
        samples,
        parallel: true,
    };
    let one = |code: &str| -> Fallible<u32> {
        match feed.find_stops(code).as_slice() {
            [s] => Ok(*s),
            _ => Err(format!("stop {code} is not unique").into()),
        }
    };

    // The example trip.
    let q = Query {
        from: one("814")?,
        to: one("2225")?,
        depart: parse_clock("10:00").ok_or("bad time")?,
        buffer: 0,
    };
    let scored = sim::compare(day, settings(2000), q, &BUFFERS);
    let mut plans = String::from("plan,buffer,scheduled,slack,leg,kind,route,lat,lon\n");
    let mut outcomes = String::from("plan,sample,arrive,misses,first_miss\n");
    for (p, s) in scored.iter().enumerate() {
        let slack: Vec<String> = change_slack(day, &s.itinerary).iter().map(|x| x.to_string()).collect();
        let slack = slack.join(" ");
        for (l, leg) in s.itinerary.legs.iter().enumerate() {
            let (kind, route, stops) = match *leg {
                Leg::Walk { from, to, .. } => ("walk", String::new(), vec![from, to]),
                Leg::Ride { run, board, alight, .. } => {
                    let trip = tt.runs[run as usize].trip;
                    let st = &feed.stop_times[feed.trips[trip as usize].stop_times.clone()];
                    let (b, a) = (
                        tt.conns[board as usize].hop as usize,
                        tt.conns[alight as usize].hop as usize + 1,
                    );
                    let route = feed.route_of(trip).label().to_string();
                    ("ride", route, st[b..=a].iter().map(|x| x.stop).collect())
                }
            };
            for stop in stops {
                let st = &feed.stops[stop as usize];
                writeln!(
                    plans,
                    "{p},{},{},{slack},{l},{kind},{route},{},{}",
                    s.buffer, s.itinerary.arrive, st.lat, st.lon
                )?;
            }
        }
        for (k, o) in s.outcomes.iter().enumerate() {
            let first = o.first_miss.map_or(-1, i64::from);
            writeln!(outcomes, "{p},{k},{},{},{first}", o.arrive, o.misses)?;
        }
    }
    std::fs::write(out.join("plans.csv"), plans)?;
    std::fs::write(out.join("outcomes.csv"), outcomes)?;

    // The delay model, as `missed-it model` reports it.
    let late = sim::timepoint_lateness(day, settings(200));
    let mut bins = std::collections::BTreeMap::new();
    for x in late {
        *bins.entry(x.div_euclid(15) * 15).or_insert(0u64) += 1;
    }
    let mut lateness = String::from("from_secs,count\n");
    for (b, n) in bins {
        writeln!(lateness, "{b},{n}")?;
    }
    std::fs::write(out.join("lateness.csv"), lateness)?;

    // The survey.
    let rows = survey::run(
        day,
        settings(1000),
        400,
        (
            parse_clock("07:00").ok_or("bad time")?,
            parse_clock("19:00").ok_or("bad time")?,
        ),
        120 * 60,
        &BUFFERS,
        false,
        |_| {},
    );
    let mut changes = String::from("slack,reached,made\n");
    let mut trips = String::from("transfers,fastest_scheduled,fastest_p90,best_scheduled,best_p90,best_buffer\n");
    for r in &rows {
        for &(slack, reached, made) in &r.changes {
            writeln!(changes, "{slack},{reached},{made}")?;
        }
        writeln!(
            trips,
            "{},{},{},{},{},{}",
            r.transfers, r.fastest.scheduled, r.fastest.p90, r.best.scheduled, r.best.p90, r.best_buffer
        )?;
    }
    std::fs::write(out.join("changes.csv"), changes)?;
    std::fs::write(out.join("trips.csv"), trips)?;
    Ok(())
}
