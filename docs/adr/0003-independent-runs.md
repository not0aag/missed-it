# 3. Delays are independent between vehicles

Status: accepted

## Context

There is no measured delay data for CARTA in this repository, and I could
not find a published on-time figure for CARTA. So the delay model can only
be calibrated to aggregate figures from other agencies, which describe the
distribution of lateness at a stop and nothing about how the lateness of
one bus relates to another's.

Real delays are correlated in at least three ways: the same vehicle's
successive trips, buses sharing a corridor, and the whole network on a bad
day.

## Decision

Model the first kind and not the other two. A run's lateness depends only on
its own random draws and on the lateness its vehicle brings from the
previous trip in its block. Every other pair of runs is independent.

## Consequences

- One parameter set (`first_delay`, `drift`, `spread`, and `scale` to vary
  them together) is enough, and every parameter has a meaning a transit
  planner would recognise.
- Independence makes the two buses of a change late or early independently.
  With positive correlation they would tend to be late together, and
  changes would work more often. The README's numbers for tight changes are
  probably pessimistic on that account.
- Fitting the model to AVL data, and adding a shared corridor or network
  term, are the obvious next steps for anyone who has such data.
