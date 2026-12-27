//! Line-level LCS diff & patch application for undo history & hot-reload diffs (`#![forbid(unsafe_code)]`).

#![forbid(unsafe_code)]

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffOp {
    Equal(String),
    Delete(String),
    Insert(String),
}

/// Computes a deterministic line-by-line diff from `old` to `new`.
pub fn diff_lines(old: &str, new: &str) -> Vec<DiffOp> {
    let a: Vec<&str> = old.lines().collect();
    let b: Vec<&str> = new.lines().collect();
    let n = a.len();
    let m = b.len();

    let mut dp = vec![vec![0_usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if a[i] == b[j] {
                dp[i + 1][j + 1] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }

    let mut ops = Vec::new();
    let (mut i, mut j) = (0_usize, 0_usize);
    while i < n && j < m {
        if a[i] == b[j] {
            ops.push(DiffOp::Equal(a[i].to_owned()));
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            ops.push(DiffOp::Delete(a[i].to_owned()));
            i += 1;
        } else {
            ops.push(DiffOp::Insert(b[j].to_owned()));
            j += 1;
        }
    }
    while i < n {
        ops.push(DiffOp::Delete(a[i].to_owned()));
        i += 1;
    }
    while j < m {
        ops.push(DiffOp::Insert(b[j].to_owned()));
        j += 1;
    }
    ops
}

/// Reconstructs the target text by applying `ops`.
pub fn apply_diff_lines(ops: &[DiffOp]) -> String {
    let mut lines = Vec::new();
    for op in ops {
        match op {
            DiffOp::Equal(s) | DiffOp::Insert(s) => lines.push(s.as_str()),
            DiffOp::Delete(_) => {}
        }
    }
    lines.join("\n")
}

/// Upper bound on the LCS DP table cell count (`(old_lines + 1) * (new_lines + 1)`)
/// accepted by [`diff_lines_bounded`].
pub const MAX_DIFF_CELLS: usize = 1_000_000;

/// Bounded variant of [`diff_lines`] that rejects inputs whose LCS matrix
/// would exceed [`MAX_DIFF_CELLS`] before allocating memory.
pub fn diff_lines_bounded(old: &str, new: &str) -> Result<Vec<DiffOp>, &'static str> {
    let n = old.lines().count();
    let m = new.lines().count();
    let cells = n.saturating_add(1).saturating_mul(m.saturating_add(1));
    if cells > MAX_DIFF_CELLS {
        return Err("diff input exceeds MAX_DIFF_CELLS safety cap");
    }
    Ok(diff_lines(old, new))
}

/// Inverts a line diff so applying the result reconstructs the original text.
pub fn invert_diff_lines(ops: &[DiffOp]) -> Vec<DiffOp> {
    ops.iter()
        .map(|op| match op {
            DiffOp::Equal(line) => DiffOp::Equal(line.clone()),
            DiffOp::Delete(line) => DiffOp::Insert(line.clone()),
            DiffOp::Insert(line) => DiffOp::Delete(line.clone()),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_diff_roundtrips_cleanly() {
        let old = "alpha\nbeta\ngamma";
        let new = "alpha\ndelta\ngamma\nepsilon";
        let ops = diff_lines(old, new);
        assert_eq!(apply_diff_lines(&ops), new);
        assert!(ops.contains(&DiffOp::Delete("beta".into())));
        assert!(ops.contains(&DiffOp::Insert("delta".into())));
    }

    #[test]
    fn invert_diff_reconstructs_original_and_bounded_rejects_huge_input() {
        let old = "a\nb\nc";
        let new = "a\nx\nc\nd";
        let ops = diff_lines_bounded(old, new).unwrap();
        assert_eq!(apply_diff_lines(&ops), new);
        assert_eq!(apply_diff_lines(&invert_diff_lines(&ops)), old);

        let big = "line\n".repeat(1_005);
        assert!(diff_lines_bounded(&big, &big).is_err());
    }
}
