# missed-it

A trip planner tells you to get off one bus at 10:16 and catch another at
10:17. That plan is only as good as the first bus being on time, and the
planner never says how often that happens.

`missed-it` routes over a GTFS feed with the Connection Scan Algorithm, then
rides each plan a few thousand times through simulated bus delays. When the
rider misses a connection, they do what a rider without live arrival data
would do: they look at the printed schedule and take the next thing that gets
them there. What comes out is a distribution of arrival times for each plan,
the share of runs in which each change was made, and a ranking by the time you
would arrive nine times out of ten rather than by the time on paper.

The delays are simulated, not observed. The section on the delay model says
how they are set and what they were checked against.

## An example

Chattanooga, a Monday in December, from Martin Luther King Blvd at Palmetto
St to Dodson Ave at Bragg St, leaving at 10:00. Two plans, each with one
change, arrive at the same minute on paper:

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

Both plans end on the same bus: the route 10 that starts at 10:15 at Market
and 12th, passes Market & Courthouse at 10:17 and Willow & Oak at 10:34, and
reaches Dodson at 10:44. The second plan rides route 13 into downtown and
boards that bus at Courthouse with a minute and a half to spare. The first
takes route 4 east instead, walks six minutes along Willow Street and waits
at Willow & Oak for the same bus to come out of downtown. On paper they are
equally good, one change and 10:44, and a trip planner has no reason to
prefer either. Ridden 2000 times, the first change is made in practically
every run and the second in 60%. In the other 40% the rider waits for the
next route 10, 35 minutes behind.

The last line is a rider who knows in advance when every bus will really
run. Here they can do no better than the first plan, which is as close as
this gets to a guarantee that the plan is the right one.

`--svg` draws the arrival times. Each curve is the share of runs that had
arrived by each time, and the triangle under the axis is the scheduled
arrival:

![Arrival time curves for the two plans](docs/palmetto-to-dodson.svg)

## How often do changes work

`survey` picks random trips with at least one change, plans each one at every
buffer, and rides them all. On the same Monday, 400 trips leaving between
07:00 and 19:00, 1000 runs each:

```console
$ missed-it survey carta --date 2026-12-14 --trips 400 --samples 1000
```

| slack on paper | changes | made |
|----------------|--------:|-----:|
| under 1 min    |      80 |  52% |
| 1 to 2 min     |      51 |  63% |
| 2 to 3 min     |      31 |  64% |
| 3 to 5 min     |      63 |  75% |
| 5 to 10 min    |      65 |  93% |
| 10 min or more |     136 | 100% |

A change with under a minute of slack on paper is a coin toss, and nearly a
third of the changes in the fastest plans have less than two minutes. Most of
CARTA's routes run to and from downtown every 20 to 50 minutes, so nearly
every trip here has one change (374 of 400; the other 26 have two), and a
missed change usually costs the wait for the next bus on that route.

The fastest plan on paper had the earliest 90th percentile arrival in 48% of
trips. In the other 52%, a plan made with a buffer did better at the 90th
percentile by a median of 2.7 minutes, and in the median case it arrived at
the same time on paper. That is the example above in general form: the
schedule often offers several equally fast ways onto the same bus, and the
one with the most slack costs nothing.

With `--hindsight` the survey also rides a rider who knows every bus's real
times. The best plan made from the schedule has a 90th percentile a median
0.5 minutes behind theirs: picking the right plan in advance gets most of what
live data would.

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

Each run's lateness leaving its first stop is exponential with a mean of 90
seconds, or the lateness of the vehicle arriving from its previous trip in
the block, whichever is larger. From there it drifts by 1 second per
scheduled minute and spreads like a random walk, 25 seconds per square root
of a scheduled minute. A bus is never early leaving a timepoint: it holds
until the scheduled time, which is what timepoints are for. Arrivals are not
held, so a bus can reach a stop early.

`missed-it model` shows what the model says about every timepoint
departure in the day:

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

What the model leaves out is what makes real delays hard: a bad day is bad
for every route at once, traffic in one corridor hits every bus that uses it,
and buses bunch. Here each run's delays are independent of every other run's
except through the block. Two buses that are late together make a change
easier, and a bus bunched behind the one you missed makes a miss cheaper, so
if anything this makes tight changes look worse than they are.
`--first-delay`, `--drift`, `--spread` and `--scale` change the parameters,
and anyone with vehicle location data for a network could fit them properly.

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

## How it works

The feed is read into flat arrays: stops, trips, and every stop time in one
vector with each trip owning a range of it. Stop times without a time are
interpolated by position between the timed stops around them. A service day
is built from the trips that run that day, the day before (for trips that run
past midnight, which GTFS writes as 25:10:00) and the day after, turned into
39,104 elementary connections for CARTA's Monday and sorted by departure.

The router is the Connection Scan Algorithm from Dibbelt, Pajor, Strasser and
Wagner, ["Connection Scan Algorithm"](https://arxiv.org/abs/1703.05997)
(ACM Journal of Experimental Algorithmics, 2018): one pass over the
sorted connections, keeping an earliest arrival per stop and a flag per trip.
It keeps three labels per stop instead of one, because walking and change
buffers interact: arriving on foot from the origin, arriving by bus, and
arriving by bus then walking. The buffer applies only after a bus, and a walk
is never followed by another walk, so the footpaths do not need to be
transitively closed.

That pass gives the earliest arrival but not a sensible plan. With buses
every half hour there are usually several ways to make the same arrival, and
the scan settles on whichever boards a bus first, which can mean riding
another bus out to meet the one you could have waited for. So the router
scans again in rounds, one per bus boarded, stops at the first round that
makes the earliest arrival, and unwinds that round's labels. Where the
rider could get on the last bus at several stops from the same earlier bus,
it picks the last of them.

Vehicles that run several trips in a row matter too. CARTA's feed gives each
trip a `block_id`, and when one trip ends where the next trip of its block
starts, the rider can stay in their seat: route 13's bus out to State Line
comes back into downtown as the next route 13. The router treats that as no
change, the simulation can never miss it, and the second trip starts with
the first trip's lateness.

A plan is then ridden through each sample. Every run in the sample gets
realized times from the delay model, keyed by the seed, the sample and the
run, so a sample is the same whichever thread computes it and every plan for
one query is ridden through the same delays. A missed bus is banned for the
rest of that sample and the rider replans from where they are with the
scheduled timetable. Plans that come out with identical arrivals in every
sample are merged, and the rest are ranked by 90th percentile arrival, then
median, then scheduled time.

The hindsight rider builds a timetable from one sample's realized times and
routes on it with no buffer.

[docs/DESIGN.md](docs/DESIGN.md) has more on each of these, and
[docs/adr](docs/adr) has the decisions that could have gone the other way.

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

## License

MIT or Apache-2.0, at your option. The CARTA feed is CARTA's, published as
public domain.
