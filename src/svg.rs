//! An SVG chart of arrival times: for each plan, the share of runs that had arrived by each
//! minute. A curve to the left is faster; a steep curve is predictable.

use std::fmt::Write;

use crate::csa::NEVER;
use crate::date::hhmm;
use crate::sim::{Scored, percentile};

// Okabe and Ito's palette, which stays distinct for the common kinds of colour blindness.
const COLOURS: [&str; 6] = ["#0072b2", "#d55e00", "#009e73", "#cc79a7", "#e69f00", "#56b4e9"];

struct Series {
    name: String,
    colour: &'static str,
    dashed: bool,
    arrivals: Vec<i32>,
    scheduled: Option<i32>,
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Draws the chart. `title` goes on top; `hindsight` adds a dashed curve.
pub fn arrivals(title: &str, subtitle: &str, scored: &[Scored], hindsight: Option<&[i32]>) -> String {
    let (w, h) = (820.0, 420.0);
    let (left, right, top, bottom) = (56.0, 190.0, 64.0, 44.0);
    let (pw, ph) = (w - left - right, h - top - bottom);

    let mut series: Vec<Series> = scored
        .iter()
        .take(COLOURS.len())
        .enumerate()
        .map(|(i, s)| {
            let name = if s.buffer == 0 {
                format!("{}. no buffer", i + 1)
            } else {
                format!("{}. buffer {} min", i + 1, s.buffer / 60)
            };
            Series {
                name,
                colour: COLOURS[i],
                dashed: false,
                arrivals: s.arrivals(),
                scheduled: Some(s.itinerary.arrive),
            }
        })
        .collect();
    if let Some(hs) = hindsight {
        series.push(Series {
            name: "knowing every bus".to_string(),
            colour: "#555555",
            dashed: true,
            arrivals: hs.to_vec(),
            scheduled: None,
        });
    }

    let finite = |v: &[i32]| v.iter().copied().filter(|&t| t != NEVER).collect::<Vec<_>>();
    let lo = series
        .iter()
        .filter_map(|s| finite(&s.arrivals).into_iter().min().or(s.scheduled))
        .min()
        .unwrap_or(0);
    let hi = series
        .iter()
        .map(|s| {
            let f = finite(&s.arrivals);
            if f.is_empty() { lo + 600 } else { percentile(&f, 99.5) }
        })
        .max()
        .unwrap_or(lo + 600);
    // Whole minutes, with a little room on both sides.
    let lo = (lo / 60 - 1) * 60;
    let hi = ((hi + 59) / 60 + 1) * 60;
    let x = |t: i32| left + pw * f64::from(t.clamp(lo, hi) - lo) / f64::from(hi - lo);
    let y = |p: f64| top + ph * (1.0 - p);

    let mut s = String::new();
    let _ = writeln!(
        s,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" height="{h}" font-family="Helvetica, Arial, sans-serif" font-size="12">"#
    );
    let _ = writeln!(s, r##"<rect width="{w}" height="{h}" fill="#ffffff"/>"##);
    let _ = writeln!(
        s,
        r##"<text x="{left}" y="24" font-size="15" fill="#222">{}</text>"##,
        esc(title)
    );
    let _ = writeln!(s, r##"<text x="{left}" y="44" fill="#666">{}</text>"##, esc(subtitle));

    // Grid: every 10% faintly, 50% and 90% darker and labelled, and a tick every few minutes.
    for k in 0..=10 {
        let p = f64::from(k) / 10.0;
        let strong = k == 5 || k == 9;
        let _ = writeln!(
            s,
            r##"<line x1="{left}" x2="{}" y1="{y:.1}" y2="{y:.1}" stroke="{}" stroke-width="1"/>"##,
            left + pw,
            if strong { "#bbbbbb" } else { "#eeeeee" },
            y = y(p)
        );
        if strong || k == 0 || k == 10 {
            let _ = writeln!(
                s,
                r##"<text x="{}" y="{:.1}" text-anchor="end" fill="#666">{}%</text>"##,
                left - 6.0,
                y(p) + 4.0,
                k * 10
            );
        }
    }
    let span_min = (hi - lo) / 60;
    let step = [1, 2, 5, 10, 15, 20, 30, 60]
        .into_iter()
        .find(|&m| span_min / m <= 12)
        .unwrap_or(60)
        * 60;
    let mut t = (lo + step - 1) / step * step;
    while t <= hi {
        let _ = writeln!(
            s,
            r##"<line x1="{x:.1}" x2="{x:.1}" y1="{}" y2="{}" stroke="#999"/><text x="{x:.1}" y="{}" text-anchor="middle" fill="#666">{}</text>"##,
            top + ph,
            top + ph + 5.0,
            top + ph + 19.0,
            hhmm(t),
            x = x(t)
        );
        t += step;
    }
    let _ = writeln!(
        s,
        r##"<text x="{}" y="{}" text-anchor="middle" fill="#666">arrival time</text>"##,
        left + pw / 2.0,
        h - 6.0
    );

    // Curves, then a legend to the right of the plot.
    for (
        k,
        Series {
            name,
            colour,
            dashed,
            arrivals: arr,
            scheduled: sched,
        },
    ) in series.iter().enumerate()
    {
        let n = arr.len().max(1) as f64;
        let mut v = arr.clone();
        v.sort_unstable();
        let mut d = format!("M{:.1},{:.1}", x(lo), y(0.0));
        let mut done = 0usize;
        for (i, &t) in v.iter().enumerate() {
            if t == NEVER {
                break;
            }
            if i + 1 < v.len() && v[i + 1] == t {
                continue;
            }
            let before = done as f64 / n;
            done = i + 1;
            let _ = write!(d, " H{:.1} V{:.1} V{:.1}", x(t), y(before), y(done as f64 / n));
        }
        let _ = write!(d, " H{:.1}", x(hi));
        let dash = if *dashed { r#" stroke-dasharray="5 4""# } else { "" };
        let _ = writeln!(
            s,
            r#"<path d="{d}" fill="none" stroke="{colour}" stroke-width="2"{dash}/>"#
        );
        if let Some(t) = sched {
            // A triangle under the axis at the scheduled arrival.
            let (cx, cy) = (x(*t), top + ph);
            let _ = writeln!(
                s,
                r#"<path d="M{cx:.1},{cy:.1} l-5,9 h10 z" fill="{colour}"><title>{}: scheduled {}</title></path>"#,
                esc(name),
                hhmm(*t)
            );
        }
        let ly = top + 6.0 + 20.0 * k as f64;
        let lx = left + pw + 14.0;
        let _ = writeln!(
            s,
            r##"<line x1="{lx:.1}" x2="{:.1}" y1="{ly:.1}" y2="{ly:.1}" stroke="{colour}" stroke-width="2"{dash}/><text x="{:.1}" y="{:.1}" fill="#333">{}</text>"##,
            lx + 22.0,
            lx + 28.0,
            ly + 4.0,
            esc(name)
        );
    }
    let _ = writeln!(
        s,
        r##"<text x="{left}" y="{}" fill="#666" font-size="11">Triangles mark scheduled arrivals.</text>"##,
        top - 6.0
    );
    s.push_str("</svg>\n");
    s
}
