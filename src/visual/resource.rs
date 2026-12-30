use super::*;
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    io::{BufRead, Seek},
    sync::atomic::{AtomicU64, Ordering},
};

/// Opaque, process-local generation. Replaced on invalidation, stable on reflow.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct MediaId(u64);
impl MediaId {
    pub(crate) fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Status {
    Pending,
    Ready,
    Source,
    Failed(&'static str),
}

/// Worker input. The owner resolves paths and URLs within its own workspace.
/// A video request expects an encoded first frame, not a video stream.
#[derive(Clone, Debug)]
pub struct Request {
    id: MediaId,
    kind: Kind,
    src: Arc<str>,
    mode: Mode,
    metrics: CellSize,
    table: bool,
}

/// One measurement or one terminal result. Safe to queue from a background worker.
#[derive(Clone)]
pub struct Update {
    request: Request,
    size: Option<Size>,
    art: Option<Art>,
    duration: Option<u64>,
    fingerprint: Option<u64>,
}

impl Update {
    pub fn id(&self) -> MediaId {
        self.request.id
    }

    /// Retained payload for a bounded cache. Partial measurements, fallbacks
    /// and errors are not reusable.
    pub fn cache_bytes(&self) -> Option<usize> {
        match self.art.as_ref()? {
            Art::Image(texture, ..) => Some(texture.bytes()),
            Art::Text(lines) => Some(
                lines.capacity() * size_of::<Line>()
                    + lines
                        .iter()
                        .map(|l| {
                            l.spans.capacity() * size_of::<Span>()
                                + l.spans.iter().map(|s| s.content.len()).sum::<usize>()
                        })
                        .sum::<usize>(),
            ),
            Art::Source | Art::Failed(_) => None,
        }
    }

    /// Explicit cache hit in the *same* application resource scope. Never
    /// rebind a late worker reply. Only compatible, completed assets qualify.
    pub fn reuse(&self, target: &Request) -> Option<Self> {
        let original = &self.request;
        (matches!(self.art, Some(Art::Image(..) | Art::Text(_)))
            && original.mode == target.mode
            && original.kind == target.kind
            && original.table == target.table
            && (!matches!(original.kind, Kind::Inline | Kind::Display)
                || original.metrics == target.metrics)
            && original.src == target.src)
            .then(|| Self {
                request: target.clone(),
                ..self.clone()
            })
    }

    /// Supply duration in milliseconds from the application's media probe.
    pub fn with_duration(mut self, ms: u64) -> Self {
        self.duration = Some(ms);
        self
    }
}

impl Request {
    pub fn id(&self) -> MediaId {
        self.id
    }
    pub fn kind(&self) -> Kind {
        self.kind
    }
    /// For transformed code fences this is the expanded renderer input.
    pub fn source(&self) -> &str {
        &self.src
    }
    pub fn shared_source(&self) -> Arc<str> {
        self.src.clone()
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }
    pub fn motion(&self) -> Option<Motion> {
        if self.kind == Kind::Picture {
            motion(&self.src)
        } else {
            None
        }
    }
    /// Read dimensions without decoding pixels, e.g. from a buffered file or cursor.
    pub fn header(&self, input: impl BufRead + Seek) -> Option<Update> {
        if self.kind != Kind::Picture {
            return None;
        }
        let (w, h) = image::ImageReader::new(input)
            .with_guessed_format()
            .ok()?
            .into_dimensions()
            .ok()?;
        self.dimensions(w, h)
    }
    pub fn dimensions(&self, width: u32, height: u32) -> Option<Update> {
        if width == 0 || height == 0 {
            return None;
        }
        let size = if self.kind.is_picture() {
            Size::picture(width, height, self.mode)
        } else if self.mode.graphics() {
            Size::Pixels(width, height)
        } else {
            return None;
        };
        Some(Update {
            request: self.clone(),
            size: Some(size),
            art: None,
            duration: None,
            fingerprint: None,
        })
    }
    /// Complete a request that the caller could not load. Use a trusted,
    /// single-line display label, never raw paths, URLs or process output.
    pub fn failed(&self, message: &'static str) -> Update {
        Update {
            request: self.clone(),
            size: None,
            art: Some(Art::Failed(message)),
            duration: None,
            fingerprint: None,
        }
    }

    /// Supply encoded bytes for pictures, GIFs or posters. Charts and math use
    /// their own source and take an empty byte slice. The SVG renderer may load
    /// system fonts. Application-provided paths and URLs are never opened.
    pub fn render(&self, bytes: &[u8]) -> Update {
        self.render_measured(bytes, |_| {})
    }

    /// The callback can publish dimensions before the raster is ready.
    pub fn render_measured(&self, bytes: &[u8], measure: impl Fn(Update)) -> Update {
        let graphics = self.mode.graphics();
        let measured = |w, h| {
            if let Some(update) = self.dimensions(w, h) {
                measure(update)
            }
        };
        let output = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if self.kind != Kind::Picture {
                return Some(self.kind.render(
                    &self.src,
                    graphics,
                    self.table,
                    self.metrics,
                    &measured,
                ));
            }
            if self.motion() == Some(Motion::Video) {
                if let Some(size) = self.header(std::io::Cursor::new(bytes)) {
                    measure(size);
                }
                picture::poster(bytes, graphics)
            } else {
                picture::render(bytes, graphics, &measured)
            }
        }));
        let output = match output {
            Ok(Some(Output::Source)) if self.kind == Kind::Svg => {
                return self.failed("[SVG decode failed]");
            }
            Ok(Some(output)) => output,
            Ok(None) => return self.failed("[Image decode failed]"),
            Err(_) => return self.failed("[Render failed]"),
        };
        let art = match output {
            Output::Png(data, w, h) => {
                Art::Image(Texture::from_png(self.mode, STANDARD.encode(data)), w, h)
            }
            Output::Text(lines) => Art::Text(Arc::new(lines)),
            Output::Source => Art::Source,
        };
        let fingerprint = (self.kind == Kind::Picture).then(|| {
            let mut hash = DefaultHasher::new();
            bytes.hash(&mut hash);
            hash.finish()
        });
        Update {
            request: self.clone(),
            art: Some(art),
            size: None,
            duration: None,
            fingerprint,
        }
    }
}

impl Diagram {
    pub fn id(&self) -> MediaId {
        self.id
    }
    pub fn kind(&self) -> Kind {
        self.kind
    }
    pub fn in_table(&self) -> bool {
        self.cell.is_some()
    }
    pub fn duration_ms(&self) -> Option<u64> {
        (self.duration != 0).then_some(self.duration)
    }
    pub fn status(&self) -> Status {
        match &self.art {
            Some(Art::Failed(msg)) => Status::Failed(msg),
            Some(Art::Source) => Status::Source,
            None if self.kind != Kind::Table => Status::Pending,
            _ => Status::Ready,
        }
    }
    pub fn request(&self) -> Request {
        Request {
            id: self.id,
            kind: self.kind,
            src: self.src.clone(),
            mode: self.mode,
            metrics: self.metrics,
            table: self.in_table() && self.kind != Kind::Picture,
        }
    }

    pub(crate) fn reset(&mut self, id: MediaId) {
        self.id = id;
        self.art = None;
        self.fingerprint = None;
        self.duration = 0;
        self.size = self.kind.is_picture().then(|| Size::estimate(self.mode));
        if let Some(cell) = &mut self.cell {
            cell.fitted = None;
        }
    }
    /// Update a detached occurrence for a preview without relaying out the document.
    pub fn apply(&mut self, update: &Update) -> bool {
        if self.id != update.id() || self.status() != Status::Pending {
            return false;
        }
        let mut changed = false;
        if let Some(ms) = update.duration
            && self.duration != ms
        {
            self.duration = ms;
            changed = true;
        }
        if update.size.is_some() && self.size != update.size {
            self.size = update.size;
            changed = true;
        }
        if update.art.is_some() {
            self.art = update.art.clone();
            self.fingerprint = update.fingerprint;
            changed = true;
        }
        changed
    }
    pub(crate) fn release(&mut self) {
        self.size = match &self.art {
            Some(Art::Image(_, w, h)) => Some(Size::Pixels(*w, *h)),
            Some(Art::Text(lines)) => lines
                .first()
                .map(|line| Size::Cells(line.width(), lines.len())),
            _ => return,
        };
        self.art = None;
        if let Some(cell) = &mut self.cell {
            cell.fitted = None;
        }
    }
    /// The original raster, not the fitted table thumbnail.
    pub fn viewer(&self) -> Option<crate::preview::Viewer> {
        if let Some(Art::Image(t, w, h)) = &self.art {
            Some(crate::preview::Viewer::graphic(t.clone(), *w, *h))
        } else {
            None
        }
    }
    pub fn text(&self) -> Option<&Lines> {
        if let Some(Art::Text(lines)) = &self.art {
            Some(lines)
        } else {
            None
        }
    }
    pub(crate) fn export_png(&self) -> std::io::Result<Vec<u8>> {
        if let Some(Art::Image(texture, ..)) = &self.art {
            return texture.png();
        }
        if self.kind != Kind::Picture
            && let Output::Png(data, ..) =
                self.kind
                    .render(&self.src, true, self.in_table(), self.metrics, &|_, _| {})
        {
            return Ok(data);
        }
        Err(std::io::Error::other("PNG unavailable"))
    }
}
