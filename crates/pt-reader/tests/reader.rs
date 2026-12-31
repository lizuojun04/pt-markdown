use pt_reader::{Anchor, Blocks, Decoration, Extent, Node, Reader};

#[test]
fn preserve_utf8_indentation_extra_blank_lines_and_unparsed_definitions() {
    let text = "\r\n  甲\r\n\r\n\r\n乙\r\n\r\n[ref]: path\r\n";
    let spans = ["甲", "乙"].map(|word| {
        let i = text.find(word).unwrap();
        i..i + word.len()
    });
    let blocks = Blocks::markdown(text, spans);
    assert_eq!(blocks.len(), 3);
    assert_eq!(&text[blocks[0].bytes.clone()], "  甲");
    assert_eq!(&text[blocks.span(text, &(0..1))], "\r\n  甲\r\n");
    assert_eq!(&text[blocks.span(text, &(1..3))], "乙\r\n\r\n[ref]: path");
    assert_eq!(blocks.at_line(4), 0);
    assert_eq!(blocks.at_line(5), 1);
    assert_eq!(blocks.at_byte(blocks[0].bytes.end), 0);
    assert_eq!(blocks.at_or_after(blocks[0].bytes.end), 1);
    assert_eq!(blocks.at_or_after(text.len()), 2);
}

#[test]
fn groups_adjacent_math_and_distinguishes_source_lines_from_blocks() {
    let text = "$$a$$\n\n\\[b\\]\n\nend";
    let blocks = Blocks::markdown(text, [0..5, 7..12, 14..17]);
    assert_eq!(blocks.len(), 2);
    assert_eq!(blocks[0].bytes, 0..12);
    assert_eq!(blocks[1].line, 5);
    assert_eq!(Blocks::lines(text).len(), 5);
    for blank in ["", "\n", "\r\n\r\n"] {
        let index = Blocks::markdown(blank, []);
        assert_eq!(index.len(), 1);
        assert!(index[0].bytes.is_empty());
        assert_eq!(index.at_line(10), 0);
    }
}

#[test]
fn first_and_middle_use_painted_positions_and_remap_independently() {
    let mut r = Reader::default();
    r.top = Anchor { block: 5, row: 3 };
    r.viewport(20, 8, |_| Extent { rows: 3, gap: 1 })
        .select_first();
    assert_eq!(r.cursor(), Some(6));
    r.select_middle(&[(5, -3), (6, 1), (7, 5)], 8);
    assert_eq!(r.current(), 6);
    r.start_visual();
    r.step(4, 20);
    r.remap(|i| i + 30);
    assert_eq!(r.top, Anchor { block: 35, row: 3 });
    assert_eq!(r.origin(), Some(36));
    assert_eq!(r.selected(), 36..41);
    r.step(-7, 50);
    assert_eq!(r.selected(), 33..37);
    r.collapse();
    assert_eq!(r.selected(), 33..34);
    r.read();
    assert_eq!(r.current(), 35);
    assert!(r.selected().is_empty());
}

#[test]
fn long_jumps_and_reverse_visual_only_measure_screen_neighborhoods() {
    let mut r = Reader::default();
    let n = 1_000_000;
    r.focus(1);
    r.start_visual();
    for target in [n - 1, 10, 555_555, 0] {
        r.select_to(target);
        let mut calls = 0;
        let mut view = r.viewport(n, 40, |i| {
            assert!(i.abs_diff(target) <= 40, "measured unrelated block {i}");
            calls += 1;
            Extent {
                rows: 1,
                gap: usize::from(i + 1 < n),
            }
        });
        view.fit();
        let y = view.row_of(target);
        assert!((0..40).contains(&y));
        assert!(calls <= 43, "{calls}");
        assert_eq!(r.origin(), Some(1));
    }
}

#[test]
fn follow_margin_handles_small_panes_and_changing_media_height() {
    for height in 1..42 {
        let mut r = Reader::default();
        r.focus(1);
        r.select_to(80);
        for size in [1, 3, height * 2, 1] {
            let mut view = r.viewport(200, height, |i| Extent {
                rows: if i == 80 { size } else { 1 },
                gap: 0,
            });
            view.fit();
            let room = height.saturating_sub(size);
            let y = view.row_of(80);
            assert!(y >= 0 && y <= room as isize);
            if size == 1 {
                let margin = (height / 5).min(room / 2) as isize;
                assert!((margin..=room as isize - margin).contains(&y));
            }
        }
    }
}

#[test]
fn rails_clip_to_body_and_follow_active_end_in_both_directions() {
    let mut r = Reader::default();
    let size = Extent { rows: 4, gap: 1 };
    r.focus(8);
    r.start_visual();
    r.select_to(6);
    assert_eq!(
        r.decoration(6, -2, size, 8),
        Decoration::Rail {
            node: Some((0, Node::Cursor)),
            stem: 1..3
        }
    );
    assert_eq!(
        r.decoration(7, 3, size, 7),
        Decoration::Rail {
            node: Some((3, Node::Selected)),
            stem: 4..7
        }
    );
    assert_eq!(r.decoration(8, 8, size, 8), Decoration::None);
    assert_eq!(r.decoration(9, 1, size, 8), Decoration::Dim(1..5));
    r.select_to(10);
    assert_eq!(
        r.decoration(8, -1, size, 4),
        Decoration::Rail {
            node: None,
            stem: 0..4
        }
    );
    assert_eq!(
        r.decoration(10, 0, size, 1),
        Decoration::Rail {
            node: Some((0, Node::Cursor)),
            stem: 1..1
        }
    );
}

#[test]
fn damage_covers_every_changed_decoration_even_across_the_origin() {
    let size = Extent { rows: 2, gap: 1 };
    for a in 0..8 {
        let mut r = Reader::default();
        r.focus(a);
        r.start_visual();
        for from in 0..8 {
            r.select_to(from);
            for to in 0..8 {
                let mut next = r;
                next.select_to(to);
                let changed = next.damage_since(&r).unwrap();
                assert_eq!(changed.len(), from.abs_diff(to) + 1);
                for b in 0..8 {
                    if !changed.contains(&b) {
                        assert_eq!(next.decoration(b, 0, size, 6), r.decoration(b, 0, size, 6));
                    }
                }
            }
        }
    }
}

#[test]
fn paged_motion_preserves_tall_block_and_eof_context() {
    let mut r = Reader::default();
    let sizes = |i| Extent {
        rows: if i == 1 { 45 } else { 1 },
        gap: usize::from(i < 2),
    };
    r.focus(1);
    r.start_visual();
    r.viewport(3, 12, sizes).fit();
    r.viewport(3, 12, sizes).scroll(12);
    assert_eq!(r.top, Anchor { block: 1, row: 12 });
    r.viewport(3, 12, sizes).scroll(-6);
    assert_eq!(r.top, Anchor { block: 1, row: 6 });
    r.viewport(3, 12, sizes).end();
    assert_eq!(r.selected(), 1..3);
    assert_eq!(r.viewport(3, 12, sizes).row_of(2), 11);
    r.viewport(3, 12, sizes)
        .land(Anchor { block: 1, row: 20 }, true);
    assert_eq!(r.top, Anchor { block: 1, row: 18 });
    assert_eq!(r.selected(), 1..2);
}

#[test]
fn compact_documents_keep_several_selections_on_one_line() {
    let text = "前\n<p>X</p><p>Y</p>\nend";
    let units = pt_reader::Blocks::ranges(text, [4..12, 12..20, 21..24]);
    assert_eq!(units.at_line(2), 0);
    assert_eq!(units.at_byte(12), 1);
    assert_eq!(units.at_line(3), 2);
    assert_eq!(&text[units[1].bytes.clone()], "<p>Y</p>");
}
