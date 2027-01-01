use astreo::recents::Recents;
use std::fs;

#[test]
fn corrupt_recents_notice_is_only_shown_on_quarantine() {
    let directory = tempfile::tempdir().unwrap();
    let location = directory.path().join("recents.json");
    fs::write(&location, "[\n invalid").unwrap();
    let first = Recents::load_from(location.clone()).unwrap();
    assert!(first.entries.is_empty());
    let notice = first.notice.unwrap();
    assert!(notice.contains("Recientes dañados"));
    assert!(notice.contains("línea 2, columna 2"));
    let second = Recents::load_from(location).unwrap();
    assert!(second.entries.is_empty());
    assert!(second.notice.is_none());
}

#[test]
fn stale_quarantine_does_not_repeat_notice() {
    let directory = tempfile::tempdir().unwrap();
    let location = directory.path().join("recents.json");
    fs::write(location.with_extension("json.bad"), "{").unwrap();
    let recents = Recents::load_from(location).unwrap();
    assert!(recents.entries.is_empty());
    assert!(recents.notice.is_none());
}
