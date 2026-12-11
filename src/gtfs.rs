//! Reading a static GTFS feed from an unzipped directory.
//!
//! Only the parts that routing needs are kept: stops, routes, trips with their stop times, and
//! the service calendar. Identifiers are interned to dense `u32` indices on the way in, so that
//! everything after loading works on vectors instead of string maps.

use std::collections::HashMap;
use std::fmt;
use std::fs::File;
use std::ops::Range;
use std::path::{Path, PathBuf};

use crate::date::{Date, parse_time};

/// A stop or platform where riders board and alight.
#[derive(Clone, Debug)]
pub struct Stop {
    /// `stop_id` from the feed.
    pub id: String,
    /// `stop_code`, the number printed on the sign, if any.
    pub code: String,
    /// `stop_name`.
    pub name: String,
    /// Latitude in degrees.
    pub lat: f64,
    /// Longitude in degrees.
    pub lon: f64,
}

/// A route, such as "4 Eastgate/Hamilton Pl".
#[derive(Clone, Debug)]
pub struct Route {
    /// `route_id`.
    pub id: String,
    /// `route_short_name`.
    pub short_name: String,
    /// `route_long_name`.
    pub long_name: String,
}

impl Route {
    /// The name riders use: the short name if there is one, else the long one.
    pub fn label(&self) -> &str {
        if self.short_name.is_empty() {
            &self.long_name
        } else {
            &self.short_name
        }
    }
}

/// One scheduled run of a vehicle along a route, on the days of one service pattern.
#[derive(Clone, Debug)]
pub struct Trip {
    /// `trip_id`.
    pub id: String,
    /// Index into [`Feed::routes`].
    pub route: u32,
    /// Index into [`Feed::services`].
    pub service: u32,
    /// `trip_headsign`.
    pub headsign: String,
    /// `block_id`: trips that share it on a service are run one after another by the same vehicle.
    pub block: String,
    /// The trip the same vehicle runs just before this one, if it ends at the stop where this one
    /// starts. A rider may stay on board from that trip into this one, and its lateness carries
    /// over.
    pub continues: Option<u32>,
    /// This trip's stop times, a range of [`Feed::stop_times`] in stop order.
    pub stop_times: Range<usize>,
}

/// A trip's visit to one stop. Times are seconds after the start of the service day.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StopTime {
    /// Index into [`Feed::stops`].
    pub stop: u32,
    /// Arrival time.
    pub arr: i32,
    /// Departure time.
    pub dep: i32,
    /// Whether the schedule promises this time (GTFS `timepoint`). Operators hold buses that run
    /// early at timepoints, and only at timepoints.
    pub timepoint: bool,
    /// Whether riders may board here (`pickup_type` is not 1).
    pub pickup: bool,
    /// Whether riders may get off here (`drop_off_type` is not 1).
    pub drop_off: bool,
}

/// When a `service_id` runs.
#[derive(Clone, Debug, Default)]
pub struct Service {
    /// `service_id`.
    pub id: String,
    /// Monday through Sunday, from `calendar.txt`.
    pub weekdays: [bool; 7],
    /// First and last day of the `calendar.txt` range, inclusive. `None` if the service only
    /// appears in `calendar_dates.txt`.
    pub range: Option<(Date, Date)>,
    /// Extra days from `calendar_dates.txt` (exception type 1).
    pub added: Vec<Date>,
    /// Removed days from `calendar_dates.txt` (exception type 2).
    pub removed: Vec<Date>,
}

impl Service {
    /// Whether the service runs on `day`.
    pub fn runs_on(&self, day: Date) -> bool {
        if self.removed.contains(&day) {
            return false;
        }
        if self.added.contains(&day) {
            return true;
        }
        match self.range {
            Some((start, end)) => start <= day && day <= end && self.weekdays[day.weekday()],
            None => false,
        }
    }
}

/// A loaded feed.
#[derive(Clone, Debug, Default)]
pub struct Feed {
    /// All stops. Stations (`location_type` 1) and entrances are left out.
    pub stops: Vec<Stop>,
    /// All routes.
    pub routes: Vec<Route>,
    /// All trips that have at least two stop times.
    pub trips: Vec<Trip>,
    /// Stop times of every trip, grouped by trip and sorted by `stop_sequence`.
    pub stop_times: Vec<StopTime>,
    /// All services.
    pub services: Vec<Service>,
    /// `agency_timezone` of the first agency, for display.
    pub timezone: String,
    /// `feed_version` from `feed_info.txt`, if present.
    pub version: String,
}

/// Something wrong with a feed.
#[derive(Debug)]
pub enum Error {
    /// A file could not be opened.
    Io(PathBuf, std::io::Error),
    /// A file is not valid CSV.
    Csv(PathBuf, csv::Error),
    /// A required column is missing.
    MissingColumn(&'static str, &'static str),
    /// A value could not be understood.
    Bad {
        /// File name, such as `stop_times.txt`.
        file: &'static str,
        /// Line number in the file, counting the header as line 1.
        line: u64,
        /// What was wrong.
        what: String,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(p, e) => write!(f, "{}: {e}", p.display()),
            Error::Csv(p, e) => write!(f, "{}: {e}", p.display()),
            Error::MissingColumn(file, col) => write!(f, "{file}: no column named {col}"),
            Error::Bad { file, line, what } => write!(f, "{file} line {line}: {what}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io(_, e) => Some(e),
            Error::Csv(_, e) => Some(e),
            _ => None,
        }
    }
}

/// A CSV file with its columns looked up by name.
struct Table {
    file: &'static str,
    path: PathBuf,
    reader: csv::Reader<File>,
    columns: HashMap<String, usize>,
}

impl Table {
    /// Opens `dir/file`. Returns `Ok(None)` if the file does not exist.
    fn open(dir: &Path, file: &'static str) -> Result<Option<Table>, Error> {
        let path = dir.join(file);
        let f = match File::open(&path) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(Error::Io(path, e)),
        };
        let mut reader = csv::ReaderBuilder::new().flexible(true).from_reader(f);
        let headers = reader.headers().map_err(|e| Error::Csv(path.clone(), e))?;
        let columns = headers
            .iter()
            .enumerate()
            .map(|(i, h)| (h.trim_start_matches('\u{feff}').trim().to_string(), i))
            .collect();
        Ok(Some(Table {
            file,
            path,
            reader,
            columns,
        }))
    }

    fn require(dir: &Path, file: &'static str) -> Result<Table, Error> {
        Table::open(dir, file)?.ok_or_else(|| {
            Error::Io(
                dir.join(file),
                std::io::Error::new(std::io::ErrorKind::NotFound, "required file is missing"),
            )
        })
    }

    fn col(&self, name: &'static str) -> Result<usize, Error> {
        self.columns
            .get(name)
            .copied()
            .ok_or(Error::MissingColumn(self.file, name))
    }

    fn opt_col(&self, name: &str) -> Option<usize> {
        self.columns.get(name).copied()
    }

    /// Calls `f` with each record and its line number.
    fn each(&mut self, mut f: impl FnMut(&csv::StringRecord, u64) -> Result<(), Error>) -> Result<(), Error> {
        let mut rec = csv::StringRecord::new();
        loop {
            match self.reader.read_record(&mut rec) {
                Ok(true) => {}
                Ok(false) => return Ok(()),
                Err(e) => return Err(Error::Csv(self.path.clone(), e)),
            }
            let line = rec.position().map_or(0, |p| p.line());
            f(&rec, line)?;
        }
    }
}

fn field(rec: &csv::StringRecord, col: Option<usize>) -> &str {
    col.and_then(|c| rec.get(c)).map_or("", str::trim)
}

fn bad(file: &'static str, line: u64, what: impl Into<String>) -> Error {
    Error::Bad {
        file,
        line,
        what: what.into(),
    }
}

impl Feed {
    /// Loads a feed from a directory holding the unzipped GTFS text files.
    pub fn load(dir: &Path) -> Result<Feed, Error> {
        let mut feed = Feed::default();
        let mut stop_index: HashMap<String, u32> = HashMap::new();
        let mut route_index: HashMap<String, u32> = HashMap::new();
        let mut service_index: HashMap<String, u32> = HashMap::new();

        // Agency and feed info are only for display.
        if let Some(mut t) = Table::open(dir, "agency.txt")? {
            let tz = t.opt_col("agency_timezone");
            let mut first = true;
            t.each(|r, _| {
                if first {
                    feed.timezone = field(r, tz).to_string();
                    first = false;
                }
                Ok(())
            })?;
        }
        if let Some(mut t) = Table::open(dir, "feed_info.txt")? {
            let v = t.opt_col("feed_version");
            t.each(|r, _| {
                feed.version = field(r, v).to_string();
                Ok(())
            })?;
        }

        let mut t = Table::require(dir, "stops.txt")?;
        let (id, lat, lon) = (
            Some(t.col("stop_id")?),
            Some(t.col("stop_lat")?),
            Some(t.col("stop_lon")?),
        );
        let (name, code, kind) = (
            t.opt_col("stop_name"),
            t.opt_col("stop_code"),
            t.opt_col("location_type"),
        );
        t.each(|r, line| {
            // Only plain stops (type 0 or blank) and boarding areas (4) are places a vehicle stops.
            if !matches!(field(r, kind), "" | "0" | "4") {
                return Ok(());
            }
            let id = field(r, id).to_string();
            let coord = |c, what| {
                field(r, c)
                    .parse::<f64>()
                    .map_err(|_| bad("stops.txt", line, format!("bad {what} for stop {id}")))
            };
            let stop = Stop {
                lat: coord(lat, "stop_lat")?,
                lon: coord(lon, "stop_lon")?,
                code: field(r, code).to_string(),
                name: field(r, name).to_string(),
                id: id.clone(),
            };
            if stop_index.insert(id.clone(), feed.stops.len() as u32).is_some() {
                return Err(bad("stops.txt", line, format!("stop {id} appears twice")));
            }
            feed.stops.push(stop);
            Ok(())
        })?;

        let mut t = Table::require(dir, "routes.txt")?;
        let id = Some(t.col("route_id")?);
        let (short, long) = (t.opt_col("route_short_name"), t.opt_col("route_long_name"));
        t.each(|r, _| {
            let id = field(r, id).to_string();
            route_index.insert(id.clone(), feed.routes.len() as u32);
            feed.routes.push(Route {
                id,
                short_name: field(r, short).to_string(),
                long_name: field(r, long).to_string(),
            });
            Ok(())
        })?;

        let mut service = |id: &str, services: &mut Vec<Service>| -> u32 {
            *service_index.entry(id.to_string()).or_insert_with(|| {
                services.push(Service {
                    id: id.to_string(),
                    ..Service::default()
                });
                services.len() as u32 - 1
            })
        };

        if let Some(mut t) = Table::open(dir, "calendar.txt")? {
            let id = Some(t.col("service_id")?);
            let days = [
                t.col("monday")?,
                t.col("tuesday")?,
                t.col("wednesday")?,
                t.col("thursday")?,
                t.col("friday")?,
                t.col("saturday")?,
                t.col("sunday")?,
            ];
            let (start, end) = (Some(t.col("start_date")?), Some(t.col("end_date")?));
            let services = &mut feed.services;
            t.each(|r, line| {
                let s = service(field(r, id), services) as usize;
                for (w, &c) in days.iter().enumerate() {
                    services[s].weekdays[w] = field(r, Some(c)) == "1";
                }
                let date = |c| Date::parse_gtfs(field(r, c)).ok_or_else(|| bad("calendar.txt", line, "bad date"));
                services[s].range = Some((date(start)?, date(end)?));
                Ok(())
            })?;
        }
        if let Some(mut t) = Table::open(dir, "calendar_dates.txt")? {
            let (id, date, kind) = (
                Some(t.col("service_id")?),
                Some(t.col("date")?),
                Some(t.col("exception_type")?),
            );
            let services = &mut feed.services;
            t.each(|r, line| {
                let s = service(field(r, id), services) as usize;
                let d = Date::parse_gtfs(field(r, date)).ok_or_else(|| bad("calendar_dates.txt", line, "bad date"))?;
                match field(r, kind) {
                    "1" => services[s].added.push(d),
                    "2" => services[s].removed.push(d),
                    other => return Err(bad("calendar_dates.txt", line, format!("exception_type {other:?}"))),
                }
                Ok(())
            })?;
        }

        let mut t = Table::require(dir, "trips.txt")?;
        let (id, route, svc) = (
            Some(t.col("trip_id")?),
            Some(t.col("route_id")?),
            Some(t.col("service_id")?),
        );
        let (headsign, block) = (t.opt_col("trip_headsign"), t.opt_col("block_id"));
        let mut trip_index: HashMap<String, u32> = HashMap::new();
        let mut trips = Vec::new();
        {
            let services = &mut feed.services;
            t.each(|r, line| {
                let rid = field(r, route);
                let route = *route_index
                    .get(rid)
                    .ok_or_else(|| bad("trips.txt", line, format!("unknown route_id {rid}")))?;
                let id = field(r, id).to_string();
                if trip_index.insert(id.clone(), trips.len() as u32).is_some() {
                    return Err(bad("trips.txt", line, format!("trip {id} appears twice")));
                }
                trips.push(Trip {
                    id,
                    route,
                    service: service(field(r, svc), services),
                    headsign: field(r, headsign).to_string(),
                    block: field(r, block).to_string(),
                    continues: None,
                    stop_times: 0..0,
                });
                Ok(())
            })?;
        }

        // Stop times arrive in any order. Collect them per trip, then sort each trip by sequence.
        let mut t = Table::require(dir, "stop_times.txt")?;
        let (trip, stop, seq) = (
            Some(t.col("trip_id")?),
            Some(t.col("stop_id")?),
            Some(t.col("stop_sequence")?),
        );
        let (arr, dep) = (t.opt_col("arrival_time"), t.opt_col("departure_time"));
        let (tp, pickup, drop) = (
            t.opt_col("timepoint"),
            t.opt_col("pickup_type"),
            t.opt_col("drop_off_type"),
        );
        let mut raw: Vec<Raw> = Vec::new();
        t.each(|r, line| {
            let tid = field(r, trip);
            let Some(&ti) = trip_index.get(tid) else {
                return Err(bad("stop_times.txt", line, format!("unknown trip_id {tid}")));
            };
            let sid = field(r, stop);
            let Some(&si) = stop_index.get(sid) else {
                return Err(bad("stop_times.txt", line, format!("unknown stop_id {sid}")));
            };
            let sq = field(r, seq)
                .parse::<u32>()
                .map_err(|_| bad("stop_times.txt", line, "stop_sequence is not a whole number"))?;
            let time = |c| {
                let s = field(r, c);
                if s.is_empty() {
                    Ok(None)
                } else {
                    parse_time(s)
                        .map(Some)
                        .ok_or_else(|| bad("stop_times.txt", line, format!("bad time {s:?}")))
                }
            };
            let (a, d) = (time(arr)?, time(dep)?);
            let (a, d) = (a.or(d), d.or(a));
            raw.push(Raw {
                trip: ti,
                seq: sq,
                arr: a,
                dep: d,
                st: StopTime {
                    stop: si,
                    arr: 0,
                    dep: 0,
                    // A blank timepoint means exact if the times are given.
                    timepoint: match field(r, tp) {
                        "0" => false,
                        "1" => true,
                        _ => a.is_some(),
                    },
                    pickup: field(r, pickup) != "1",
                    drop_off: field(r, drop) != "1",
                },
            });
            Ok(())
        })?;
        raw.sort_unstable_by_key(|x| (x.trip, x.seq));

        let mut i = 0;
        while i < raw.len() {
            let ti = raw[i].trip;
            let mut j = i;
            while j < raw.len() && raw[j].trip == ti {
                j += 1;
            }
            let group = &raw[i..j];
            i = j;
            if group.len() < 2 {
                continue;
            }
            let start = feed.stop_times.len();
            if let Some(w) = group.windows(2).find(|w| w[0].seq == w[1].seq) {
                return Err(bad(
                    "stop_times.txt",
                    0,
                    format!("trip {} has stop_sequence {} twice", trips[ti as usize].id, w[0].seq),
                ));
            }
            let times = interpolate(group.iter().map(|g| (g.arr, g.dep)).collect()).ok_or_else(|| {
                bad(
                    "stop_times.txt",
                    0,
                    format!("trip {} lacks a first or last time", trips[ti as usize].id),
                )
            })?;
            for (g, (a, d)) in group.iter().zip(times) {
                feed.stop_times.push(StopTime { arr: a, dep: d, ..g.st });
            }
            let st = &feed.stop_times[start..];
            if st.windows(2).any(|w| w[1].arr < w[0].dep) || st.iter().any(|s| s.dep < s.arr) {
                return Err(bad(
                    "stop_times.txt",
                    0,
                    format!("trip {} goes back in time", trips[ti as usize].id),
                ));
            }
            let mut trip = trips[ti as usize].clone();
            trip.stop_times = start..feed.stop_times.len();
            feed.trips.push(trip);
        }
        feed.link_blocks();
        Ok(feed)
    }

    /// Fills in [`Trip::continues`] from block ids.
    fn link_blocks(&mut self) {
        let mut blocks: HashMap<(&str, u32), Vec<u32>> = HashMap::new();
        for (i, t) in self.trips.iter().enumerate() {
            if !t.block.is_empty() {
                blocks.entry((t.block.as_str(), t.service)).or_default().push(i as u32);
            }
        }
        let first = |t: &Trip| self.stop_times[t.stop_times.start];
        let last = |t: &Trip| self.stop_times[t.stop_times.end - 1];
        let mut links = Vec::new();
        for mut v in blocks.into_values() {
            v.sort_by_key(|&i| first(&self.trips[i as usize]).dep);
            for w in v.windows(2) {
                let (a, b) = (&self.trips[w[0] as usize], &self.trips[w[1] as usize]);
                if last(a).stop == first(b).stop && last(a).arr <= first(b).dep {
                    links.push((w[1], w[0]));
                }
            }
        }
        for (b, a) in links {
            self.trips[b as usize].continues = Some(a);
        }
    }

    /// Finds stops by `stop_id`, then `stop_code`, then a case-insensitive substring of the name.
    pub fn find_stops(&self, query: &str) -> Vec<u32> {
        let q = query.trim();
        for exact in [
            |s: &Stop, q: &str| s.id == q,
            |s: &Stop, q: &str| !s.code.is_empty() && s.code == q,
        ] {
            let hits: Vec<u32> = (0..self.stops.len() as u32)
                .filter(|&i| exact(&self.stops[i as usize], q))
                .collect();
            if !hits.is_empty() {
                return hits;
            }
        }
        let q = q.to_lowercase();
        (0..self.stops.len() as u32)
            .filter(|&i| self.stops[i as usize].name.to_lowercase().contains(&q))
            .collect()
    }

    /// The route of a trip.
    pub fn route_of(&self, trip: u32) -> &Route {
        &self.routes[self.trips[trip as usize].route as usize]
    }
}

/// A row of `stop_times.txt` before its trip is put in order. Times may be missing.
struct Raw {
    trip: u32,
    seq: u32,
    arr: Option<i32>,
    dep: Option<i32>,
    st: StopTime,
}

/// Fills in missing times by linear interpolation between the nearest given ones, by stop index.
/// The first and last stop must have times.
fn interpolate(times: Vec<(Option<i32>, Option<i32>)>) -> Option<Vec<(i32, i32)>> {
    let n = times.len();
    let (first, last) = (times.first()?, times.last()?);
    if first.0.is_none() || last.0.is_none() {
        return None;
    }
    let mut out = Vec::with_capacity(n);
    let mut prev = 0;
    for (i, &(a, d)) in times.iter().enumerate() {
        match (a, d) {
            (Some(a), Some(d)) => {
                out.push((a, d));
                prev = i;
            }
            _ => {
                let next = (i..n).find(|&k| times[k].0.is_some())?;
                let (t0, t1) = (out[prev].1, times[next].0?);
                let t = t0 + (t1 - t0) * (i - prev) as i32 / (next - prev) as i32;
                out.push((t, t));
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interpolates_between_known_times() {
        let t = interpolate(vec![
            (Some(100), Some(110)),
            (None, None),
            (None, None),
            (Some(140), Some(140)),
        ])
        .unwrap();
        assert_eq!(t, vec![(100, 110), (120, 120), (130, 130), (140, 140)]);
        assert!(interpolate(vec![(None, None), (Some(1), Some(1))]).is_none());
    }

    #[test]
    fn exceptions_override_the_weekly_pattern() {
        let mon = Date::new(2026, 12, 14).unwrap();
        let mut s = Service {
            weekdays: [true, true, true, true, true, false, false],
            range: Some((mon, mon.add_days(30))),
            ..Service::default()
        };
        assert!(s.runs_on(mon));
        assert!(!s.runs_on(mon.add_days(5)));
        assert!(!s.runs_on(mon.add_days(-7)));
        s.removed.push(mon);
        s.added.push(mon.add_days(5));
        assert!(!s.runs_on(mon));
        assert!(s.runs_on(mon.add_days(5)));
    }
}
