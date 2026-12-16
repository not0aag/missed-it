<p align="center">
  <img src="docs/img/banner.png" alt="missed it: trip planners assume the bus is on time, this one rides your plan 2,000 times" width="100%">
</p>

<p align="center">
  <a href="https://github.com/not0aag/missed-it/actions/workflows/ci.yml"><img src="https://github.com/not0aag/missed-it/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <img src="https://img.shields.io/badge/rust-1.85%2B-orange" alt="Rust 1.85 or newer">
  <img src="https://img.shields.io/badge/unsafe-forbidden-success" alt="unsafe forbidden">
  <img src="https://img.shields.io/badge/license-MIT%20or%20Apache--2.0-blue" alt="MIT or Apache-2.0">
</p>

<p align="center"><img src="docs/img/numbers.svg" alt="60% of runs make a 1.6 minute change; 52% of changes with under a minute to spare are made; 2.7 minutes earlier nine times in ten when a buffer wins; 88 microseconds to route from one stop to every other" width="100%"></p>

<p align="center"><b><a href="https://not0aag.github.io/try/missed-it">Try it in your browser</a></b>: plan a trip on CARTA's timetable and ride it 2,000 times, with the router compiled to WebAssembly.</p>

A trip planner tells you to get off one bus at 10:16 and catch another at
10:17. That plan is only as good as the first bus being on time, and the
planner never says how often that happens.

`missed-it` finds routes in a real bus network's published timetable, then
rides each plan a few thousand times through simulated delays. When the
rider misses a connection, they do what someone without live arrival data
would do: look at the printed schedule and take the next thing that gets
them there. Plans are ranked by when you would arrive nine times out of ten,
not by the time on paper.

The delays are simulated, not observed. [The delay model](#the-delay-model)
says how they are set and what they were checked against.

## Two plans that look the same

Chattanooga, a Monday in December, leaving Martin Luther King Blvd at 10:00
for Dodson Ave and Bragg St. A trip planner offers two ways to get there.
Both have one change and both arrive at 10:44:

<p align="center"><img src="docs/img/map.png" alt="Map of Chattanooga's bus network with the two plans drawn on it" width="100%"></p>

Both end on the same route 10 bus. The orange plan rides route 13 into
downtown and boards it at Market & Courthouse with a minute and a half to
spare. The blue plan takes route 4 east, walks six minutes along Willow
Street and waits for the same bus to come out of downtown. A trip planner
has no reason to prefer either. Here is what happens when each is ridden
2,000 times:

<p align="center"><img src="docs/img/rides.gif" alt="Animation: 2,000 simulated runs of each plan pile up at their arrival minute; the plan without a buffer sends 40% of runs to the next bus, 35 minutes later" width="100%"></p>

The blue plan gets there by 10:50 nine times in ten. The orange plan does
as well in 60% of runs, and in the other 40% the rider reaches Courthouse
after the route 10 has left and waits 35 minutes for the next one.

<details>
<summary>The command and its full output</summary>

```console
$ missed-it plan carta --date 2026-12-14 --from 814 --to 2225 --at 10:00 --svg chart.svg
M.L.King Blvd. & Palmetto-0 (814) to Dodson & Bragg (2225), leaving 10:00 on 2026-12-14
Delays are simulated, not observed: 2000 runs, seed 1; buses leave the first stop 90 s late on average, gain 1 s per scheduled minute and spread 25 s per root minute, scale 1.

1. planned with a 2.0 min buffer: best bet, and the fastest on paper
   scheduled 10:44, median 10:47, 90% by 10:50, 99% by 10:55; everything as planned in 100% of runs
     walk 6.0 min to M.L.King Blvd. & Fairview-0 (817)
     10:08 route 4 toward EASTGATE HAMILTON PL from M.L.King Blvd. & Fairview-0 (817), off at 10:15 Bailey & Willow-0 (2117)
     walk 6.6 min to Willow & Oak-1 (393)
     10:34 route 10 toward AVONDALE GLENWOOD UTC from Willow & Oak-1 (393), off at 10:44 Dodson Ave & Infantry St-0 (2260)
     walk 0.4 min to Dodson & Bragg (2225)
     change 1: 13 min of slack on paper, made in 100% of runs
2. planned with no buffer: fastest on paper
   scheduled 10:44, median 10:50, 90% by 11:23, 99% by 11:28; everything as planned in 60% of runs
     walk 4.8 min to 10th & Baldwin-1 (1001)
     10:11 route 13 toward DOWNTOWN from 10th & Baldwin-1 (1001), off at 10:16 Market & Courthouse-1 (2161)
     10:17 route 10 toward AVONDALE GLENWOOD UTC from Market & Courthouse-1 (2161), off at 10:44 Dodson Ave & Infantry St-0 (2260)
     walk 0.4 min to Dodson & Bragg (2225)
     change 1: 1.6 min of slack on paper, made in 60% of runs
With every bus's real times known in advance: median 10:47, 90% by 10:50.
```

The last line is a rider who knows in advance when every bus will really
run. They can do no better than the blue plan.

`--svg` draws the arrival times as curves, one per plan, with a triangle at
the scheduled arrival:

![Arrival time curves for the two plans](docs/palmetto-to-dodson.svg)

</details>

## How often do changes work

`survey` picks random trips with at least one change, plans each one with
several buffers, and rides them all. On the same Monday, 400 trips leaving
between 07:00 and 19:00, 1,000 runs each:

<p align="center"><img src="docs/img/survey.png" alt="Bar chart: share of changes made by minutes to spare on paper, from 52% under a minute to 100% at ten minutes or more" width="100%"></p>

```console
$ missed-it survey carta --date 2026-12-14 --trips 400 --samples 1000
```

A change with under a minute to spare is a coin toss, and nearly a third of
the changes in the fastest plans have less than two minutes. Most of
CARTA's routes run to and from downtown every 20 to 50 minutes, so nearly
every trip here has one change (374 of 400; the other 26 have two), and a
missed change usually costs the wait for the next bus on that route.

The fastest plan on paper had the earliest 90th percentile arrival in 48% of
trips. In the other 52%, a plan made with a buffer did better by a median of
2.7 minutes, and usually arrived at the same time on paper. That is the
example above in general form: the schedule often offers several equally
fast ways onto the same bus, and the one with the most slack costs nothing.

With `--hindsight` the survey also rides someone who knows every bus's real
times. The best plan made from the schedule lands a median 0.5 minutes
behind them: picking the right plan in advance gets most of what live data
would.

### How much of that is the delay model

Some of it. The same survey with every delay scaled:

| scale | timepoints 1 early to 5 late | under 1 min made | 3 to 5 min made | fastest plan was best | median gain at p90 |
|------:|-----------------------------:|-----------------:|----------------:|----------------------:|-------------------:|
| 0.75  |                          93% |              54% |             85% |                   52% |            1.9 min |
| 1     |                          82% |              52% |             75% |                   48% |            2.7 min |
| 1.25  |                          68% |              51% |             65% |                   45% |            3.0 min |

A change with under a minute of slack is close to a coin toss at every scale,
because what decides it is whether the first bus is late at all, and in this
model almost every bus is a little late. How often a change with a few
minutes of slack works, and how much a buffer buys, depend on how late buses
run.

## The delay model

Every bus leaves its first stop a little late, more often a little than a
lot, and drifts further behind as it goes. A bus that reaches a timepoint
early waits there until its scheduled time, which is what timepoints are
for. A bus that runs several trips in a row carries its lateness from one
trip into the next. Here is what that gives across every timepoint
departure in the day:

<p align="center"><img src="docs/img/lateness.png" alt="Histogram of how late buses leave timepoints in the model: 82% between one minute early and five minutes late, with a long tail" width="100%"></p>

```console
$ missed-it model carta --date 2026-12-14 --samples 200
Departures from timepoints on 2026-12-14, 200 runs, seed 1; buses leave the first stop 90 s late on average, gain 1 s per scheduled minute and spread 25 s per root minute, scale 1:
  from 1 min early to 5 late  82%
  from 1 min early to 4 late  74%
  more than 10 min late       2%
  50th percentile lateness   2.2 min
  90th percentile lateness   6.4 min
  99th percentile lateness   12 min
```

There is no published on-time figure for CARTA that I could find, so the
defaults were set against agencies that do publish one. TransitCenter's
["Your Bus Is On Time. What Does That Even Mean?"](https://transitcenter.org/bus-time-even-mean/)
(2018) lists weekday on-time performance for TriMet, LA Metro and King County
Metro between 72% and 85% under each agency's own standard, and between 60%
and 75% under a stricter standard of 1 minute early to 4 late.
The model gives 82% from 1 minute early to 5 late, and 74% under the stricter
standard. CARTA's own
[2026 passenger survey](https://www.gocarta.org/wp-content/uploads/2026/05/CARTA-final-report.pdf)
found 59% of fixed-route riders agreeing that buses are generally on time,
which is consistent with that range and not a measurement of it.

The model leaves out what makes real delays hard: a bad day is bad for every
route at once, traffic in one corridor hits every bus that uses it, and
buses bunch. Two buses that are late together make a change easier, and a
bus bunched behind the one you missed makes a miss cheaper, so if anything
this makes tight changes look worse than they are. `--first-delay`,
`--drift`, `--spread` and `--scale` change the parameters, and anyone with
vehicle location data for a network could fit them properly. The exact
definitions are in [docs/DESIGN.md](docs/DESIGN.md#the-delay-model).

## How it works

<p align="center"><img src="docs/img/pipeline.svg" alt="Pipeline: GTFS feed, timetable, route, delays, ride, rank" width="100%"></p>

The feed is read into flat arrays, with every stop time of the day in one
vector. A service day becomes 39,104 elementary connections, each one bus
going from one stop to the next, sorted by departure time.

The router is the Connection Scan Algorithm from Dibbelt, Pajor, Strasser and
Wagner, ["Connection Scan Algorithm"](https://arxiv.org/abs/1703.05997)
(ACM Journal of Experimental Algorithmics, 2018). It is one pass over that
sorted list, and it finds the earliest arrival at every stop in under a
tenth of a millisecond. Two things make the plans sensible rather than just
fast. With buses every half hour there are usually several ways to make the
same arrival, so a second pass counts buses and keeps the plan with the
fewest. And CARTA's feed says which trips the same vehicle runs back to back,
so a rider who can stay in their seat while route 13 turns around downtown
is not counted as changing.

Each plan is then ridden through each simulated day. Every bus gets its real
times from the delay model, keyed by the seed, the day and the bus, so every
plan meets exactly the same delays and the answer is the same on one thread
or sixteen. A missed bus is crossed off for the rest of that day and the
rider replans from where they stand using only the printed timetable.

[docs/DESIGN.md](docs/DESIGN.md) goes through each step in detail, and
[docs/adr](docs/adr) has the decisions that could have gone the other way.

## Usage

```console
$ missed-it stops FEED QUERY
$ missed-it plan FEED --date DATE --from STOP --to STOP --at HH:MM [--buffers 0,1,2,3,5,7,10] [--svg FILE] [--no-hindsight]
$ missed-it model FEED --date DATE
$ missed-it survey FEED --date DATE [--trips 300] [--earliest 07:00] [--latest 19:00] [--max-minutes 120] [--hindsight]
```

`FEED` is a directory holding an unzipped GTFS feed. A stop is given by its
`stop_id`, its `stop_code` or part of its name; when more than one stop
matches, `missed-it` lists them and asks for an id. Walks between stops are
straight-line distance times 1.3 at 1.3 m/s, up to 400 m (`--walk`). Every
command takes `--samples` and `--seed`, and the same seed gives the same
numbers whatever the number of threads.

The examples use the feed that CARTA, the Chattanooga Area Regional
Transportation Authority, publishes on GitHub under a public domain
dedication. They were run on commit `06d176e` (feed version S1000125, valid
2026-08-23 to 2027-05-09):

```console
$ git clone https://github.com/gocarta/gtfs carta-gtfs
$ git -C carta-gtfs checkout 06d176e222f33ee6a1d1449465f742323cc91afa
$ mkdir carta && unzip carta-gtfs/gtfs_current.zip -d carta
```

Build it with `cargo build --release`; the binary is
`target/release/missed-it`. Rust 1.85 or newer.

## Testing

The router is checked against two slow oracles on 6,000 random networks with
walks, vehicles that continue as another trip, and banned runs. A fixpoint
iteration that knows nothing about scan order gives the earliest arrival at
every stop, and a round-by-round fixpoint gives the fewest buses that make
it. Every itinerary is also replayed leg by leg to check that it can really
be taken. Breaking the seated continuation, the walk label or the rounds
each makes these tests fail, and two small hand-built networks pin down
where a rider waits for a bus and where they change.

A seven-stop feed in `tests/data/tiny` covers the parts of GTFS that are easy
to get wrong: a byte order mark, a trip past midnight, a holiday removed by
`calendar_dates.txt`, a stop with no times to interpolate, a station row that
is not a stop, and a block where the rider stays aboard. The command-line
tests run the binary on it, and a parallel run is checked against a serial
one sample for sample.

## Measurements

On a 4 vCPU Intel Xeon (cloud VM), release build, CARTA's Monday 2026-12-14,
the median of three runs of `cargo run --release --example speed -- carta 2026-12-14`:

| stage                                        |   time |
|----------------------------------------------|-------:|
| read the feed (117,713 stop times)           |  34 ms |
| footpaths (14,266 links)                     | 1.3 ms |
| timetable (760 runs, 39,104 connections)     | 2.5 ms |
| one-to-all scan from a random stop and time  |  88 us |
| compare the two plans above, 2000 runs each  |  24 ms |
| hindsight rider, 2000 runs                   | 716 ms |

The survey above (400 trips, up to seven buffers each, 1000 runs per plan)
takes 10 s of wall time on 4 threads, and 2 minutes with `--hindsight`, which
builds and sorts a fresh timetable for every run.

## The pictures

Every picture above is drawn from this repository's output. The
`readme_data` example runs the same commands as the README with the same
seed and writes CSV files, and a Python script (Pillow) draws them:

```console
$ cargo run --release --example readme_data -- carta 2026-12-14 data
$ python scripts/readme_images.py data carta docs/img
```

The map's grey network is CARTA's own `shapes.txt`.

## License

MIT or Apache-2.0, at your option. The CARTA feed is CARTA's, published as
public domain.
