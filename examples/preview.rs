use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use image::{ImageFormat, Rgb, RgbImage};
use pt_render::{CellSize, Document, Format, Kind, Mode, Plugins, Renderer, graphics::Graphics};
use ratatui::{DefaultTerminal, prelude::*};
use std::io::{self, Cursor, stdout};
use std::path::{Path, PathBuf};

#[path = "preview/table.rs"]
mod table;

const TEXT: &str = r"# Field notes · 晨光观测

**Lake** · 采集 $n=3$ 个样本，单位为 *lux*。

| Location | Mean | Change |
| :--- | ---: | :---: |
| Lake | 150.0 | +3% |
| Forest | 82.5 | -2% |

![Daybreak](sky.png)

$$\bar{x} = \frac{1}{n}\sum_{i=1}^n x_i$$

~~~mermaid
flowchart LR
  A[Sample] --> B[Check] --> C[Export]
~~~

~~~python
mean = sum(samples) / len(samples)
~~~
";

fn sample_image() -> io::Result<Vec<u8>> {
    let image = RgbImage::from_fn(336, 112, |x, y| {
        let t = y as u8;
        if (x as i32 - 225).pow(2) + (y as i32 - 48).pow(2) < 25 * 25 {
            Rgb([255, 215, 163])
        } else if y > 78 {
            Rgb([21, 92, 113])
        } else {
            Rgb([41 + t * 2, 85 + t, 148 + t / 4])
        }
    });
    let mut png = Cursor::new(Vec::new());
    image
        .write_to(&mut png, ImageFormat::Png)
        .map_err(io::Error::other)?;
    Ok(png.into_inner())
}

fn local_image(root: &Path, url: &str) -> Option<Vec<u8>> {
    let path = percent_encoding::percent_decode_str(url.split(['?', '#']).next()?)
        .decode_utf8()
        .ok()?;
    let path = root.join(path.as_ref()).canonicalize().ok()?;
    if !path.starts_with(root) || !path.is_file() {
        return None;
    }
    std::fs::read(path).ok()
}

fn resolve(doc: &mut Document, root: Option<&Path>, sample: &[u8]) {
    let updates = doc
        .pending(0..doc.height())
        .map(|job| {
            if job.kind() != Kind::Picture {
                return job.render(&[]);
            }
            match root {
                None => job.render(sample),
                Some(folder) => match local_image(folder, job.source()) {
                    Some(bytes) => job.render(&bytes),
                    None => job.failed("[External image not loaded]"),
                },
            }
        })
        .collect::<Vec<_>>();
    doc.apply(updates);
}

fn run(terminal: &mut DefaultTerminal, graphics: &mut Graphics) -> io::Result<()> {
    let mode = if std::env::args().any(|arg| arg == "--blocks") {
        Mode::Blocks
    } else {
        Mode::detect()
    };
    let renderer = Renderer::new(mode)
        .with_cell_size(CellSize::detect())
        .with_plugins(Plugins::theme("tide"));
    let path = std::env::args_os()
        .skip(1)
        .find(|s| s != "--blocks")
        .map(PathBuf::from);
    let width = terminal.size()?.width;
    let (mut doc, name, root, sample) = if let Some(path) = path {
        let format = Format::from_path(&path)
            .ok_or_else(|| io::Error::other("Unsupported file extension"))?;
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let root = path.canonicalize()?.parent().unwrap().to_owned();
        let doc = renderer.render_as(
            format,
            std::fs::read_to_string(path)?,
            width,
            root.to_string_lossy(),
        );
        (doc, name, Some(root), vec![])
    } else {
        (
            renderer.render(TEXT, width, ""),
            "notes.md".into(),
            None,
            sample_image()?,
        )
    };
    resolve(&mut doc, root.as_deref(), &sample);
    let mut browser = table::Browser::default();
    let mut top = 0usize;
    let mut placements = vec![];
    loop {
        placements.clear();
        let screen = terminal.draw(|f| {
            let [header, _, body, bar, footer] = Layout::vertical([
                Constraint::Length(1),
                Constraint::Length(1),
                Constraint::Min(1),
                Constraint::Length(1),
                Constraint::Length(1),
            ])
            .areas(f.area());
            doc.resize(body.width);
            top = top.min(doc.height().saturating_sub(body.height as usize));
            let accent = Color::from_u32(0x74d6c1);
            let muted = Color::from_u32(0x87a2b8);
            f.render_widget(
                Line::from(vec![
                    format!(" {} ", doc.format_name())
                        .fg(Color::from_u32(0x0c1a25))
                        .bg(accent)
                        .bold(),
                    format!("  {name}").fg(Color::from_u32(0xb0c9e5)).bold(),
                ]),
                header,
            );
            if doc.table().is_some() {
                browser.draw(&doc, f, body, bar, footer);
                return;
            }
            doc.paint(f, body, top, &mut placements);
            f.render_widget(
                Line::from(vec![
                    "pt-render".fg(accent),
                    format!("  ·  {mode:?}").fg(muted),
                ]),
                footer,
            );
            if footer.width > 42 {
                f.render_widget(
                    Line::from("j/k scroll   q quit").fg(muted).right_aligned(),
                    footer,
                );
            }
        })?;
        graphics.sync(&mut stdout(), screen.area, &placements)?;
        match event::read()? {
            Event::Key(key) if key.kind != KeyEventKind::Release && doc.table().is_some() => {
                if !browser.key(&mut doc, key)? {
                    return Ok(());
                }
            }
            Event::Key(key) if key.kind == KeyEventKind::Press => match key.code {
                KeyCode::Char('q') | KeyCode::Esc => return Ok(()),
                KeyCode::Char('j') | KeyCode::Down => top += 1,
                KeyCode::Char('k') | KeyCode::Up => top = top.saturating_sub(1),
                _ => {}
            },
            Event::Resize(width, _) => {
                doc.configure(renderer.clone().with_cell_size(CellSize::detect()), width);
                resolve(&mut doc, root.as_deref(), &sample);
            }
            _ => {}
        }
    }
}

fn main() -> io::Result<()> {
    let mut terminal = ratatui::init();
    let mut graphics = Graphics::default();
    let result = run(&mut terminal, &mut graphics);
    let cleared = graphics.clear(&mut stdout());
    ratatui::restore();
    result.and(cleared)
}
