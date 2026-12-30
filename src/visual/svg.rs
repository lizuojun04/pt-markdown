use super::Output;
use resvg::{tiny_skia, usvg};
use std::sync::{Arc, LazyLock};

pub(super) fn fonts() -> impl usvg::FontResolver {
    static FONTS: LazyLock<Arc<usvg::fontdb::Database>> = LazyLock::new(|| {
        let mut db = usvg::fontdb::Database::new();
        db.load_system_fonts();
        let name = [
            "Noto Sans CJK SC",
            "Noto Sans",
            "DejaVu Sans",
            "Liberation Sans",
            "Arial",
        ]
        .into_iter()
        .find(|name| {
            db.faces()
                .any(|f| f.families.iter().any(|(n, _)| n == name))
        })
        .map(str::to_owned)
        .or_else(|| db.faces().next()?.families.first().map(|f| f.0.clone()));
        if let Some(name) = name {
            db.set_sans_serif_family(name);
        }
        Arc::new(db)
    });
    usvg::FontdbResolver::new(|| FONTS.clone())
}
fn complete(group: &usvg::Group, count: &mut usize) -> bool {
    group.children().iter().all(|node| match node {
        usvg::Node::Group(sub) => complete(sub, count),
        usvg::Node::Text(label) => {
            *count += 1;
            !label.layouted().is_empty()
                && label
                    .layouted()
                    .iter()
                    .flat_map(|s| &s.positioned_glyphs)
                    .all(|g| g.id.0 != 0)
        }
        _ => true,
    })
}

pub(super) fn raster_svg(
    svg: &str,
    labels: usize,
    fonts: &dyn usvg::FontResolver,
    measured: &dyn Fn(u32, u32),
) -> Option<Output> {
    let opts = usvg::Options {
        style_sheet: Some("text { font-family: sans-serif; }".into()),
        ..Default::default()
    };
    // Diagrams are agent output. Never resolve local files or embedded images.
    let resolvers = usvg::Resolvers {
        font: fonts,
        image_href: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _, _| None),
            resolve_string: Box::new(|_, _, _| None),
        },
    };
    let tree = usvg::Tree::from_str(svg, &opts, &resolvers).ok()?;
    let mut count = 0;
    if !complete(tree.root(), &mut count) || count < labels {
        return None;
    }
    let size = tree.size();
    // Keep enough pixels for zoom while bounding the live RGBA surface.
    let scale = 3.0_f32.min(4096. / size.width().max(size.height()));
    let mut pixels = tiny_skia::Pixmap::new(
        (size.width() * scale).ceil() as u32,
        (size.height() * scale).ceil() as u32,
    )?;
    measured(pixels.width(), pixels.height());
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixels.as_mut(),
    );
    Some(Output::Png(
        pixels.encode_png().ok()?,
        pixels.width(),
        pixels.height(),
    ))
}
