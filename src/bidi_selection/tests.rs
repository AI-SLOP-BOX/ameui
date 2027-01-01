#[cfg(test)]
mod tests {
    use super::super::*;

    /// Reverse a byte range for an odd-level run: build the expected visual
    /// cell order from explicit per-byte levels without using `BidiMap`.
    fn reference_visual_cells(levels: &[u8], dir: Direction) -> Vec<usize> {
        let runs = runs_from_levels(levels);
        let order = visual_order(&runs, dir);
        let mut cells = Vec::new();
        for index in order {
            let run = runs[index];
            let range = run.byte_start..run.byte_end;
            if run.is_visual_rtl(dir) {
                cells.extend(range.rev());
            } else {
                cells.extend(range);
            }
        }
        cells
    }

    #[test]
    fn ltr_only_runs_map_identically_in_both_directions() {
        // Pure LTR relative level 0 under an LTR base is the identity.
        let runs = runs_from_levels(&[0, 0, 0, 0]);
        let map = BidiMap::new(&runs, Direction::Ltr);
        assert_eq!(map.visual_cells(), &[0, 1, 2, 3]);
        assert!(map.is_bijective());
        for i in 0..=4 {
            assert_eq!(map.logical_to_visual(i), Some(i));
            assert_eq!(map.visual_to_logical(i), Some(i));
        }

        // A pure-RTL paragraph base treats relative level 0 as RTL (level 1):
        // the whole line reverses, and still round-trips.
        let rtl_base = BidiMap::new(&runs, Direction::Rtl);
        assert_eq!(rtl_base.visual_cells(), &[3, 2, 1, 0]);
        assert!(rtl_base.is_bijective());
    }

    #[test]
    fn rtl_run_is_reversed_in_visual_order_ltr_base() {
        // "abc" + an RTL run "אבג" (levels [0,0,0,1,1,1]).
        let runs = runs_from_levels(&[0, 0, 0, 1, 1, 1]);
        let map = BidiMap::new(&runs, Direction::Ltr);
        assert_eq!(map.visual_cells(), &[0, 1, 2, 5, 4, 3]);
        assert!(map.is_bijective());

        // Logical boundary -> visual boundary.
        let expected = [0, 1, 2, 5, 4, 3, 6];
        for (logical, visual) in expected.into_iter().enumerate() {
            assert_eq!(
                logical_to_visual(logical, &runs, Direction::Ltr),
                Some(visual),
                "logical {logical}"
            );
        }
    }

    #[test]
    fn rtl_base_flips_the_whole_line_and_embeds_ltr_forward() {
        // RTL paragraph: a relative-0 run is RTL (level 1), a relative-1 run
        // is an LTR embedding (level 2). L2 reverses at level 2 then at 1.
        let runs = runs_from_levels(&[0, 0, 1, 1, 1]);
        let map = BidiMap::new(&runs, Direction::Rtl);
        assert_eq!(map.visual_cells(), &[2, 3, 4, 1, 0]);
        assert!(map.is_bijective());

        // LTR base on the same relative levels only reverses the RTL run.
        let ltr = BidiMap::new(&runs, Direction::Ltr);
        assert_eq!(ltr.visual_cells(), &[0, 1, 4, 3, 2]);
        assert_ne!(ltr, map);
    }

    #[test]
    fn round_trip_holds_for_every_boundary_of_mixed_runs() {
        let level_patterns: [&[u8]; 5] = [
            &[0, 0, 1, 1, 0, 1],
            &[0, 1, 0, 1, 0, 1, 0],
            &[0, 0, 0, 0, 1, 1],
            &[1, 1, 1, 1],
            &[0, 1, 2, 1, 0],
        ];
        for levels in level_patterns {
            for dir in [Direction::Ltr, Direction::Rtl] {
                let runs = runs_from_levels(levels);
                let map = BidiMap::new(&runs, dir);
                assert!(map.is_bijective(), "levels {levels:?} dir {dir:?}");
                assert_eq!(map.visual_cells(), reference_visual_cells(levels, dir));
                let n = map.len();
                for i in 0..=n {
                    let visual = map.logical_to_visual(i).unwrap();
                    assert_eq!(map.visual_to_logical(visual), Some(i), "at {i}");
                    let logical = map.visual_to_logical(i).unwrap();
                    assert_eq!(map.logical_to_visual(logical), Some(i), "at {i}");
                }
            }
        }
    }

    #[test]
    fn empty_out_of_range_and_gapped_runs_are_total() {
        let empty = BidiMap::new(&[], Direction::Ltr);
        assert!(empty.is_empty());
        assert_eq!(empty.logical_to_visual(0), Some(0));
        assert_eq!(empty.visual_to_logical(1), None);
        assert!(empty.is_bijective());

        let runs = [BidiRun::new(0, 0, 2), BidiRun::new(1, 2, 4)];
        let map = BidiMap::new(&runs, Direction::Ltr);
        assert_eq!(map.logical_to_visual(5), None);
        assert_eq!(map.visual_to_logical(usize::MAX), None);

        // A gap in the input is appended and the map stays a bijection.
        let gapped = [BidiRun::new(0, 0, 2), BidiRun::new(1, 4, 6)];
        let gapped_map = BidiMap::new(&gapped, Direction::Ltr);
        assert_eq!(gapped_map.len(), 6);
        assert!(gapped_map.is_bijective());
        for i in 0..=6 {
            let v = gapped_map.logical_to_visual(i).unwrap();
            assert_eq!(gapped_map.visual_to_logical(v), Some(i));
        }
    }

    #[test]
    fn selection_boundaries_splits_at_direction_folds() {
        // LTR "abc" | RTL "def" | LTR "ghi", all contiguous.
        let runs = runs_from_levels(&[0, 0, 0, 1, 1, 1, 0, 0, 0]);
        // Select logical [2, 7): crosses both run boundaries at 3 and 6.
        let bounds = selection_boundaries(2, 7, &runs);
        assert_eq!(bounds.carets, (2, 7));
        assert_eq!(bounds.folds, vec![3, 6]);
        assert_eq!(bounds.logical_spans, vec![(2, 3), (3, 6), (6, 7)]);

        // Visual cell order: [0,1,2 | 5,4,3 | 6,7,8].
        // Carets 2 -> 2 and 7 -> 7 (LTR base, identity on the trailing run).
        assert_eq!(bounds.visual_carets, (2, 7));
        assert_eq!(bounds.visual_folds, vec![5, 6]);
        assert!(!bounds.visual_spans.is_empty());
        // Every visual span lies inside the visual caret envelope.
        for &(s, e) in &bounds.visual_spans {
            assert!(s >= bounds.visual_carets.0 && e <= bounds.visual_carets.1);
        }
    }

    #[test]
    fn selection_boundaries_clamps_normalizes_and_handles_empty() {
        let runs = runs_from_levels(&[0, 1, 1, 0]);
        // Reversed and out-of-range endpoints normalize to (0, 4).
        let bounds = selection_boundaries(99, 0, &runs);
        assert_eq!(bounds.carets, (0, 4));
        assert_eq!(bounds.folds, vec![1, 3]);
        assert_eq!(bounds.logical_spans, vec![(0, 1), (1, 3), (3, 4)]);

        // Empty selection: no folds, no spans, carets coincide.
        let empty = selection_boundaries(2, 2, &runs);
        assert_eq!(empty.carets, (2, 2));
        assert!(empty.folds.is_empty());
        assert_eq!(empty.visual_carets.0, empty.visual_carets.1);
        assert!(empty.visual_spans.is_empty());
    }

    #[test]
    fn selection_visual_spans_match_the_underlying_map() {
        let levels = [0, 0, 1, 1, 0, 1, 1];
        let runs = runs_from_levels(&levels);
        for dir in [Direction::Ltr, Direction::Rtl] {
            let map = BidiMap::new(&runs, dir);
            for start in 0..=map.len() {
                for end in start..=map.len() {
                    let bounds = selection_boundaries_in(start, end, &runs, dir);
                    if start == end {
                        let caret = map.logical_to_visual(start).unwrap();
                        assert_eq!(bounds.visual_carets, (caret, caret));
                    } else {
                        let mapped: Vec<usize> = (start..end)
                            .filter_map(|cell| map.logical_to_visual(cell))
                            .collect();
                        let expected = (
                            *mapped.iter().min().unwrap(),
                            *mapped.iter().max().unwrap() + 1,
                        );
                        assert_eq!(
                            bounds.visual_carets, expected,
                            "start {start} end {end} dir {dir:?}"
                        );
                    }
                    // Visual spans are sorted, non-overlapping and in range.
                    let mut previous_end = 0;
                    for &(s, e) in &bounds.visual_spans {
                        assert!(s <= e);
                        assert!(s >= previous_end);
                        assert!(e <= map.len());
                        previous_end = e;
                    }
                }
            }
        }
    }

    #[test]
    fn direction_flag_helpers_round_trip() {
        assert_eq!(Direction::from_rtl(false), Direction::Ltr);
        assert_eq!(Direction::from_rtl(true), Direction::Rtl);
        assert_eq!(Direction::default(), Direction::Ltr);
        assert_eq!(Direction::Ltr.base_level(), 0);
        assert_eq!(Direction::Rtl.base_level(), 1);
        assert!(!Direction::Ltr.is_rtl());
        assert!(Direction::Rtl.is_rtl());

        let run = BidiRun::new(0, 1, 3);
        assert_eq!(run.len(), 2);
        assert!(!run.is_empty());
        assert_eq!(run.effective_level(Direction::Ltr), 0);
        assert_eq!(run.effective_level(Direction::Rtl), 1);
        assert!(!run.is_visual_rtl(Direction::Ltr));
        assert!(run.is_visual_rtl(Direction::Rtl));
        assert!(BidiRun::new(0, 2, 2).is_empty());
    }
}

#[cfg(test)]
mod utf8_bidi_tests {
    use super::super::*;
    use unicode_segmentation::UnicodeSegmentation;

    #[test]
    fn rtl_run_reverses_graphemes_not_bytes() {
        let text = "مرحبا"; // 5 Arabic letters, 10 UTF-8 bytes
        assert_eq!(text.len(), 10);
        let runs = [BidiRun::new(0, 0, text.len())];
        let map = BidiMap::with_text(&runs, Direction::Rtl, text);
        // Every visual cell must be a UTF-8 char boundary, never an inner byte.
        for cell in 0..text.len() {
            if map.visual_cells.contains(&cell) {
                assert!(
                    text.is_char_boundary(cell),
                    "byte {cell} is not a char boundary"
                );
            }
        }
        let first = map.visual_cells.first().copied().expect("non-empty");
        let last = map.visual_cells.last().copied().expect("non-empty");
        assert!(first > 0, "first visual cell must be a later grapheme");
        assert!(
            last < text.len(),
            "last visual cell must be an earlier grapheme"
        );
        assert_eq!(map.visual_cells.len(), text.graphemes(true).count());
    }

    #[test]
    fn mixed_japanese_emoji_and_arabic_stay_valid_utf8() {
        let text = "日本🙂مرحبا";
        let runs = [BidiRun::new(0, 0, text.len())];
        let map = BidiMap::with_text(&runs, Direction::Rtl, text);
        assert_eq!(map.visual_cells.len(), text.graphemes(true).count());
        for &cell in &map.visual_cells {
            assert!(
                text.is_char_boundary(cell),
                "multi-byte scalar split at {cell}"
            );
        }
    }
}
