//! Line-level LCS diff & patch application for undo history & hot-reload diffs (`#![forbid(unsafe_code)]`).

#![forbid(unsafe_code)]

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffOp {
    Equal(String),
    Delete(String),
    Insert(String),
}

/// Splits text into line slices while preserving exact line terminators (LF,
/// CRLF, or none at EOF) so patch application and inversion are byte-exact.
fn split_lines_inclusive(text: &str) -> Vec<&str> {
    if text.is_empty() {
        Vec::new()
    } else {
        text.split_inclusive('\n').collect()
    }
}

/// Computes a deterministic line-by-line diff from `old` to `new`.
/// Each `DiffOp` retains its original line terminator so `apply_diff_lines`
/// and `invert_diff_lines` reconstruct inputs byte-for-byte.
pub fn diff_lines(old: &str, new: &str) -> Vec<DiffOp> {
    let a = split_lines_inclusive(old);
    let b = split_lines_inclusive(new);
    let n = a.len();
    let m = b.len();
    if n.saturating_add(1).saturating_mul(m.saturating_add(1)) > MAX_DIFF_CELLS {
        let mut ops = Vec::with_capacity(n + m);
        ops.extend(a.iter().map(|line| DiffOp::Delete(line.to_string())));
        ops.extend(b.iter().map(|line| DiffOp::Insert(line.to_string())));
        return ops;
    }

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
    let mut output = String::new();
    for op in ops {
        match op {
            DiffOp::Equal(s) | DiffOp::Insert(s) => output.push_str(s),
            DiffOp::Delete(_) => {}
        }
    }
    output
}

/// Upper bound on the LCS DP table cell count (`(old_lines + 1) * (new_lines + 1)`)
/// accepted by [`diff_lines_bounded`].
pub const MAX_DIFF_CELLS: usize = 1_000_000;

/// Bounded variant of [`diff_lines`] that rejects inputs whose LCS matrix
/// would exceed [`MAX_DIFF_CELLS`] before allocating memory.
pub fn diff_lines_bounded(old: &str, new: &str) -> Result<Vec<DiffOp>, &'static str> {
    let n = if old.is_empty() {
        0
    } else {
        old.split_inclusive('\n').count()
    };
    let m = if new.is_empty() {
        0
    } else {
        new.split_inclusive('\n').count()
    };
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
        assert!(ops.contains(&DiffOp::Delete("beta\n".into())));
        assert!(ops.contains(&DiffOp::Insert("delta\n".into())));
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

    #[test]
    fn diff_preserves_trailing_newlines_crlf_mixed_blank_empty_and_unicode() {
        let cases = [
            ("a\n", "a\n"),
            ("a\n", "a"),
            ("a", "a\n"),
            ("a\n", "a\r\nb\r\n"),
            ("", "\n"),
            ("\n", ""),
            ("", ""),
            ("a\r\n\nb\n", "a\n\r\n\nc\r\n"),
            ("こんにちは\r\n世界\n", "こんにちは\n🌸\r\n"),
        ];
        for (old, new) in cases {
            let ops = diff_lines(old, new);
            assert_eq!(
                apply_diff_lines(&ops),
                new,
                "apply failed for {old:?} -> {new:?}"
            );
            assert_eq!(
                apply_diff_lines(&invert_diff_lines(&ops)),
                old,
                "invert failed for {old:?} -> {new:?}"
            );
        }
    }
}
