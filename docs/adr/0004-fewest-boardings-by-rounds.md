# 4. Fewest boardings by rescanning in rounds

Status: accepted

## Context

The first version unwound the plain scan's labels. Its plans had the right
arrival times and were valid, and some were absurd: on CARTA's feed a rider
at Market Street was told to ride route 4 out to meet a route 9 bus with a
minute to spare, when the same route 9 bus would pass where they stood half
an hour later. Plans like that made tight changes look far more common than
they are. With them, the survey found that choosing another plan saved a
median 20 minutes at the 90th percentile; without them, 2.7.

Ways to choose among equally early plans:

1. Unwind differently: from the destination, prefer labels and boarding
   points that avoid changes. Cheap, but there is no way to know from
   single-criterion labels whether a choice leads to fewer changes further
   back.
2. Profile or multi-criteria CSA: keep a Pareto set of (arrival, changes)
   per stop. Exact, and needed for a planner that shows several options,
   but each label becomes a list.
3. Rounds, as in RAPTOR: scan again where round k may only board from stops
   reached in earlier rounds, until a round makes the earliest arrival.

## Decision

Option 3, with the plain scan run first to get the earliest arrival, which
bounds every round's scan. Within the chosen round, board each bus at the
last stop the rider can reach it from the same earlier bus.

## Consequences

- Plans have the fewest boardings among the earliest arrivals. The property
  tests check that against a round-by-round fixpoint on random networks.
- A route query costs one scan plus one per boarding. CARTA's plans have one
  or two changes, so that is three or four scans, each cut off at the
  arrival time.
- Among plans with the same arrival and the same number of boardings the
  choice is still the scan's. The buffer sweep usually exposes the
  alternatives that matter, as in the README's example, where the 2 minute
  buffer finds a change at a different stop onto the same bus.
