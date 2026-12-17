//! A line diff, for showing what a deploy would change.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Same,
    Added,
    Removed,
}

impl Change {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Same => "same",
            Self::Added => "added",
            Self::Removed => "removed",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    pub change: Change,
    pub text: String,
}

/// Beyond this many comparisons the files are shown as wholly replaced
/// instead of spending time and memory on a finer answer.
const MAX_CELLS: usize = 4_000_000;

/// Lines of `new` against `old`, in the order a reader sees them. Removed
/// lines come before the added ones that replace them.
pub fn diff_lines(old: &str, new: &str) -> Vec<DiffLine> {
    let old: Vec<&str> = old.lines().collect();
    let new: Vec<&str> = new.lines().collect();
    let line = |change, text: &str| DiffLine {
        change,
        text: text.to_string(),
    };

    // Common start and end are cheap to peel off and are most of any real diff.
    let start = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let end = old[start..]
        .iter()
        .rev()
        .zip(new[start..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let (old_mid, new_mid) = (&old[start..old.len() - end], &new[start..new.len() - end]);

    let mut lines: Vec<DiffLine> = old[..start].iter().map(|t| line(Change::Same, t)).collect();
    if old_mid.len().saturating_mul(new_mid.len()) > MAX_CELLS {
        lines.extend(old_mid.iter().map(|t| line(Change::Removed, t)));
        lines.extend(new_mid.iter().map(|t| line(Change::Added, t)));
    } else {
        lines.extend(middle(old_mid, new_mid));
    }
    lines.extend(old[old.len() - end..].iter().map(|t| line(Change::Same, t)));
    lines
}

/// Longest common subsequence, walked from the front.
fn middle(old: &[&str], new: &[&str]) -> Vec<DiffLine> {
    let (n, m) = (old.len(), new.len());
    // longest[i][j]: common length of old[i..] and new[j..].
    let mut longest = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            longest[i][j] = if old[i] == new[j] {
                longest[i + 1][j + 1] + 1
            } else {
                longest[i + 1][j].max(longest[i][j + 1])
            };
        }
    }
    let mut lines = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < n || j < m {
        if i < n && j < m && old[i] == new[j] {
            lines.push(DiffLine {
                change: Change::Same,
                text: old[i].to_string(),
            });
            i += 1;
            j += 1;
        } else if i < n && (j == m || longest[i + 1][j] >= longest[i][j + 1]) {
            lines.push(DiffLine {
                change: Change::Removed,
                text: old[i].to_string(),
            });
            i += 1;
        } else {
            lines.push(DiffLine {
                change: Change::Added,
                text: new[j].to_string(),
            });
            j += 1;
        }
    }
    lines
}

pub fn has_changes(lines: &[DiffLine]) -> bool {
    lines.iter().any(|l| l.change != Change::Same)
}
