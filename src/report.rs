//! Text output.

use std::fmt::Write;

use crate::csa::{Itinerary, Leg, NEVER};
use crate::date::hhmm;
use crate::sim::{Day, Scored, percentile};

/// A stop's name and id, as `name (id)`.
pub fn stop(day: Day<'_>, s: u32) -> String {
    let st = &day.feed.stops[s as usize];
    format!("{} ({})", st.name, st.id)
}

/// A clock time, or a dash for a rider who never got there.
pub fn clock(t: i32) -> String {
    if t == NEVER { "-".to_string() } else { hhmm(t) }
}

/// Minutes, rounded to the nearest, with one decimal below ten.
pub fn minutes(secs: i32) -> String {
    let m = f64::from(secs) / 60.0;
    if m.abs() < 10.0 {
        format!("{m:.1}")
    } else {
        format!("{m:.0}")
    }
}

/// Whole percent.
pub fn pct(x: f64) -> String {
    format!("{:.0}%", 100.0 * x)
}

/// The scheduled slack at each change of `j`: the next bus's scheduled departure minus the
/// scheduled arrival of the previous one and any walk between them. Staying aboard is not a
/// change.
pub fn change_slack(day: Day<'_>, j: &Itinerary) -> Vec<i32> {
    let conns = &day.tt.conns;
    let mut out = Vec::new();
    let mut ready: Option<i32> = None;
    for leg in &j.legs {
        match *leg {
            Leg::Walk { secs, .. } => ready = ready.map(|t| t + secs),
            Leg::Ride {
                board, alight, stay, ..
            } => {
                if let (Some(t), false) = (ready, stay) {
                    out.push(conns[board as usize].dep - t);
                }
                ready = Some(conns[alight as usize].arr);
            }
        }
    }
    out
}

/// The legs of an itinerary, one line each.
pub fn legs(day: Day<'_>, j: &Itinerary) -> Vec<String> {
    let (feed, tt) = (day.feed, day.tt);
    let mut out = Vec::new();
    for leg in &j.legs {
        match *leg {
            Leg::Walk { to, secs, .. } => {
                out.push(format!("walk {} min to {}", minutes(secs), stop(day, to)));
            }
            Leg::Ride {
                run,
                board,
                alight,
                stay,
            } => {
                let (b, a) = (tt.conns[board as usize], tt.conns[alight as usize]);
                let trip = &feed.trips[tt.runs[run as usize].trip as usize];
                let route = feed.route_of(tt.runs[run as usize].trip);
                let to = if trip.headsign.is_empty() {
                    String::new()
                } else {
                    format!(" toward {}", trip.headsign)
                };
                let how = if stay {
                    format!("stay aboard, it becomes route {}{to}", route.label())
                } else {
                    format!("{} route {}{to} from {}", hhmm(b.dep), route.label(), stop(day, b.from))
                };
                out.push(format!("{how}, off at {} {}", hhmm(a.arr), stop(day, a.to)));
            }
        }
    }
    out
}

/// The comparison table for `plan`.
pub fn plan(day: Day<'_>, scored: &[Scored], hindsight: Option<&[i32]>) -> String {
    let mut s = String::new();
    let fastest = scored.iter().map(|p| p.itinerary.arrive).min().unwrap_or(NEVER);
    for (i, p) in scored.iter().enumerate() {
        let a = p.arrivals();
        let label = match (i, p.itinerary.arrive == fastest) {
            (0, true) => "best bet, and the fastest on paper",
            (0, false) => "best bet",
            (_, true) => "fastest on paper",
            _ => "",
        };
        let buffer = if p.buffer == 0 {
            "no buffer".to_string()
        } else {
            format!("a {} min buffer", minutes(p.buffer))
        };
        let _ = writeln!(
            s,
            "{}. planned with {buffer}{}{label}",
            i + 1,
            if label.is_empty() { "" } else { ": " }
        );
        let _ = writeln!(
            s,
            "   scheduled {}, median {}, 90% by {}, 99% by {}; everything as planned in {} of runs",
            clock(p.itinerary.arrive),
            clock(percentile(&a, 50.0)),
            clock(percentile(&a, 90.0)),
            clock(percentile(&a, 99.0)),
            pct(p.clean())
        );
        for line in legs(day, &p.itinerary) {
            let _ = writeln!(s, "     {line}");
        }
        for (k, slack) in change_slack(day, &p.itinerary).iter().enumerate() {
            let _ = writeln!(
                s,
                "     change {}: {} min of slack on paper, made in {} of runs",
                k + 1,
                minutes(*slack),
                pct(p.made(k as u32 + 1) / p.made(k as u32).max(f64::MIN_POSITIVE))
            );
        }
        let stranded = a.iter().filter(|&&t| t == NEVER).count();
        if stranded > 0 {
            let _ = writeln!(
                s,
                "     stranded after missing the last bus in {} of runs",
                pct(stranded as f64 / a.len() as f64)
            );
        }
    }
    if let Some(h) = hindsight {
        let _ = writeln!(
            s,
            "With every bus's real times known in advance: median {}, 90% by {}.",
            clock(percentile(h, 50.0)),
            clock(percentile(h, 90.0))
        );
    }
    s
}
