//! The `missed-it` command.

use std::error::Error;
use std::fmt::Write as _;
use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use missed_it::csa::{NEVER, Query};
use missed_it::date::{Date, hhmm, parse_clock};
use missed_it::delay::DelayModel;
use missed_it::gtfs::Feed;
use missed_it::report::{self, minutes, pct};
use missed_it::sim::{self, Day, Settings, percentile};
use missed_it::timetable::{Footpaths, Timetable, Walking};
use missed_it::{survey, svg};

/// Plan bus trips over a GTFS feed and see how often the connections are really made.
#[derive(Parser)]
#[command(version, about, long_about = None)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(clap::Args)]
struct FeedArgs {
    /// Directory holding the unzipped GTFS feed.
    feed: PathBuf,
    /// Service day, as YYYY-MM-DD.
    #[arg(long, value_parser = parse_date)]
    date: Date,
    /// Longest walk between stops, in metres.
    #[arg(long, default_value_t = 400.0)]
    walk: f64,
}

#[derive(clap::Args, Clone, Copy)]
struct ModelArgs {
    /// Simulated runs.
    #[arg(long, default_value_t = 2000)]
    samples: u32,
    /// Seed for the simulation. The same seed gives the same numbers on any number of threads.
    #[arg(long, default_value_t = 1)]
    seed: u64,
    /// Mean delay leaving the first stop, in seconds.
    #[arg(long, default_value_t = DelayModel::default().start_mean)]
    first_delay: f64,
    /// Lateness gained per scheduled minute of running, in seconds.
    #[arg(long, default_value_t = DelayModel::default().drift)]
    drift: f64,
    /// Spread gained per square root of a scheduled minute, in seconds.
    #[arg(long, default_value_t = DelayModel::default().sigma)]
    spread: f64,
    /// Multiplies all three: 0 means every bus is exactly on time, 2 means twice as unreliable.
    #[arg(long, default_value_t = 1.0)]
    scale: f64,
}

impl ModelArgs {
    fn settings(&self) -> Settings {
        Settings {
            model: DelayModel {
                start_mean: self.first_delay,
                drift: self.drift,
                sigma: self.spread,
                scale: self.scale,
            },
            seed: self.seed,
            samples: self.samples.max(1),
            parallel: true,
        }
    }
}

#[derive(Subcommand)]
enum Command {
    /// Find stops by id, code or part of the name.
    Stops {
        /// Directory holding the unzipped GTFS feed.
        feed: PathBuf,
        /// What to look for.
        query: String,
    },
    /// Compare plans from one stop to another, ridden through simulated delays.
    Plan {
        #[command(flatten)]
        feed: FeedArgs,
        /// Origin stop: id, code or part of the name.
        #[arg(long)]
        from: String,
        /// Destination stop.
        #[arg(long)]
        to: String,
        /// Departure time, HH:MM.
        #[arg(long, value_parser = parse_time)]
        at: i32,
        /// Change buffers to plan with, in minutes.
        #[arg(long, value_delimiter = ',', default_value = "0,1,2,3,5,7,10")]
        buffers: Vec<u32>,
        /// Draw the arrival times to an SVG file.
        #[arg(long, value_name = "FILE")]
        svg: Option<PathBuf>,
        /// Skip the comparison with a rider who knows every bus's real times.
        #[arg(long)]
        no_hindsight: bool,
        #[command(flatten)]
        model: ModelArgs,
    },
    /// Show what the delay model says about every timepoint on the day.
    Model {
        #[command(flatten)]
        feed: FeedArgs,
        #[command(flatten)]
        model: ModelArgs,
    },
    /// Ride many random trips with changes and report how the fastest plan fares.
    Survey {
        #[command(flatten)]
        feed: FeedArgs,
        /// Number of random trips.
        #[arg(long, default_value_t = 300)]
        trips: usize,
        /// Earliest departure, HH:MM.
        #[arg(long, value_parser = parse_time, default_value = "07:00")]
        earliest: i32,
        /// Latest departure, HH:MM.
        #[arg(long, value_parser = parse_time, default_value = "19:00")]
        latest: i32,
        /// Longest scheduled trip to include, in minutes.
        #[arg(long, default_value_t = 120)]
        max_minutes: i32,
        /// Change buffers to plan with, in minutes.
        #[arg(long, value_delimiter = ',', default_value = "0,1,2,3,5,7,10")]
        buffers: Vec<u32>,
        /// Also compare with a rider who knows every bus's real times. Slow.
        #[arg(long)]
        hindsight: bool,
        #[command(flatten)]
        model: ModelArgs,
    },
}

fn parse_date(s: &str) -> Result<Date, String> {
    Date::parse(s).ok_or_else(|| format!("{s:?} is not a date like 2026-12-14"))
}

fn parse_time(s: &str) -> Result<i32, String> {
    parse_clock(s).ok_or_else(|| format!("{s:?} is not a time like 08:15"))
}

fn load(args: &FeedArgs) -> Result<(Feed, Timetable), Box<dyn Error>> {
    let feed = Feed::load(&args.feed)?;
    let walks = Footpaths::near(
        &feed,
        Walking {
            max_metres: args.walk,
            ..Walking::default()
        },
    );
    let tt = Timetable::new(&feed, args.date, walks);
    if tt.conns.iter().all(|c| !(0..86_400).contains(&c.dep)) {
        return Err(format!("no service on {} in {}", args.date, args.feed.display()).into());
    }
    Ok((feed, tt))
}

fn one_stop(feed: &Feed, query: &str) -> Result<u32, Box<dyn Error>> {
    let hits = feed.find_stops(query);
    match hits.as_slice() {
        [] => Err(format!("no stop matches {query:?}").into()),
        [s] => Ok(*s),
        many => {
            let mut msg = format!("{} stops match {query:?}; give a stop id:", many.len());
            for &s in many.iter().take(12) {
                let st = &feed.stops[s as usize];
                let _ = write!(msg, "\n  {:>8}  {}", st.id, st.name);
            }
            if many.len() > 12 {
                let _ = write!(msg, "\n  and {} more", many.len() - 12);
            }
            Err(msg.into())
        }
    }
}

fn describe_model(m: &ModelArgs) -> String {
    format!(
        "{} runs, seed {}; buses leave the first stop {} s late on average, gain {} s per scheduled minute and spread {} s per root minute, scale {}",
        m.samples, m.seed, m.first_delay, m.drift, m.spread, m.scale
    )
}

fn run(cli: Cli) -> Result<String, Box<dyn Error>> {
    let mut out = String::new();
    match cli.command {
        Command::Stops { feed, query } => {
            let feed = Feed::load(&feed)?;
            for s in feed.find_stops(&query) {
                let st = &feed.stops[s as usize];
                let _ = writeln!(out, "{:>8}  {:>6}  {}", st.id, st.code, st.name);
            }
        }
        Command::Plan {
            feed: fa,
            from,
            to,
            at,
            buffers,
            svg: svg_path,
            no_hindsight,
            model,
        } => {
            let (feed, tt) = load(&fa)?;
            let day = Day { feed: &feed, tt: &tt };
            let (from, to) = (one_stop(&feed, &from)?, one_stop(&feed, &to)?);
            let q = Query {
                from,
                to,
                depart: at,
                buffer: 0,
            };
            let settings = model.settings();
            let buffers: Vec<i32> = buffers.iter().map(|&b| b as i32 * 60).collect();
            let scored = sim::compare(day, settings, q, &buffers);
            if scored.is_empty() {
                return Err(format!(
                    "no way from {} to {} after {}",
                    report::stop(day, from),
                    report::stop(day, to),
                    hhmm(at)
                )
                .into());
            }
            let hs =
                (!no_hindsight).then(|| sim::hindsight(day, settings, q, 2 * (scored[0].itinerary.arrive - at) + 3600));
            let _ = writeln!(
                out,
                "{} to {}, leaving {} on {}",
                report::stop(day, from),
                report::stop(day, to),
                hhmm(at),
                fa.date
            );
            let _ = writeln!(out, "Delays are simulated, not observed: {}.\n", describe_model(&model));
            out.push_str(&report::plan(day, &scored, hs.as_deref()));
            if let Some(path) = svg_path {
                let title = format!(
                    "{} to {}, leaving {} on {}",
                    feed.stops[from as usize].name,
                    feed.stops[to as usize].name,
                    hhmm(at),
                    fa.date
                );
                let sub = format!(
                    "Share of {} simulated runs that had arrived by each time. Delays are simulated.",
                    settings.samples
                );
                std::fs::write(&path, svg::arrivals(&title, &sub, &scored, hs.as_deref()))
                    .map_err(|e| format!("{}: {e}", path.display()))?;
            }
        }
        Command::Model { feed: fa, model } => {
            let (feed, tt) = load(&fa)?;
            let day = Day { feed: &feed, tt: &tt };
            let mut late = sim::timepoint_lateness(day, model.settings());
            if late.is_empty() {
                return Err("the feed marks no timepoints on this day".into());
            }
            late.sort_unstable();
            let n = late.len() as f64;
            let share = |lo: i32, hi: i32| late.iter().filter(|&&d| lo <= d && d <= hi).count() as f64 / n;
            let _ = writeln!(
                out,
                "Departures from timepoints on {}, {}:",
                fa.date,
                describe_model(&model)
            );
            let _ = writeln!(out, "  from 1 min early to 5 late  {}", pct(share(-60, 300)));
            let _ = writeln!(out, "  from 1 min early to 4 late  {}", pct(share(-60, 240)));
            let _ = writeln!(out, "  more than 10 min late       {}", pct(share(601, i32::MAX)));
            for p in [50.0, 90.0, 99.0] {
                let _ = writeln!(
                    out,
                    "  {p:>2.0}th percentile lateness   {} min",
                    minutes(percentile(&late, p))
                );
            }
        }
        Command::Survey {
            feed: fa,
            trips,
            earliest,
            latest,
            max_minutes,
            buffers,
            hindsight,
            model,
        } => {
            let (feed, tt) = load(&fa)?;
            let day = Day { feed: &feed, tt: &tt };
            let buffers: Vec<i32> = buffers.iter().map(|&b| b as i32 * 60).collect();
            let rows = survey::run(
                day,
                model.settings(),
                trips,
                (earliest, latest),
                max_minutes * 60,
                &buffers,
                hindsight,
                |k| {
                    if k % 25 == 0 {
                        eprint!("\r{k} of {trips} trips");
                    }
                },
            );
            eprintln!();
            out.push_str(&survey_report(&fa, &model, &rows));
        }
    }
    Ok(out)
}

fn median(mut v: Vec<i32>) -> i32 {
    v.sort_unstable();
    if v.is_empty() { 0 } else { v[(v.len() - 1) / 2] }
}

fn survey_report(fa: &FeedArgs, model: &ModelArgs, rows: &[survey::Row]) -> String {
    let mut out = String::new();
    let n = rows.len();
    let _ = writeln!(
        out,
        "{n} random trips with at least one change on {}, {}.\n",
        fa.date,
        describe_model(model)
    );
    if n == 0 {
        return out;
    }
    let share = |f: &dyn Fn(&survey::Row) -> bool| rows.iter().filter(|r| f(r)).count() as f64 / n as f64;
    let swapped: Vec<&survey::Row> = rows.iter().filter(|r| r.best.p90 < r.fastest.p90).collect();
    let _ = writeln!(
        out,
        "The fastest plan on paper had the earliest 90th percentile arrival in {} of trips.",
        pct(1.0 - swapped.len() as f64 / n as f64)
    );
    if !swapped.is_empty() {
        let gain: Vec<i32> = swapped.iter().map(|r| r.fastest.p90 - r.best.p90).collect();
        let cost: Vec<i32> = swapped.iter().map(|r| r.best.scheduled - r.fastest.scheduled).collect();
        let _ = writeln!(
            out,
            "In the other {}, a plan with a buffer saved a median {} min at the 90th percentile and cost a median {} min on paper.",
            pct(swapped.len() as f64 / n as f64),
            minutes(median(gain)),
            minutes(median(cost))
        );
    }
    let _ = writeln!(
        out,
        "Median lateness against the fastest plan's scheduled arrival: {} min at the median, {} min at the 90th percentile.",
        minutes(median(
            rows.iter().map(|r| r.fastest.p50 - r.fastest.scheduled).collect()
        )),
        minutes(median(
            rows.iter()
                .map(|r| r.fastest.p90.saturating_sub(r.fastest.scheduled))
                .collect()
        ))
    );
    let stranded = share(&|r| r.fastest.p90 == NEVER);
    if stranded > 0.0 {
        let _ = writeln!(
            out,
            "In {} of trips more than one run in ten ended stranded.",
            pct(stranded)
        );
    }
    if rows.iter().all(|r| r.hindsight.is_some()) {
        let gap: Vec<i32> = rows
            .iter()
            .filter_map(|r| r.hindsight.map(|h| r.best.p90.saturating_sub(h.p90)))
            .collect();
        let _ = writeln!(
            out,
            "Knowing every bus's real times would have cut the best plan's 90th percentile by a median {} min.",
            minutes(median(gap))
        );
    }

    let _ = writeln!(out, "\nChanges in the fastest plans, by scheduled slack:");
    let _ = writeln!(out, "  slack on paper     changes   made");
    let bins = [
        (i32::MIN, 59, "under 1 min"),
        (60, 119, "1 to 2 min"),
        (120, 179, "2 to 3 min"),
        (180, 299, "3 to 5 min"),
        (300, 599, "5 to 10 min"),
        (600, i32::MAX, "10 min or more"),
    ];
    for (lo, hi, name) in bins {
        let (mut count, mut reached, mut made) = (0, 0u64, 0u64);
        for r in rows {
            for &(slack, re, ma) in &r.changes {
                if lo <= slack && slack <= hi {
                    count += 1;
                    reached += u64::from(re);
                    made += u64::from(ma);
                }
            }
        }
        if count > 0 {
            let rate = if reached == 0 {
                "-".to_string()
            } else {
                pct(made as f64 / reached as f64)
            };
            let _ = writeln!(out, "  {name:<16} {count:>9} {rate:>6}");
        }
    }
    let by_transfers = |k: usize| rows.iter().filter(|r| r.transfers == k).count();
    let _ = writeln!(
        out,
        "\nTrips by changes in the fastest plan: one {}, two {}, three or more {}.",
        by_transfers(1),
        by_transfers(2),
        rows.iter().filter(|r| r.transfers >= 3).count()
    );
    out
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(text) => {
            let mut stdout = io::stdout().lock();
            match stdout.write_all(text.as_bytes()).and_then(|()| stdout.flush()) {
                Err(e) if e.kind() != io::ErrorKind::BrokenPipe => {
                    eprintln!("missed-it: {e}");
                    ExitCode::from(2)
                }
                _ => ExitCode::SUCCESS,
            }
        }
        Err(e) => {
            eprintln!("missed-it: {e}");
            ExitCode::from(2)
        }
    }
}
