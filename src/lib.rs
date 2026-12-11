//! Transit routing that admits buses are late.
//!
//! A trip planner shows the fastest way across town as if every bus kept to its schedule. This
//! crate reads a GTFS feed, finds itineraries with the Connection Scan Algorithm, and then rides each
//! one thousands of times through simulated delays, with a rider who replans when a connection is
//! missed. What comes out is a distribution of arrival times instead of a single number, and a way
//! to compare a fast plan with a tight change against a slower one that almost always works.

pub mod csa;
pub mod date;
pub mod delay;
pub mod gtfs;
pub mod report;
pub mod sim;
pub mod survey;
pub mod svg;
pub mod timetable;
