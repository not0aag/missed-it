//! Times the stages behind the numbers in the README.
//!
//! ```text
//! cargo run --release --example speed -- FEED_DIR DATE
//! ```

use std::path::Path;
use std::time::Instant;

use missed_it::csa::{Query, Router};
use missed_it::date::{Date, parse_clock};
use missed_it::delay::Rng;
use missed_it::gtfs::Feed;
use missed_it::sim::{self, Day, Settings};
use missed_it::timetable::{Footpaths, Timetable, Walking};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: speed FEED_DIR DATE");
        std::process::exit(2);
    }
    let Some(date) = Date::parse(&args[2]) else {
        eprintln!("bad date {}", args[2]);
        std::process::exit(2);
    };

    let t = Instant::now();
    let feed = match Feed::load(Path::new(&args[1])) {
        Ok(feed) => feed,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    println!(
        "load feed           {:>9.1} ms  {} stops, {} trips, {} stop times",
        ms(t),
        feed.stops.len(),
        feed.trips.len(),
        feed.stop_times.len()
    );

    let t = Instant::now();
    let walks = Footpaths::near(&feed, Walking::default());
    println!("footpaths           {:>9.1} ms  {} links", ms(t), walks.len());

    let t = Instant::now();
    let tt = Timetable::new(&feed, date, walks);
    println!(
        "timetable           {:>9.1} ms  {} runs, {} connections",
        ms(t),
        tt.runs.len(),
        tt.conns.len()
    );

    // Earliest arrival at every stop from random stops at random times of day.
    let mut rng = Rng::new(7);
    let n = feed.stops.len() as u64;
    let queries: Vec<(u32, i32)> = (0..1000)
        .map(|_| (rng.below(n) as u32, 6 * 3600 + rng.below(14 * 3600) as i32))
        .collect();
    let mut router = Router::new(&tt);
    let t = Instant::now();
    let mut reached = 0usize;
    for &(from, depart) in &queries {
        let arr = router.earliest_all(&tt, from, depart, 120);
        reached += arr.iter().filter(|&&a| a != missed_it::csa::NEVER).count();
    }
    let total = ms(t);
    println!(
        "one-to-all scans    {:>9.1} ms  {} scans, {:.1} us each, {:.0} stops reached on average",
        total,
        queries.len(),
        total * 1000.0 / queries.len() as f64,
        reached as f64 / queries.len() as f64
    );

    // One full comparison, as `plan` runs it.
    let day = Day { feed: &feed, tt: &tt };
    let settings = Settings {
        model: Default::default(),
        seed: 1,
        samples: 2000,
        parallel: true,
    };
    let (from, to) = (feed.find_stops("814"), feed.find_stops("2225"));
    if let (Some(&from), Some(&to)) = (from.first(), to.first()) {
        let q = Query {
            from,
            to,
            depart: parse_clock("10:00").unwrap_or(0),
            buffer: 0,
        };
        let t = Instant::now();
        let scored = sim::compare(day, settings, q, &[0, 60, 120, 180, 300, 420, 600]);
        println!(
            "compare             {:>9.1} ms  {} plans x {} runs",
            ms(t),
            scored.len(),
            settings.samples
        );
        let t = Instant::now();
        let h = sim::hindsight(day, settings, q, 4 * 3600);
        println!("hindsight           {:>9.1} ms  {} runs", ms(t), h.len());
    }
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}
