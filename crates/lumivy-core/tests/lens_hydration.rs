#![cfg(feature = "lens")]

use lumivy_core::lens::{
    hydration_report, record_hydration_replaced, record_hydration_reused,
    record_hydration_signal_mismatch, record_hydration_unexpected, reset_hydration_report, Origin,
};

#[test]
fn hydration_report_counts_and_resets() {
    reset_hydration_report();
    record_hydration_reused();
    record_hydration_reused();
    record_hydration_replaced();
    record_hydration_unexpected();
    record_hydration_signal_mismatch(Origin::new("src/app.rs", 12, 5));
    let report = hydration_report();
    assert_eq!(report.reused, 2);
    assert_eq!(report.replaced, 1);
    assert_eq!(report.unexpected, 1);
    assert_eq!(report.mismatched_signals(), 1);
    assert!(report.summary().contains("src/app.rs:12:5"));
    assert!(report.summary().contains("2 reused"));
    reset_hydration_report();
    assert_eq!(hydration_report().summary(), "");
}
