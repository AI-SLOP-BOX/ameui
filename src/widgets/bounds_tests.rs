use super::DisplayedMonth;

#[test]
fn displayed_month_names_map_one_based_months_accurately() {
    let expected = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    for (index, name) in expected.iter().enumerate() {
        let month = DisplayedMonth::new(2026, (index + 1) as u32);
        assert_eq!(month.month_name(), *name);
    }
    assert_eq!(DisplayedMonth::default().month_name(), "January");
    assert_eq!(DisplayedMonth::new(2026, 99).month_name(), "December");
    assert!(DisplayedMonth::default().first_weekday_index() < 7);
    assert_eq!(DisplayedMonth::new(2026, 12).first_weekday_index(), 1); // 2026-12-01 is Tuesday
}
