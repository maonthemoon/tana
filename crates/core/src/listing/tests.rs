use std::ffi::{OsStr, OsString};
use std::time::{Duration, Instant, UNIX_EPOCH};

use hikidashi_core::migemo::Dict;
use super::{
    AppliedChanges, Attributes, Change, ChangeBatcher, Entry, Listing, LocalDateTime, NameFilter,
    PendingChanges, ScrollPosition, Selection, SelectionAction, SortColumn, SortOrder, Update, ViewOptions, Viewport,
};
use crate::navigation::{Backspace, Navigation};

fn entry(name: &str, bits: u32, size: u64, seconds: u64) -> Entry {
    Entry {
        name: name.into(),
        size,
        modified: Some(UNIX_EPOCH + Duration::from_secs(seconds)),
        attributes: Attributes::from_windows_bits(bits),
    }
}

fn file(name: &str) -> Entry {
    entry(name, 0, 0, 0)
}

#[test]
fn box_metadata_replaces_index_rows_and_updates_the_date_order() {
    let mut list = Listing::default();
    let mut rows = Vec::new();
    let options = ViewOptions { sort: SortOrder::ModifiedDescending, show_hidden: false };
    let filter = NameFilter::new("", None);
    let from_index = |name: &str| Entry { modified: None, ..file(name) };
    list.extend_view(&mut rows, vec![from_index("a.txt"), from_index("b.txt")], options, &filter);
    list.extend_view(&mut rows, vec![entry("b.txt", 0x1000, 8192, 10)], options, &filter);

    assert_eq!(names(&rows.iter().map(super::Row::entry).collect::<Vec<_>>()), ["b.txt", "a.txt"]);
    assert_eq!(rows[0].entry().size, 8192);
    assert!(rows[0].entry().attributes.online_only);
    assert_eq!(rows[1].entry().modified, None);

    list.extend_view(&mut rows, vec![entry("a.txt", 0x2, 4096, 20)], options, &filter);
    assert_eq!(names(&rows.iter().map(super::Row::entry).collect::<Vec<_>>()), ["b.txt"]);
}

fn names<'a>(rows: &[&'a Entry]) -> Vec<&'a str> {
    rows.iter().map(|row| row.name.to_str().unwrap()).collect()
}

fn selected_names<'a>(rows: &[&'a Entry], selection: &Selection) -> Vec<&'a str> {
    rows.iter()
        .filter(|row| selection.contains(&row.name))
        .map(|row| row.name.to_str().unwrap())
        .collect()
}

#[test]
fn switches_sort_order_and_keeps_directories_first() {
    let mut list = Listing::default();
    list.extend([
        entry("report10", 0, 0, 2),
        entry("Memo", 0, 0, 3),
        entry("report2", 0, 0, 1),
        entry("zz_folder", 0x10, 0, 4),
        entry("aa_folder", 0x10, 0, 5),
    ]);
    let filter = NameFilter::new("", None);
    let mut options = ViewOptions::default();
    let order = |options| names(&list.rows(options, &filter));

    assert_eq!(order(options), ["aa_folder", "zz_folder", "Memo", "report2", "report10"]);
    options.sort = options.sort.select_column(SortColumn::Name);
    assert_eq!(order(options), ["zz_folder", "aa_folder", "report10", "report2", "Memo"]);
    options.sort = options.sort.switch_column();
    assert_eq!(order(options), ["aa_folder", "zz_folder", "Memo", "report10", "report2"]);
    options.sort = options.sort.select_column(SortColumn::Modified);
    assert_eq!(order(options), ["zz_folder", "aa_folder", "report2", "report10", "Memo"]);
    options.sort = options.sort.switch_column();
    assert_eq!(order(options), ["aa_folder", "zz_folder", "Memo", "report2", "report10"]);
    assert_eq!(options.sort.select_column(SortColumn::Modified), SortOrder::ModifiedDescending);
    assert_eq!(SortOrder::ModifiedAscending.select_column(SortColumn::Name), SortOrder::NameAscending);
}

#[test]
fn sorts_date_descending_with_directories_and_equal_file_times() {
    let mut list = Listing::default();
    list.extend([
        entry("b_folder", 0x10, 0, 99),
        entry("a_folder", 0x10, 0, 1),
        entry("report2.txt", 0, 0, 20),
        entry("report10.txt", 0, 0, 30),
        entry("memo.txt", 0, 0, 20),
    ]);
    let rows = list.rows(
        ViewOptions { sort: SortOrder::ModifiedDescending, show_hidden: false },
        &NameFilter::new("", None),
    );
    assert!(rows[0].attributes.directory && rows[1].attributes.directory);
    assert_eq!(
        names(&rows[2..]),
        ["report10.txt", "memo.txt", "report2.txt"],
    );
}

#[test]
fn compares_all_digit_runs_by_value_without_integer_overflow() {
    let mut list = Listing::default();
    list.extend([
        file("報告1000000000000000000000000000000000000000"),
        file("報告999999999999999999999999999999999999999"),
        file("報告10"),
        file("報告2_Z9"),
        file("報告002_z10"),
        file("報告2_a20"),
    ]);
    assert_eq!(
        names(&list.rows(ViewOptions::default(), &NameFilter::new("", None))),
        [
            "報告2_a20", "報告2_Z9", "報告002_z10", "報告10",
            "報告999999999999999999999999999999999999999",
            "報告1000000000000000000000000000000000000000",
        ],
    );
}

#[test]
fn formats_dates_across_the_year_boundary() {
    let january = LocalDateTime { year: 2026, month: 1, day: 2, hour: 3, minute: 4 };
    assert_eq!(january.format(2026), "1/02 03:04");
    assert_eq!(january.format(2027), "2026/01/02");
    let december = LocalDateTime { year: 2025, month: 12, day: 31, hour: 23, minute: 59 };
    assert_eq!(december.format(2026), "2025/12/31");
}

#[test]
fn formats_sizes_at_zero_and_unit_boundaries() {
    let kb = 1024;
    let mb = kb * kb;
    let gb = mb * kb;
    for (bytes, expected) in [
        (0, "0 KB"), (1, "1 KB"), (kb - 1, "1 KB"), (kb, "1 KB"),
        (kb + kb / 2, "2 KB"), (86 * kb, "86 KB"), (mb - 1, "1024 KB"),
        (mb, "1.0 MB"), (2 * mb + 400 * kb, "2.4 MB"),
        (gb - 1, "1024.0 MB"), (gb, "1.0 GB"), (gb + 100 * mb, "1.1 GB"),
        (u64::MAX, "16.0 EB"),
    ] {
        assert_eq!(entry("file", 0, bytes, 0).size_text(), expected, "{bytes}");
    }
    assert_eq!(entry("folder", 0x10, gb, 0).size_text(), "");
}

#[test]
fn hides_or_dims_hidden_and_system_entries_and_marks_online_only_files() {
    let mut list = Listing::default();
    list.extend([
        file("normal.txt"),
        entry("hidden", 0x12, 0, 0),
        entry("system.ini", 0x4, 0, 0),
        entry("offline", 0x1000, 0, 0),
        entry("recall-open", 0x40000, 0, 0),
        entry("recall-data", 0x400000, 0, 0),
    ]);
    let filter = NameFilter::new("", None);
    let mut options = ViewOptions::default();
    assert_eq!(
        names(&list.rows(options, &filter)),
        ["normal.txt", "offline", "recall-data", "recall-open"],
    );
    options.show_hidden = true;
    let rows = list.rows(options, &filter);
    let dimmed: Vec<_> = rows.iter().filter(|row| row.dimmed()).copied().collect();
    let online: Vec<_> = rows.iter().filter(|row| row.attributes.online_only).copied().collect();
    assert_eq!(rows.len(), 6);
    assert_eq!(names(&dimmed), ["hidden", "system.ini"]);
    assert_eq!(names(&online), ["offline", "recall-data", "recall-open"]);
}

#[test]
fn filters_by_literal_text_with_spaces_or_by_migemo() {
    let mut list = Listing::default();
    list.extend([
        file("見積_ALPHA社_v3.xlsx"),
        file("見積.txt"),
        file("みつ.txt"),
        file("Mitsu alpha.xlsx"),
        file("Mitsu_beta.xlsx"),
        file("mitsualpha.xlsx"),
    ]);
    let dict = Dict::parse(";; okuri-nasi entries.\nみつもり /見積/\n");
    let options = ViewOptions::default();
    let filtered = |query, dict| names(&list.rows(options, &NameFilter::new(query, dict)));

    assert_eq!(
        filtered("mItSu", Some(&dict)),
        [
            "Mitsu alpha.xlsx",
            "Mitsu_beta.xlsx",
            "mitsualpha.xlsx",
            "みつ.txt",
            "見積.txt",
            "見積_ALPHA社_v3.xlsx",
        ],
    );
    assert_eq!(filtered("mitsu", None), ["Mitsu alpha.xlsx", "Mitsu_beta.xlsx", "mitsualpha.xlsx"]);
    assert_eq!(filtered("MITSU ALPHA", None), ["Mitsu alpha.xlsx"]);
    assert_eq!(filtered(" ", None), ["Mitsu alpha.xlsx"]);
    assert_eq!(filtered("alpha社", None), ["見積_ALPHA社_v3.xlsx"]);
    assert!(filtered("report", Some(&dict)).is_empty());
}

#[test]
fn selects_single_rows_ranges_toggles_and_all_rows() {
    use SelectionAction::*;
    let mut list = Listing::default();
    list.extend(["a", "b", "c", "d", "e"].map(file));
    let rows = list.rows(ViewOptions::default(), &NameFilter::new("", None));
    let mut sel = Selection::default();

    sel.apply(&rows, Select(1));
    assert_eq!(selected_names(&rows, &sel), ["b"]);
    sel.apply(&rows, Down { extend: true });
    assert_eq!(selected_names(&rows, &sel), ["b", "c"]);
    sel.apply(&rows, ExtendTo(3));
    assert_eq!(selected_names(&rows, &sel), ["b", "c", "d"]);
    sel.apply(&rows, Up { extend: true });
    assert_eq!(selected_names(&rows, &sel), ["b", "c"]);
    sel.apply(&rows, Toggle(4));
    assert_eq!(selected_names(&rows, &sel), ["b", "c", "e"]);
    sel.apply(&rows, Toggle(2));
    assert_eq!(selected_names(&rows, &sel), ["b", "e"]);
    sel.apply(&rows, Home);
    assert_eq!(selected_names(&rows, &sel), ["a"]);
    sel.apply(&rows, Up { extend: false });
    assert_eq!(selected_names(&rows, &sel), ["a"]);
    sel.apply(&rows, Down { extend: false });
    assert_eq!(selected_names(&rows, &sel), ["b"]);
    sel.apply(&rows, End);
    assert_eq!(selected_names(&rows, &sel), ["e"]);
    sel.apply(&rows, Down { extend: false });
    assert_eq!(selected_names(&rows, &sel), ["e"]);
    sel.apply(&rows, All);
    assert_eq!(selected_names(&rows, &sel), ["a", "b", "c", "d", "e"]);
}

#[test]
fn preview_starts_with_the_first_still_selected_row() {
    use SelectionAction::*;
    let mut list = Listing::default();
    list.extend(["a", "b", "c"].map(file));
    let rows = list.rows(ViewOptions::default(), &NameFilter::new("", None));
    let mut sel = Selection::default();

    sel.apply(&rows, Select(2));
    sel.apply(&rows, ExtendTo(1));
    sel.apply(&rows, Toggle(0));
    assert_eq!(sel.first_selected(), Some(OsStr::new("c")));
    sel.apply(&rows, Toggle(2));
    assert_eq!(sel.first_selected(), Some(OsStr::new("b")));
    sel.retain(|name| name != "b");
    assert_eq!(sel.first_selected(), Some(OsStr::new("a")));
}

#[test]
fn keeps_selected_names_across_sorting_insertions_and_removals() {
    let mut list = Listing::default();
    list.extend(["a", "c", "d"].map(file));
    let filter = NameFilter::new("", None);
    let mut options = ViewOptions::default();
    let mut sel = Selection::default();

    let rows = list.rows(options, &filter);
    sel.select_name(&rows, OsStr::new("c"));
    sel.apply(&rows, SelectionAction::Toggle(2));
    options.sort = SortOrder::NameDescending;
    assert_eq!(selected_names(&list.rows(options, &filter), &sel), ["d", "c"]);
    list.apply(PendingChanges::Apply(vec![Change::Created(file("b")), Change::Removed("d".into())]));
    sel.retain(|name| list.contains(name));
    assert_eq!(selected_names(&list.rows(options, &filter), &sel), ["c"]);
    assert!(!sel.contains(OsStr::new("d")));
    assert_eq!(sel.focused(), None);
}

#[test]
fn clears_the_filter_on_open_and_tracks_back_forward_and_up() {
    let mut nav = Navigation::new(r"C:\Downloads");
    assert!(!nav.back());
    nav.set_filter("sank");
    assert!(nav.open(r"C:\Downloads\参考"));
    assert_eq!(nav.filter(), "");
    assert_eq!(nav.backspace(), Backspace::WentUp { select: "参考".into() });
    assert_eq!(nav.current(), r"C:\Downloads");
    assert!(nav.back());
    assert_eq!(nav.current(), r"C:\Downloads\参考");
    assert!(nav.forward());
    assert_eq!(nav.current(), r"C:\Downloads");
    assert!(nav.back());
    assert!(nav.open(r"C:\Other"));
    assert!(!nav.forward());
    assert_eq!(nav.up().as_deref(), Some("Other"));
    assert_eq!(nav.current(), r"C:\");
    assert_eq!(nav.backspace(), Backspace::Unchanged);
    assert!(nav.back());
    assert_eq!(nav.current(), r"C:\Other");
}

#[test]
fn backspace_erases_filter_text_and_up_stops_at_the_share_root() {
    for (child, root) in [
        (r"\\server\share\folder\", r"\\server\share"),
        ("//server/share/folder", r"\\server\share"),
        (r"\\?\UNC\server\share\folder", r"\\?\UNC\server\share"),
        (r"\\?\C:\folder", r"\\?\C:\"),
    ] {
        let mut nav = Navigation::new(child);
        nav.set_filter("資😀");
        assert_eq!(nav.backspace(), Backspace::FilterChanged);
        assert_eq!(nav.filter(), "資");
        assert_eq!(nav.backspace(), Backspace::FilterChanged);
        assert_eq!(nav.backspace(), Backspace::WentUp { select: "folder".into() });
        assert_eq!(nav.current(), root);
        assert_eq!(nav.up(), None);
    }
    assert_eq!(Navigation::new(r"\\server").up(), None);
    assert_eq!(Navigation::new(r"C:relative").up(), None);
}

#[test]
fn combines_events_for_150_ms_from_the_first_notice() {
    let now = Instant::now();
    let at = |ms| now + Duration::from_millis(ms);
    let mut batcher = ChangeBatcher::default();
    let mut list = Listing::default();
    assert!(batcher.push(now, Change::Created(file("a"))).is_none());
    assert!(batcher.push(at(149), Change::Created(file("b"))).is_none());
    assert!(batcher.take_ready(at(149)).is_none());
    let first = batcher.push(at(150), Change::Created(file("c"))).unwrap();
    assert_eq!(list.apply(first), Update::Applied(AppliedChanges {
        added: vec!["a".into(), "b".into()],
        removed: 0,
        modified: 0,
    }));
    assert!(batcher.take_ready(at(299)).is_none());
    assert_eq!(list.apply(batcher.take_ready(at(300)).unwrap()), Update::Applied(AppliedChanges {
        added: vec!["c".into()], removed: 0, modified: 0,
    }));
    assert!(batcher.take_ready(at(301)).is_none());
}

#[test]
fn event_arriving_at_deadline_keeps_the_expired_batch() {
    let now = Instant::now();
    let at = |ms| now + Duration::from_millis(ms);
    let mut batcher = ChangeBatcher::default();
    let mut list = Listing::default();
    batcher.push(now, Change::Created(file("before")));
    assert!(batcher.take_ready(at(149)).is_none());

    let expired = batcher.push(at(150), Change::Created(file("at-deadline"))).unwrap();
    assert_eq!(list.apply(expired), Update::Applied(AppliedChanges {
        added: vec!["before".into()], removed: 0, modified: 0,
    }));
    assert_eq!(list.len(), 1);
    assert!(list.contains(OsStr::new("before")));
    assert!(!list.contains(OsStr::new("at-deadline")));
}

#[test]
fn rereads_only_when_a_batch_exceeds_256_events() {
    for count in [255, 256, 257] {
        let now = Instant::now();
        let mut batcher = ChangeBatcher::default();
        let mut list = Listing::default();
        list.extend([file("existing")]);
        for i in 0..count {
            assert!(batcher.push(now, Change::Created(file(&format!("new{i}")))).is_none());
        }
        let update = list.apply(batcher.take_ready(now + Duration::from_millis(150)).unwrap());
        if count <= 256 {
            let Update::Applied(changes) = update else { panic!("256件は反映する") };
            assert_eq!(changes.added.len(), count);
            assert_eq!(list.len(), count + 1);
        } else {
            assert_eq!(update, Update::Reread);
            assert_eq!(list.len(), 1);
        }
        assert!(list.contains(OsStr::new("existing")));
    }
}

#[test]
fn separate_batches_of_300_events_do_not_reread() {
    let now = Instant::now();
    let at = |ms| now + Duration::from_millis(ms);
    let mut batcher = ChangeBatcher::default();
    let mut list = Listing::default();

    for i in 0..200 {
        assert!(batcher.push(now, Change::Created(file(&format!("first{i}")))).is_none());
    }
    assert!(matches!(list.apply(batcher.take_ready(at(150)).unwrap()), Update::Applied(_)));
    for i in 0..100 {
        assert!(batcher.push(at(150), Change::Created(file(&format!("second{i}")))).is_none());
    }
    assert!(matches!(list.apply(batcher.take_ready(at(300)).unwrap()), Update::Applied(_)));
    assert_eq!(list.len(), 300);
}

#[test]
fn applies_renames_and_metadata_changes_without_redrawing_for_unchanged_entries() {
    let mut list = Listing::default();
    list.extend([file("a"), file("old"), file("attributes"), file("size"), file("time")]);
    let unchanged = list.apply(PendingChanges::Apply(vec![
        Change::Modified(entry("a", 0x80000, 0, 0)), // PINNEDは一覧で使う属性を変えない.
        Change::Created(file("temporary")),
        Change::Removed("temporary".into()),
        Change::Removed("missing".into()),
    ]));
    let Update::Applied(changes) = unchanged else { panic!("読み直しは不要") };
    assert!(changes.is_empty());

    let changed = list.apply(PendingChanges::Apply(vec![
        Change::Renamed { from: "old".into(), to: file("new") },
        Change::Modified(entry("attributes", 0x1000, 0, 0)),
        Change::Modified(entry("size", 0, 16, 0)),
        Change::Modified(entry("time", 0, 0, 2)),
    ]));
    assert_eq!(changed, Update::Applied(AppliedChanges {
        added: vec![OsString::from("new")], removed: 1, modified: 3,
    }));
    let rows = list.rows(ViewOptions::default(), &NameFilter::new("", None));
    assert_eq!(names(&rows), ["a", "attributes", "new", "size", "time"]);
    assert!(rows[1].attributes.online_only);
    assert_eq!(rows[3].size, 16);
    assert_eq!(rows[4].modified, Some(UNIX_EPOCH + Duration::from_secs(2)));
}

#[test]
fn selected_rows_stay_at_the_same_height_when_40_rows_appear_above() {
    let mut list = Listing::default();
    list.extend((0..20).map(|i| file(&format!("b{i}"))));
    let options = ViewOptions::default();
    let filter = NameFilter::new("", None);
    let rows = list.rows(options, &filter);
    let mut sel = Selection::default();
    sel.apply(&rows, SelectionAction::Select(4));
    // フォーカスはb12に移るが, 表示位置は先頭の選択行b4を基準にする.
    sel.apply(&rows, SelectionAction::Toggle(12));
    let viewport = Viewport::capture(&rows, &sel, 3);

    let added_above = (0..40).map(|i| Change::Created(file(&format!("a{i}"))));
    let added_between = Change::Created(file("b10-extra"));
    list.apply(PendingChanges::Apply(
        added_above.chain([added_between]).collect(),
    ));
    let rows = list.rows(options, &filter);
    let top = viewport.restore(&rows, 8);
    assert_eq!(top, 43);
    assert_eq!(rows[top + 1].name, "b4");
    assert_eq!(selected_names(&rows, &sel), ["b4", "b12"]);
}

#[test]
fn viewport_keeps_top_without_selection_and_clamps_after_removals() {
    let mut list = Listing::default();
    list.extend((0..12).map(|i| file(&format!("b{i}"))));
    let options = ViewOptions::default();
    let filter = NameFilter::new("", None);
    let rows = list.rows(options, &filter);
    let mut sel = Selection::default();
    let unselected = Viewport::capture(&rows, &sel, 3);
    sel.select_name(&rows, OsStr::new("b5"));
    let selected = Viewport::capture(&rows, &sel, 1);

    list.apply(PendingChanges::Apply((0..4).map(|i| Change::Removed(format!("b{i}").into())).collect()));
    let rows = list.rows(options, &filter);
    assert_eq!(unselected.restore(&rows, 4), 3);
    assert_eq!(unselected.restore(&rows, 7), 1);
    assert_eq!(unselected.restore(&rows, 9), 0);
    assert_eq!(selected.restore(&rows, 4), 0);
}


#[test]
fn merges_new_batches_into_the_visible_order() {
    let mut list = Listing::default();
    let mut rows = Vec::new();
    let options = ViewOptions::default();
    let filter = NameFilter::new("", None);
    list.extend_view(&mut rows, vec![file("report10"), file("report2")], options, &filter);
    list.extend_view(&mut rows, vec![
        file("report12"),
        file("report4"),
        entry("folder", 0x10, 0, 0),
        entry("hidden.txt", 0x2, 0, 0),
    ], options, &filter);
    let displayed: Vec<_> = rows.iter().map(|row| row.entry().name.to_str().unwrap()).collect();
    assert_eq!(displayed, ["folder", "report2", "report4", "report10", "report12"]);
    assert!(list.contains(OsStr::new("hidden.txt")));
}

#[test]
fn keeps_the_active_row_in_view_and_stops_scrolling_at_the_end() {
    let mut scroll = ScrollPosition::default();
    scroll.reveal(99, 100, 12);
    assert_eq!(scroll.top(), 88);
    scroll.by(12, 100, 12);
    assert_eq!(scroll.top(), 88);
    scroll.reveal(30, 100, 12);
    assert_eq!(scroll.top(), 30);
    scroll.by(-120, 100, 12);
    assert_eq!(scroll.top(), 0);
}
