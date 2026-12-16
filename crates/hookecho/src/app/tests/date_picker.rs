/// The picker's date must survive the round trip, or picking a day would move it.
#[test]
fn dates_round_trip_through_jiff() {
    for (y, m, d) in [(1991, 6, 5), (2026, 8, 24), (2000, 2, 29), (2011, 12, 31)] {
        let orig = chrono::NaiveDate::from_ymd_opt(y, m, d).unwrap();
        assert_eq!(super::archive_date::from_jiff(super::archive_date::to_jiff(orig)), Some(orig));
    }
}
