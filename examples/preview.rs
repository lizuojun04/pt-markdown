use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use image::{ImageFormat, Rgb, RgbImage};
use pua_markdown::{CellSize, Kind, Mode, Plugins, Renderer, graphics::Graphics};
use ratatui::{DefaultTerminal, prelude::*};
use std::io::{self, Cursor, stdout};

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

fn run(terminal: &mut DefaultTerminal, graphics: &mut Graphics) -> io::Result<()> {
    let mode = if std::env::args().any(|arg| arg == "--blocks") {
        Mode::Blocks
    } else {
        Mode::detect()
    };
    let renderer = Renderer::new(mode)
        .with_cell_size(CellSize::detect())
        .with_plugins(Plugins::theme("tide"));
    let mut doc = renderer.render(TEXT, terminal.size()?.width, "");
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
    let updates = doc
        .pending(0..doc.height())
        .map(|request| {
            if request.kind() == Kind::Picture {
                request.render(png.get_ref())
            } else {
                request.render(&[])
            }
        })
        .collect::<Vec<_>>();
    doc.apply(updates);
    let mut top = 0usize;
    let mut placements = vec![];
    loop {
        placements.clear();
        let screen = terminal.draw(|f| {
            let [body, footer] =
                Layout::vertical([Constraint::Min(0), Constraint::Length(1)]).areas(f.area());
            doc.resize(body.width);
            top = top.min(doc.height().saturating_sub(body.height as usize));
            doc.paint(f, body, top, &mut placements);
            f.render_widget(
                Line::from(format!("pua-markdown · {mode:?}   j/k scroll   q quit")).cyan(),
                footer,
            );
        })?;
        graphics.sync(&mut stdout(), screen.area, &placements)?;
        match event::read()? {
            Event::Key(key) if key.kind == KeyEventKind::Press => match key.code {
                KeyCode::Char('q') | KeyCode::Esc => return Ok(()),
                KeyCode::Char('j') | KeyCode::Down => top += 1,
                KeyCode::Char('k') | KeyCode::Up => top = top.saturating_sub(1),
                _ => {}
            },
            Event::Resize(width, _) => {
                doc.configure(renderer.clone().with_cell_size(CellSize::detect()), width);
                let jobs = doc
                    .pending(0..doc.height())
                    .map(|r| r.render(&[]))
                    .collect::<Vec<_>>();
                doc.apply(jobs);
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
