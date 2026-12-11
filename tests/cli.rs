//! The command line, run as a user would.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::process::Command;

fn run(args: &[&str]) -> (bool, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_missed-it"))
        .args(args)
        .output()
        .unwrap();
    (
        out.status.success(),
        String::from_utf8(out.stdout).unwrap(),
        String::from_utf8(out.stderr).unwrap(),
    )
}

#[test]
fn plan_prints_both_plans_and_draws_a_chart() {
    let svg = std::env::temp_dir().join(format!("missed-it-{}.svg", std::process::id()));
    let (ok, out, err) = run(&[
        "plan",
        "tests/data/tiny",
        "--date",
        "2026-12-14",
        "--from",
        "Depot",
        "--to",
        "105",
        "--at",
        "07:55",
        "--samples",
        "300",
        "--svg",
        svg.to_str().unwrap(),
    ]);
    assert!(ok, "{err}");
    assert!(
        out.contains("Depot (A) to Hospital (E), leaving 07:55 on 2026-12-14"),
        "{out}"
    );
    assert!(out.contains("Delays are simulated, not observed"));
    assert!(
        out.contains("08:22 route 2 toward Hospital from Main Square south side (D)"),
        "{out}"
    );
    assert!(out.contains("change 1: 0.3 min of slack on paper"), "{out}");
    assert!(out.contains("With every bus's real times known in advance"));
    let chart = std::fs::read_to_string(&svg).unwrap();
    assert!(chart.starts_with("<svg") && chart.trim_end().ends_with("</svg>"));
    std::fs::remove_file(svg).unwrap();
}

#[test]
fn ambiguous_stop_lists_the_candidates() {
    let (ok, _, err) = run(&[
        "plan",
        "tests/data/tiny",
        "--date",
        "2026-12-14",
        "--from",
        "main square",
        "--to",
        "E",
        "--at",
        "08:00",
    ]);
    assert!(!ok);
    assert!(err.contains("2 stops match \"main square\""), "{err}");
    assert!(err.contains("Main Square south side"));
}

#[test]
fn no_service_is_an_error() {
    let (ok, _, err) = run(&["model", "tests/data/tiny", "--date", "2026-12-26"]);
    assert!(!ok);
    assert!(err.contains("no service on 2026-12-26"), "{err}");
}

#[test]
fn model_and_survey_run() {
    let (ok, out, err) = run(&["model", "tests/data/tiny", "--date", "2026-12-14", "--samples", "100"]);
    assert!(ok, "{err}");
    assert!(out.contains("from 1 min early to 5 late"));
    let (ok, out, err) = run(&[
        "survey",
        "tests/data/tiny",
        "--date",
        "2026-12-14",
        "--trips",
        "5",
        "--samples",
        "100",
    ]);
    assert!(ok, "{err}");
    assert!(out.contains("random trips with at least one change"), "{out}");
}
