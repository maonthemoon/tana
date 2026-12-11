use super::*;
use std::ffi::{OsStr, OsString};
use std::time::Duration;

#[test]
fn keep_both_inserts_the_first_free_number_before_the_last_extension() {
    for (name, directory, occupied, expected) in [
        ("報告.pptx", false, &["報告.pptx"][..], "報告 (2).pptx"),
        ("report.txt", false, &["REPORT (2).TXT"][..], "report (3).txt"),
        ("README", false, &[][..], "README (2)"),
        (".gitignore", false, &[".GITIGNORE (2)"][..], ".gitignore (3)"),
        ("a.tar.gz", false, &[][..], "a.tar (2).gz"),
        ("v1.0", true, &["V1.0 (2)"][..], "v1.0 (3)"),
    ] {
        assert_eq!(keep_both_name(OsStr::new(name), directory, occupied), expected);
    }
}

#[test]
fn default_folder_names_are_numbered_only_when_occupied() {
    assert_eq!(new_folder_name(["New folder (2)"]), "New folder");
    assert_eq!(new_folder_name(["NEW FOLDER"]), "New folder (2)");
    assert_eq!(new_folder_name(["NEW FOLDER", "new folder (2)"]), "New folder (3)");
}

#[test]
fn name_validation_trims_input_and_reports_the_reason() {
    assert_eq!(validate_name("  報告.pptx \t"), Ok("報告.pptx"));
    assert_eq!(validate_name(".gitignore"), Ok(".gitignore"));
    assert_eq!(validate_name("COM0"), Ok("COM0"));
    assert_eq!(validate_name("LPT10.txt"), Ok("LPT10.txt"));
    assert_eq!(validate_name(" \t "), Err("Type a name".into()));
    assert_eq!(validate_name("memo. "), Err("A name can't end with a dot or a space".into()));
    for character in ['\\', '/', ':', '*', '?', '"', '<', '>', '|', '\0'] {
        assert_eq!(
            validate_name(&format!("a{character}b")),
            Err(r#"A name can't contain \ / : * ? " < > |"#.into()),
        );
    }
    for name in ["CON", "PrN.txt", "aUX.tar.gz", "nul", "Com1.txt", "COM9", "lpt1", "LPT9.log"] {
        assert_eq!(validate_name(name), Err(format!("{name} is reserved by Windows")));
    }
    for name in ["COM¹.txt", "LPT²"] {
        assert_eq!(validate_name(name), Err(format!("{name} is reserved by Windows")));
    }
}

#[test]
fn case_comparison_keeps_names_distinct_when_uppercasing_expands_a_character() {
    assert_ne!(case_key(OsStr::new("İ.txt")), case_key(OsStr::new("i\u{0307}.txt")));
    assert_eq!(case_key(OsStr::new("Memo.TXT")), case_key(OsStr::new("memo.txt")));
}

#[test]
fn rename_selects_the_stem_in_utf16_units_and_the_whole_folder_name() {
    assert_eq!(rename_selection("報告.pptx", false), 0..2);
    assert_eq!(rename_selection("📁a.tar.gz", false), 0..7);
    assert_eq!(rename_selection("v1.0", true), 0..4);
    assert_eq!(rename_selection("README", false), 0..6);
    assert_eq!(rename_selection(".gitignore", false), 0..10);
}

#[test]
fn rename_commits_on_enter_or_click_and_escape_discards_the_input() {
    let key = |key, modified, composing| RenameTrigger::Key { key, modified, composing };
    let original = OsStr::new("memo.txt");
    let typed = OsStr::new("notes.txt");
    for trigger in [key(0x0D, false, false), RenameTrigger::OutsideClick] {
        let commit = RenameInput::from_trigger(trigger).unwrap();
        assert_eq!(commit.new_name(original, typed), Ok(Some(typed.to_owned())));
        assert_eq!(commit.new_name(original, original), Ok(None));
        assert!(commit.new_name(original, OsStr::new("a:b.txt")).is_err());
    }
    let escape = RenameInput::from_trigger(key(0x1B, false, false)).unwrap();
    assert_eq!(escape.new_name(original, typed), Ok(None));
    assert_eq!(escape.new_name(original, OsStr::new("a:b.txt")), Ok(None));
    for trigger in [key(0x5A, true, false), key(0x0D, false, true), key(0x1B, false, true)] {
        assert!(RenameInput::from_trigger(trigger).is_none());
    }
}

#[test]
fn recycle_selects_the_next_surviving_row_or_falls_back_to_the_previous_one() {
    let rows = ["a.txt", "b.txt", "c.txt", "d.txt"].map(OsString::from);
    let select = |removed: &[&str]| {
        let removed = removed.iter().map(OsStr::new).collect();
        recycle_selection(&rows, &removed)
    };
    assert_eq!(select(&["b.txt", "c.txt"]), Some(OsStr::new("d.txt")));
    assert_eq!(select(&["c.txt", "d.txt"]), Some(OsStr::new("b.txt")));
    assert_eq!(select(&["a.txt", "b.txt", "c.txt", "d.txt"]), None);
}

fn pair(source: &str, destination: &str) -> PathPair {
    PathPair { source: source.into(), destination: destination.into() }
}

fn file(name: &str) -> TreeEntry {
    TreeEntry { name: name.into(), kind: TreeKind::File }
}

fn folder(name: &str, children: Vec<TreeEntry>) -> TreeEntry {
    TreeEntry { name: name.into(), kind: TreeKind::Folder(children) }
}

fn source(path: &str, kind: TreeKind) -> Source {
    Source { path: path.into(), kind }
}

fn prepare_conflicts() -> TransferPlan {
    TransferPlan::prepare(
        Operation::Copy,
        vec![
            source(r"C:\src\Report.txt", TreeKind::File),
            source(r"C:\src\docs", TreeKind::Folder(vec![
                folder("sub", vec![file("memo.txt"), file("new.txt")]),
            ])),
            source(r"C:\src\notes.txt", TreeKind::File),
            source(r"C:\src\old.zip", TreeKind::Folder(vec![])),
        ],
        OsStr::new(r"D:\dst"),
        vec![
            file("REPORT.TXT"),
            file("report (2).txt"),
            folder("Docs", vec![folder("sub", vec![file("MEMO.TXT")])]),
            folder("notes.txt", vec![]),
            file("old.zip"),
        ],
    ).unwrap()
}

#[test]
fn preflight_finds_file_conflicts_inside_merged_folders_and_resolves_them_together() {
    let prepared = prepare_conflicts();
    assert_eq!(prepared.conflicts(), [
        Conflict {
            paths: pair(r"C:\src\Report.txt", r"D:\dst\REPORT.TXT"),
            keep_both_name: "Report (3).txt".into(),
        },
        Conflict {
            paths: pair(r"C:\src\docs\sub\memo.txt", r"D:\dst\Docs\sub\MEMO.TXT"),
            keep_both_name: "memo (2).txt".into(),
        },
    ]);
    assert_eq!(prepared.resolve(ConflictAnswer::Cancel), None);

    for (answer, report_path, memo_path, action) in [
        (ConflictAnswer::ReplaceAll, r"D:\dst\REPORT.TXT", r"D:\dst\Docs\sub\MEMO.TXT", TransferAction::Replace),
        (ConflictAnswer::KeepBoth, r"D:\dst\Report (3).txt", r"D:\dst\Docs\sub\memo (2).txt", TransferAction::Write),
        (ConflictAnswer::SkipThese, r"D:\dst\REPORT.TXT", r"D:\dst\Docs\sub\MEMO.TXT", TransferAction::Skip),
    ] {
        let plan = prepare_conflicts().resolve(answer).unwrap();
        assert_eq!(plan, [
            PlannedItem { paths: pair(r"C:\src\Report.txt", report_path), action: action.clone() },
            PlannedItem {
                paths: pair(r"C:\src\docs", r"D:\dst\Docs"),
                action: TransferAction::Merge(vec![PlannedItem {
                    paths: pair(r"C:\src\docs\sub", r"D:\dst\Docs\sub"),
                    action: TransferAction::Merge(vec![
                        PlannedItem { paths: pair(r"C:\src\docs\sub\memo.txt", memo_path), action },
                        PlannedItem { paths: pair(r"C:\src\docs\sub\new.txt", r"D:\dst\Docs\sub\new.txt"), action: TransferAction::Write },
                    ]),
                }]),
            },
            PlannedItem { paths: pair(r"C:\src\notes.txt", r"D:\dst\notes (2).txt"), action: TransferAction::Write },
            PlannedItem { paths: pair(r"C:\src\old.zip", r"D:\dst\old.zip (2)"), action: TransferAction::Write },
        ]);
    }
}

#[test]
fn planned_names_do_not_overwrite_another_incoming_item() {
    let plan = TransferPlan::prepare(
        Operation::Copy,
        vec![
            source(r"C:\src\a.txt", TreeKind::File),
            source(r"C:\src\a (2).txt", TreeKind::File),
            source(r"D:\src\A.txt", TreeKind::File),
        ],
        OsStr::new(r"E:\dst"),
        vec![file("a.txt")],
    ).unwrap().resolve(ConflictAnswer::KeepBoth).unwrap();
    assert_eq!(
        plan.iter().map(|item| item.paths.destination.to_str().unwrap()).collect::<Vec<_>>(),
        [r"E:\dst\a (3).txt", r"E:\dst\a (2).txt", r"E:\dst\A (4).txt"],
    );
}

#[test]
fn copying_here_keeps_both_and_moving_here_changes_nothing() {
    for (operation, target, action) in [
        (Operation::Copy, r"C:\SRC\report (3).txt", TransferAction::Write),
        (Operation::Move, r"C:\SRC\report.txt", TransferAction::Unchanged),
    ] {
        let plan = TransferPlan::prepare(
            operation,
            vec![source(r"\\?\c:\src\report.txt", TreeKind::File)],
            OsStr::new(r"C:\SRC"),
            vec![file("report.txt"), file("report (2).txt")],
        ).unwrap();
        assert!(plan.conflicts().is_empty());
        assert_eq!(plan.resolve(ConflictAnswer::ReplaceAll).unwrap(), [
            PlannedItem { paths: pair(r"\\?\c:\src\report.txt", target), action },
        ]);
    }

    let plan = TransferPlan::prepare(
        Operation::Copy,
        vec![source(r"C:\src\a.b", TreeKind::Folder(vec![]))],
        OsStr::new(r"C:\src"),
        vec![folder("a.b", vec![])],
    ).unwrap();
    assert!(plan.conflicts().is_empty());
    assert_eq!(
        plan.resolve(ConflictAnswer::ReplaceAll).unwrap()[0].paths.destination,
        r"C:\src\a.b (2)",
    );
}

#[test]
fn rejects_a_folder_as_its_own_destination_or_ancestor_of_the_destination() {
    for (operation, message) in [
        (Operation::Copy, "Can't copy a folder into itself"),
        (Operation::Move, "Can't move a folder into itself"),
    ] {
        for destination in [r"c:\BOOK", r"C:\book\chapters", r"\\?\C:\book\spare\..\chapters"] {
            let error = TransferPlan::prepare(
                operation,
                vec![source(r"C:\book", TreeKind::Folder(vec![]))],
                OsStr::new(destination),
                vec![],
            ).unwrap_err();
            assert_eq!(error.message(), message);
        }
    }
    let plan = TransferPlan::prepare(
        Operation::Move,
        vec![source(r"C:\book", TreeKind::Folder(vec![]))],
        OsStr::new(r"C:\books"),
        vec![],
    ).unwrap();
    assert_eq!(
        plan.resolve(ConflictAnswer::KeepBoth).unwrap()[0].paths.destination,
        r"C:\books\book",
    );
}

#[test]
fn drop_compares_drive_letters_and_unc_shares_with_modifier_overrides() {
    for (source, target, ctrl, shift, expected) in [
        (r"C:\x.txt", r"c:\folder", false, false, Some(Operation::Move)),
        (r"C:\x.txt", r"D:\folder", false, false, Some(Operation::Copy)),
        (r"\\server\share\x.txt", r"\\SERVER\SHARE\folder", false, false, Some(Operation::Move)),
        (r"\\server\share\x.txt", r"\\?\UNC\SERVER\SHARE\folder", false, false, Some(Operation::Move)),
        (r"\\server\share\x.txt", r"\\server\other\folder", false, false, Some(Operation::Copy)),
        (r"\\server\share\x.txt", r"\\elsewhere\share\folder", false, false, Some(Operation::Copy)),
        (r"C:\x.txt", r"C:\folder", true, false, Some(Operation::Copy)),
        (r"C:\x.txt", r"D:\folder", false, true, Some(Operation::Move)),
        (r"C:\x.txt", r"C:\folder", true, true, None),
    ] {
        assert_eq!(drop_operation(&[source], OsStr::new(target), ctrl, shift), expected);
    }
    assert_eq!(
        drop_operation(&[r"C:\a.txt", r"D:\b.txt"], OsStr::new(r"C:\folder"), false, false),
        Some(Operation::Copy),
    );
}

#[test]
fn drop_destination_depends_on_the_row_under_the_pointer() {
    use crate::listing::{Attributes, Entry};
    use std::path::Path;

    let current = Path::new("ddst");
    let rows = [
        Entry { name: "inner".into(), modified: None, size: 0,
            attributes: Attributes { directory: true, ..Attributes::default() } },
        Entry { name: "x.txt".into(), modified: None, size: 1, attributes: Attributes::default() },
    ];
    assert_eq!(drop_destination(current, Some(0), &rows), Some(current.join("inner")));
    assert_eq!(drop_destination(current, Some(1), &rows), Some(current.to_path_buf()));
    assert_eq!(drop_destination(current, Some(5), &rows), Some(current.to_path_buf()));
    assert_eq!(drop_destination(current, Some(0), &[] as &[Entry]), Some(current.to_path_buf()));
    assert_eq!(drop_destination(current, None, &rows), None);
}

#[test]
fn running_progress_formats_sizes_and_only_estimates_after_one_second() {
    let mut progress = TransferProgress {
        files_done: 2,
        files_total: 5,
        bytes_done: 48 * 1024 * 1024,
        bytes_total: 126 * 1024 * 1024,
        elapsed: Duration::from_millis(999),
    };
    let target = OsStr::new(r"C:\dst\報告_12月");
    assert_eq!(
        progress.text(Operation::Copy, target),
        ("Copying to 報告_12月".into(), "3 of 5 · 48.0 MB of 126.0 MB".into()),
    );
    progress.elapsed = Duration::from_secs(12);
    assert_eq!(
        progress.text(Operation::Move, target),
        ("Moving to 報告_12月".into(), "3 of 5 · 48.0 MB of 126.0 MB · about 20 s left".into()),
    );
    progress.elapsed = Duration::from_secs(80);
    assert_eq!(
        progress.text(Operation::Copy, target).1,
        "3 of 5 · 48.0 MB of 126.0 MB · about 3 min left",
    );
    progress.bytes_done = 0;
    assert_eq!(progress.text(Operation::Copy, target).1, "3 of 5 · 0 KB of 126.0 MB");
}

#[test]
fn completed_and_canceled_transfers_format_the_notification_and_status() {
    let target = OsStr::new(r"D:\dst");
    let one = TransferResult { done: 1, total: 1, ..TransferResult::default() };
    assert_eq!(one.notification_text(Operation::Copy, target), ("Copied to dst".into(), "1 item".into()));
    assert_eq!(one.status_text(Operation::Move, target), "Moved 1 item to dst");

    let batch = TransferResult {
        done: 5, total: 8, replaced: 2, skipped: 1, failed: 2,
        first_failure: Some("Access denied".into()), canceled: false,
    };
    assert_eq!(batch.notification_text(Operation::Move, target), (
        "Moved to dst".into(), "5 items (2 replaced) (1 skipped) · 2 failed".into(),
    ));
    assert_eq!(batch.status_text(Operation::Copy, target), "Copied 5 items to dst (2 replaced) (1 skipped) · 2 failed: Access denied");

    let canceled = TransferResult { canceled: true, ..batch };
    assert_eq!(canceled.notification_text(Operation::Move, target), ("Canceled".into(), "Moved 5 of 8 items".into()));
    assert_eq!(canceled.status_text(Operation::Copy, target), "Canceled · copied 5 of 8 items");
    assert_eq!(canceled.status_text(Operation::Move, target), "Canceled · moved 5 of 8 items");
}

#[test]
fn undo_pops_in_reverse_order_and_discards_replaced_operations() {
    let mut stack = UndoStack::default();
    let restore = UndoRecord {
        operation_id: 1,
        action: UndoAction::Recycle(vec![pair(r"C:\src\a.txt", r"C:\$Recycle.Bin\b")]),
    };
    let rename = UndoRecord {
        operation_id: 3,
        action: UndoAction::Rename(pair(r"C:\src\a.txt", r"C:\src\b.txt")),
    };
    stack.push(restore.clone(), false);
    stack.push(UndoRecord {
        operation_id: 2,
        action: UndoAction::Copy { destination: r"D:\dst".into(), created: vec![r"D:\dst\a.txt".into()] },
    }, true);
    stack.push(rename.clone(), false);

    assert_eq!(stack.pop(), Ok(rename));
    assert_eq!(stack.pop().unwrap_err().message(), "Undo is not available: files were replaced");
    assert_eq!(stack.pop(), Ok(restore));
    assert_eq!(stack.pop().unwrap_err().message(), "Nothing to undo");
}

#[test]
fn undo_completion_identifies_the_operation_and_reports_skipped_items() {
    let copy = UndoAction::Copy {
        destination: r"D:\dst".into(),
        created: vec![r"D:\dst\a.txt".into(), r"D:\dst\b.txt".into(), r"D:\dst\c.txt".into()],
    };
    assert_eq!(copy.completion_text(1), "Undid: copy to dst (2 items to the Recycle Bin) (1 skipped)");
    let move_one = UndoAction::Move { entries: vec![pair(r"C:\src\a.txt", r"D:\dst\a.txt")], removed_folders: vec![] };
    assert_eq!(move_one.completion_text(0), "Undid: moved a.txt back to src");
    let move_many = UndoAction::Move {
        entries: vec![pair(r"C:\src\a.txt", r"D:\dst\a.txt"), pair(r"C:\src\b.txt", r"D:\dst\b.txt")],
        removed_folders: vec![],
    };
    assert_eq!(move_many.completion_text(0), "Undid: moved 2 items back to src");
    let rename = UndoAction::Rename(pair(r"C:\src\a.txt", r"C:\src\b.txt"));
    assert_eq!(rename.completion_text(0), "Undid: renamed b.txt back to a.txt");
    let recycle = UndoAction::Recycle(vec![pair(r"C:\src\a.txt", r"C:\$Recycle.Bin\b")]);
    assert_eq!(recycle.completion_text(0), "Undid: restored a.txt from the Recycle Bin");
}

#[test]
fn undo_completion_says_nothing_was_undone_when_every_item_was_skipped() {
    let move_one = UndoAction::Move { entries: vec![pair(r"C:\src\a.txt", r"D:\dst\a.txt")], removed_folders: vec![] };
    assert_eq!(move_one.completion_text(1), "Nothing was undone: 1 skipped");
    let copy = UndoAction::Copy { destination: r"D:\dst".into(), created: vec![r"D:\dst\a.txt".into(), r"D:\dst\b.txt".into()] };
    assert_eq!(copy.completion_text(2), "Nothing was undone: 2 skipped");
    assert_eq!(copy.completion_text(1), "Undid: copy to dst (1 items to the Recycle Bin) (1 skipped)");
    let rename = UndoAction::Rename(pair(r"C:\src\a.txt", r"C:\src\b.txt"));
    assert_eq!(rename.completion_text(1), "Nothing was undone: 1 skipped");
}

#[test]
fn clipboard_path_text_keeps_spaces_and_uses_crlf_without_quotes() {
    let first = r"C:\My Files\a.txt";
    let second = r"\\server\share\報告.pptx";
    assert_eq!(copy_paths(&[first]), Some((first.into(), "Copied path".into())));
    assert_eq!(copy_paths(&[first, second]), Some((
        OsString::from(format!("{first}\r\n{second}")), "Copied 2 paths".into(),
    )));
    assert_eq!(copy_paths(&[] as &[&str]), None);
}

#[test]
fn file_clipboard_shortcuts_only_run_when_the_list_has_focus() {
    use ClipboardCommand::*;

    for (key, shift, command) in [(0x43, false, Copy), (0x58, false, Cut),
        (0x56, false, Paste), (0x43, true, CopyPaths)]
    {
        assert_eq!(ClipboardCommand::from_key(true, key, true, shift, false), Some(command));
        assert_eq!(ClipboardCommand::from_key(false, key, true, shift, false), None);
        assert_eq!(ClipboardCommand::from_key(true, key, false, shift, false), None);
        assert_eq!(ClipboardCommand::from_key(true, key, true, shift, true), None);
    }
    assert_eq!(ClipboardCommand::from_key(true, 0x58, true, true, false), None);
    assert_eq!(ClipboardCommand::from_key(true, 0x56, true, true, false), None);
}

#[test]
fn clipboard_status_uses_singular_for_one_copied_item() {
    assert_eq!(Operation::Copy.clipboard_status(1), "1 item copied");
    assert_eq!(Operation::Copy.clipboard_status(3), "3 items copied");
    assert_eq!(Operation::Move.clipboard_status(1), "1 items cut");
    assert_eq!(Operation::Move.clipboard_status(2), "2 items cut");
}

#[test]
fn conflict_text_uses_destination_name_and_planned_copy_name() {
    let (title, body, hint) = conflict_text(1, 3, OsStr::new(r"C:\work\dst"), OsStr::new("a (3).txt"));
    assert_eq!(title, "1 file already exists");
    assert_eq!(body, "1 of 3 files already exist in dst.");
    assert_eq!(hint, "Keep both names the copy like a (3).txt.");
    assert_eq!(conflict_text(2, 3, OsStr::new(r"C:\work\dst"), OsStr::new("a (2).txt")).0,
        "2 files already exist");
}

#[test]
fn conflict_date_shows_year_only_for_other_years() {
    use crate::listing::LocalDateTime;
    let date = LocalDateTime { year: 2026, month: 12, day: 8, hour: 9, minute: 40 };
    assert_eq!(conflict_date(Some(date), 2026), "12/08");
    assert_eq!(conflict_date(Some(date), 2027), "2026/12/08");
    assert_eq!(conflict_date(None, 2026), "—");
}

#[test]
fn undo_records_only_transfers_that_changed_files_or_folders() {
    let mut undo = UndoStack::default();
    let source = r"C:\src\sub";
    let destination = r"D:\dst";
    undo.record_transfer(1, Operation::Move, destination.into(), TransferChanges {
        removed_folders: vec![source.into()],
        ..TransferChanges::default()
    }, false);
    undo.record_transfer(2, Operation::Copy, destination.into(), TransferChanges::default(), true);
    undo.record_transfer(3, Operation::Copy, destination.into(), TransferChanges::default(), false);

    assert_eq!(undo.pop(), Err(UndoUnavailable::Replaced));
    let merged = undo.pop().unwrap();
    assert_eq!(merged.action.completion_text(0), "Undid: moved sub back to src");
    assert_eq!(merged.action, UndoAction::Move { entries: vec![], removed_folders: vec![source.into()] });
    assert_eq!(undo.pop(), Err(UndoUnavailable::Empty));
}
