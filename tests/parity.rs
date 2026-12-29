use pt_markdown::{Plugins, Renderer};
#[test]
fn matches_pua_and_ptv_cells() {
    use ratatui::{buffer::Buffer, prelude::*};
    let source = include_str!("fixtures/reference.md");
    // Reference cells captured independently from both applications, in theme order below.
    // The original Note heading had no icon.
    let renderer = Renderer::default().with_plugins(Plugins::new(
        &serde_json::json!([{"markdown":{"callouts":{"note":{"icon":""}}}}]),
        "terminal",
    ));
    for (width, expected) in [
        (
            27u16,
            [
                0xe7cee14125a98548,
                0x9f1e95f8bdc86639,
                0x177836f61fcca8dc,
                0x2c1493b88133f30e,
            ],
        ),
        (
            66u16,
            [
                0xe132a78f9dcfc020,
                0xc137de88afccd454,
                0xe315fb8b2a589bc0,
                0xff1378fe140758ac,
            ],
        ),
        (
            118u16,
            [
                0xbfeadb8c45cd178,
                0x4a76fbf00b75f8fc,
                0x805483cbd207f70,
                0x959fcc604306344,
            ],
        ),
    ] {
        let doc = renderer.render(source, width, "/lab");
        let lines = doc.lines();
        let area = Rect::new(0, 0, width, lines.len() as u16);
        for (theme, want) in ["tide", "plain", "night", "terminal"]
            .into_iter()
            .zip(expected)
        {
            let mut b = Buffer::empty(area);
            for (i, line) in lines.iter().enumerate() {
                line.render(Rect::new(0, i as u16, width, 1), &mut b)
            }
            Plugins::theme(theme).apply(&mut b, area);
            let out = b
                .content
                .iter()
                .map(|c| format!("{} {:?} {:?} {:?}\n", c.symbol(), c.fg, c.bg, c.modifier))
                .collect::<String>();
            let got = out.bytes().fold(0xcbf29ce484222325_u64, |h, b| {
                (h ^ u64::from(b)).wrapping_mul(0x100000001b3)
            });
            assert_eq!(got, want, "{theme} at {width} columns");
        }
    }
}
