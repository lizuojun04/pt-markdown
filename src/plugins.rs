//! Per-renderer declarative theme, icon, callout, and fenced block extensions.
use crate::{markdown::Registry, theme::StyleSet};
use ratatui::style::Color;
use serde_json::Value;

/// An immutable snapshot of the client plugin manifests. Invalid entries
/// are ignored independently. Templates cannot execute code or recurse.
#[derive(PartialEq)]
pub struct Plugins {
    pub(crate) fences: Registry,
    pub(crate) callouts: crate::markdown::Callouts,
    pub(crate) styles: StyleSet,
    pub(crate) selected: String,
}

impl Default for Plugins {
    fn default() -> Self {
        Self::new(&Value::Null, "terminal")
    }
}

impl Plugins {
    /// Accepts an array in the PUA client manifest format.
    pub fn new(manifests: &Value, selected: &str) -> Self {
        Self {
            fences: Registry::new(manifests),
            callouts: crate::markdown::Callouts::new(manifests),
            styles: StyleSet::resolve(manifests, selected),
            selected: selected.into(),
        }
    }
    pub fn theme(name: &str) -> Self {
        Self::new(&Value::Null, name)
    }
    pub fn theme_id(&self) -> &str {
        &self.selected
    }
    pub fn code_icon(&self, language: &str) -> Option<(&str, Color)> {
        self.styles
            .code
            .get(language)
            .map(|(s, c)| (s.as_str(), *c))
    }
    pub fn may_have_visual(&self, raw: &str) -> bool {
        self.fences.may_have_visual(raw)
    }
}
