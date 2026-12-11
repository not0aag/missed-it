# Design

The long version of the README's "How it works": what each part does, the
rules it follows, and why.

## The question

A trip planner answers "what is the earliest I can get there", assuming
every bus keeps to its schedule. The rider's question is different: "which
plan should I follow if I want to be there by 10:50, given that buses run
late". The two answers differ most where the schedule offers a tight change,
and on a network where buses come every 30 minutes, missing one change costs
30 minutes.

To answer the rider's question you need three things: a router that gives
sensible plans, a model of how late buses run, and a rider who reacts to a
missed bus the way people do. Each is below.

## Data

```text
GTFS directory -> Feed (flat arrays) -> Timetable for one date -> Router
                                                   |
                                     DelayModel -> realized times per sample -> rider
```

`Feed::load` reads `stops.txt`, `routes.txt`, `trips.txt`, `stop_times.txt`,
and `calendar.txt` and `calendar_dates.txt` if present. It keeps only what
routing and simulation need. Stop times live in one vector and each trip owns
a range of it, so a trip's times are a slice.

The parts of GTFS that bite:

- Times past midnight are written as 24:10:00 or later and belong to the
  service day that started the evening before. A timetable for day D includes
  trips of D-1, D and D+1, shifted by -86400, 0 and +86400 seconds, and keeps
  those that overlap the 30 hours from midnight of D.
- A stop time may have no time at all. Those are filled in by linear
  interpolation between the nearest timed stops, by position in the trip.
  Interpolating by `shape_dist_traveled` would be better where a feed has
  it; CARTA's feed gives every stop a time, so it never comes up there.
- `timepoint` says whether a time is exact. A blank value means exact when
  the time is given, which is what the specification says.
- `location_type` 1 (station) and 2 (entrance) rows are not stops.
- `pickup_type` and `drop_off_type` of 1 forbid boarding or getting off.
- Files may start with a UTF-8 byte order mark.

A trip with `block_id` that ends at the stop where the next trip of the same
block and service starts is marked as continuing it. The rider may stay
aboard, and the vehicle's lateness carries over.

## Routing

### Connections

A timetable is a list of elementary connections, one per hop of each run:
leave stop A at time t1, reach stop B at t2, on run r, as hop h. Sorted by
departure time, that list is all the Connection Scan Algorithm needs.

### One pass, three labels

The scan visits connections in order and keeps, per stop, the earliest time
the rider can be there, and per run, whether the rider is aboard. A
connection can be taken if its run is already aboard or the rider is at its
stop in time.

Two rules complicate that. A buffer: a rider wants some minutes between
getting off one bus and the scheduled departure of the next, but not before
the first bus, and not when staying in their seat. And walks: a rider may
walk between nearby stops, once before the first bus, once between buses and
once at the end.

The paper's simplest version handles walks by requiring footpaths to be
transitively closed. With a 400 m limit that would invent walks of 800 m.
Here each stop has three labels: reached on foot from the origin (no buffer
before boarding), reached by getting off a bus, and reached on foot after
getting off a bus somewhere else (buffer applies to both). Walks are only
relaxed from the middle label, which is what makes them single links.

### Rounds

The pass gives the earliest arrival. It does not give a good plan, because
on a network like CARTA's there are often several plans with the same
arrival, and the scan returns whichever boarded a bus first. A rider at
Market Street who could wait half an hour for route 9 would be told to ride
route 4 out to meet the same route 9 bus with a minute to spare.

So `route` scans again in rounds. Round k may board a bus only from a stop
reached on foot from the origin or in rounds before k; buses boarded in
round k carry on into their block's next trip within the round. The first
round whose labels make the earliest arrival gives the fewest boardings, and
its labels are unwound. Each round costs one scan up to the arrival time, so
a two-change plan costs four scans: the plain one and three rounds. The
earliest-arrival pass also gives the bound that stops each round early.

This is RAPTOR's idea (rounds by number of trips) on CSA's data structure.
A full Pareto set of arrival time against changes is more than this needs:
the rider gets one plan per buffer, and the buffer sweep is where the
trade-off is explored.

### Where to board

Within a round, the scan boards a bus at the first stop it can. When the
rider could also reach a later stop of the same bus from the same earlier
bus (getting off it there, or walking from it), the plan boards at the last
such stop. That never adds a change and usually leaves more slack. A later
stop reached on foot from the origin is used only if the first one was.

### Banned runs

A rider who missed a bus replans without it. `route_avoiding` takes a list
of runs that may not be boarded. A banned run may still be ridden by staying
aboard from the trip before, because that is not boarding.

## The delay model

Per sample, every run gets realized arrival and departure times:

- The delay leaving the first stop is exponential with mean `first_delay`
  (90 s), or the lateness the vehicle brings from its previous trip in the
  block, whichever is larger.
- Each hop adds `drift` seconds per scheduled minute (1 s) and a normal
  amount with standard deviation `spread` per square root of a scheduled
  minute (25 s). That is a random walk with drift in scheduled time.
- A bus never reaches a stop before it left the previous one.
- At a timepoint a bus does not leave early; it waits for the scheduled time.
  Elsewhere it leaves when it arrives plus the scheduled dwell, early or not.
- `scale` multiplies the three parameters.

Draws come from SplitMix64 seeded by (seed, sample, trip, service day), so a
run's times in a sample do not depend on which other runs were realized, in
what order, or on which thread. That is what lets every plan for a query be
ridden through the same delays, and makes the output identical on one
thread or many.

The model's weakness is independence. Real delays are correlated: weather
and traffic hit many buses at once, and buses on the same corridor bunch.
Here runs are independent except through their block. With correlation, a
rider's two buses would tend to be late together, which helps a change; with
bunching, the next bus is sometimes right behind the missed one, which
softens a miss. Both effects would make tight changes look better than they
do here. The numbers in the README should be read as what the shape of the
schedule implies under a plausible model, not as a forecast for CARTA.

## The rider

The rider follows the plan leg by leg. At each boarding they compare when
they reach the stop with when the bus really leaves. If they are late, they
wait until the scheduled departure (they cannot know the bus already left),
add the run to their banned list and replan from where they stand with the
scheduled timetable and the same buffer. After more than 12 misses they are
counted as stranded.

This is a rider without live arrival data. A rider with it would do better,
and the hindsight rider is the limit of that: someone who knows every
realized time in advance and routes on them with no buffer. The gap between
the best plan and the hindsight rider is how much there is to gain from
better information, as opposed to a better choice of plan.

## Comparing plans

For each buffer in the sweep (0, 1, 2, 3, 5, 7 and 10 minutes by default),
the router gives a plan; identical plans are kept once. Each plan is ridden
through the same samples with its own buffer for replanning. Plans whose
arrival times are identical in every sample are merged, since they are the
same choice for the rider whatever their legs say. The rest are ranked by
90th percentile arrival, then median, then scheduled arrival.

Why the 90th percentile: a rider who has to be somewhere picks a plan by how
late it can make them, and nine times in ten is how people talk about
"usually". The median hides exactly the misses this is about.

## Performance

Everything is in flat vectors indexed by `u32`. A `Router` holds its label
arrays and is reused across queries; a scan resets them with `fill` rather
than allocating. The simulation is parallel over samples with rayon, in
batches of 64 samples per task, with a per-thread router and cache of
realized times. The survey is parallel over trips instead, and runs each
trip's samples on one thread, because nested parallelism spent more time
waking threads than working.

Growing many small vectors from many threads at once made glibc's allocator
the bottleneck: a survey of 40 trips spent 2.3 s of its 2.9 s in the kernel
on allocator locks. Reserving each realized trip's vector at its final
length took that to 0.02 s and the survey to 1.0 s, with identical output.
