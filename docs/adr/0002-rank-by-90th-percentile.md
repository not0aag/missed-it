# 2. Rank plans by 90th percentile arrival

Status: accepted

## Context

Each plan comes out of the simulation as a few thousand arrival times. The
ranking needs one number. Candidates: mean, median, a high percentile, or
the probability of arriving by a deadline.

The mean is pulled around by the stranded and badly delayed samples, which
are the least reliable part of the model. The median ignores the misses
entirely as long as fewer than half the runs miss, and a change made in 60%
of runs still has a fine median. A deadline would be the right input if the
rider gave one, but most queries do not have one.

## Decision

Rank by the 90th percentile, then the median, then the scheduled arrival.
Show the median, 90th and 99th percentiles and the share of runs where
everything went as planned for every plan.

## Consequences

- A plan that is slower on paper but rarely misses can rank first, which is
  the point.
- Ties at the 90th percentile are common when two plans catch the same last
  bus with plenty of slack; the median then decides.
- A rider with a hard deadline should read the curves in the SVG rather than
  the ranking. Adding `--by HH:MM` to rank by the share arriving before a
  deadline would be a small change.
