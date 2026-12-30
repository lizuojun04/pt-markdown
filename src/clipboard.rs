//! Construct copy payloads. Only the caller can resolve a file or access a clipboard.
use crate::{Diagram, Kind, Motion, preview::Viewer};
use std::io;

/// Key bindings are chosen by the application.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyAction {
    Original,
    Source,
    Frame,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Payload<'a> {
    Text(&'a str),
    /// Resolve on the owning host. For video, keep a local file reference.
    Original {
        target: &'a str,
        motion: Option<Motion>,
    },
    Png(Vec<u8>),
}

impl Diagram {
    /// Supply the active viewer for a zoomed region or an animation frame.
    /// For an external path, use the application's resolver before copying.
    pub fn copy(&self, action: CopyAction, frame: Option<&Viewer>) -> io::Result<Payload<'_>> {
        if action == CopyAction::Source || self.kind() == Kind::Table {
            return Ok(Payload::Text(self.source()));
        }
        if self.kind().is_picture()
            && action == CopyAction::Frame
            && let Some(frame) = frame
        {
            return frame.png().map(Payload::Png);
        }
        if self.kind() == Kind::Picture {
            if action == CopyAction::Original {
                return Ok(Payload::Original {
                    target: self.source(),
                    motion: crate::motion(self.source()),
                });
            }
            if crate::motion(self.source()).is_some() {
                return Err(io::Error::other("current frame required"));
            }
        }
        self.export_png().map(Payload::Png)
    }
}
