use git_compose_domain::diff::{Change, DiffLine, diff_lines, has_changes};

fn show(lines: &[DiffLine]) -> Vec<String> {
    lines
        .iter()
        .map(|l| {
            let mark = match l.change {
                Change::Same => " ",
                Change::Added => "+",
                Change::Removed => "-",
            };
            format!("{mark}{}", l.text)
        })
        .collect()
}

#[test]
fn equal_texts_have_no_changes() {
    let lines = diff_lines("a\nb\n", "a\nb\n");
    assert_eq!(show(&lines), [" a", " b"]);
    assert!(!has_changes(&lines));
    assert!(diff_lines("", "").is_empty());
}

#[test]
fn a_changed_line_is_removed_then_added() {
    let lines = diff_lines("image: nginx:1\nports: 80\n", "image: nginx:2\nports: 80\n");
    assert_eq!(
        show(&lines),
        ["-image: nginx:1", "+image: nginx:2", " ports: 80"]
    );
    assert!(has_changes(&lines));
}

#[test]
fn insertions_and_deletions_in_the_middle_keep_the_rest() {
    let lines = diff_lines("a\nb\nc\nd\n", "a\nx\nb\nd\ne\n");
    assert_eq!(show(&lines), [" a", "+x", " b", "-c", " d", "+e"]);
}

#[test]
fn everything_is_added_to_an_empty_file_and_removed_from_a_deleted_one() {
    assert_eq!(show(&diff_lines("", "a\nb\n")), ["+a", "+b"]);
    assert_eq!(show(&diff_lines("a\nb\n", "")), ["-a", "-b"]);
}

#[test]
fn a_trailing_newline_alone_is_not_a_change() {
    assert!(!has_changes(&diff_lines("a\nb", "a\nb\n")));
}

#[test]
fn huge_unrelated_texts_do_not_blow_up() {
    let old: String = (0..3000).map(|i| format!("old {i}\n")).collect();
    let new: String = (0..3000).map(|i| format!("new {i}\n")).collect();
    let lines = diff_lines(&old, &new);
    assert_eq!(lines.len(), 6000);
    assert!(lines[..3000].iter().all(|l| l.change == Change::Removed));
    assert!(lines[3000..].iter().all(|l| l.change == Change::Added));
}
