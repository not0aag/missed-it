# 1. The simulated rider replans from the printed schedule

Status: accepted

## Context

When a rider misses a bus in the simulation, something has to decide what
they do next. The options:

1. Replan with the scheduled timetable, as someone with a paper schedule or
   a planner that ignores live data would.
2. Replan with the realized times of the current sample, as someone with
   perfect live arrival predictions would.
3. Something in between: realized times for buses already on the road,
   scheduled times for the rest.

The question the tool asks is how good a plan made in advance from the
schedule is. Option 2 would make every miss cheap and hide the cost of a bad
plan. Option 3 needs a model of prediction error that there is no data here
to fit.

## Decision

Option 1. After a miss, the rider waits until the missed bus's scheduled
departure (they cannot tell it has already gone), bans that run, and routes
again from where they stand with the scheduled timetable and the plan's own
buffer.

Perfect information is still measured, as a separate rider (`hindsight`)
who knows every realized time before setting out.

## Consequences

- The best plan and the hindsight rider bracket what a real rider with live
  data would get.
- A rider can miss the replacement plan too, and on a network with long
  headways a second miss is expensive. After more than 12 misses the sample
  counts as stranded. In the README's survey no trip had more than one run
  in ten end that way.
- Waiting for the scheduled departure means a rider who arrives one minute
  after a bus that left two minutes early waits for nothing. In the model
  buses only leave early at stops that are not timepoints, so this is rare.
