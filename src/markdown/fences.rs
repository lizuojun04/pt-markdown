use super::{
    CodeCache, Lines, VisualLayout, snippets,
    template::{self, Template},
};
use crate::visual::{Kind, closed};
use pulldown_cmark::CodeBlockKind;
use serde_json::Value;
use std::{collections::HashMap, sync::Arc};

#[derive(Clone, PartialEq)]
enum Target {
    Code(Option<String>),
    Visual(Kind),
}

#[derive(Clone, PartialEq)]
struct Renderer {
    target: Target,
    template: Option<Arc<Template>>,
}

fn language(s: &str) -> bool {
    !s.is_empty() && !s.contains(|c: char| c.is_whitespace() || c.is_control())
}

impl Renderer {
    // A definition can only target a terminal renderer, never another template.
    fn parse(name: &str) -> Option<Self> {
        let target = match name {
            "table" => Target::Visual(Kind::Table),
            "code" => Target::Code(None),
            _ if name.starts_with("code:") && language(&name[5..]) => {
                Target::Code(Some(name[5..].to_owned()))
            }
            _ => Target::Visual(BUILTINS.iter().find(|(key, _)| *key == name)?.1),
        };
        Some(Self {
            target,
            template: None,
        })
    }
}

#[derive(PartialEq)]
pub(crate) struct Registry(HashMap<String, Renderer>);

const BUILTINS: [(&str, Kind); 2] = [("mermaid", Kind::Mermaid), ("math", Kind::Display)];

impl Registry {
    pub(crate) fn new(plugins: &Value) -> Self {
        let mut mapping = HashMap::from(BUILTINS.map(|(name, kind)| {
            (
                name.into(),
                Renderer {
                    target: Target::Visual(kind),
                    template: None,
                },
            )
        }));
        let markdown = plugins
            .as_array()
            .into_iter()
            .flatten()
            .map(|p| &p["markdown"]);
        let mut definitions = HashMap::new();
        for (name, data) in markdown
            .clone()
            .flat_map(|m| m["renderers"].as_object())
            .flatten()
        {
            if template::valid_name(name)
                && let Some(mut renderer) = data["target"].as_str().and_then(Renderer::parse)
                && let Some(template) = Template::parse(data)
            {
                renderer.template = Some(Arc::new(template));
                definitions.insert(name.as_str(), renderer);
            }
        }
        for (lang, name) in markdown.flat_map(|m| m["fences"].as_object()).flatten() {
            let Some(name) = name.as_str() else {
                continue;
            };
            if !language(lang) {
                continue;
            }
            let lang = lang.to_lowercase();
            if name == "code" {
                mapping.remove(&lang);
                continue;
            }
            let renderer = match name.strip_prefix("render:") {
                Some(id) => definitions.get(id).cloned(),
                None => Renderer::parse(name),
            };
            if let Some(renderer) = renderer {
                mapping.insert(lang, renderer);
            }
        }
        Self(mapping)
    }

    pub(super) fn resolve(&self, block: &CodeBlockKind<'_>, raw: &str) -> Fence {
        let lang = match block {
            CodeBlockKind::Fenced(info) => info.split_whitespace().next().unwrap_or_default(),
            CodeBlockKind::Indented => "",
        };
        let streaming = !closed(raw);
        let renderer = self.0.get(&lang.to_lowercase()).filter(|r| {
            (r.template.is_none() && matches!(r.target, Target::Code(_))) || !streaming
        });
        Fence {
            streaming,
            lang: lang.into(),
            renderer: renderer.cloned(),
        }
    }
}

pub(super) struct Fence {
    streaming: bool,
    lang: String,
    renderer: Option<Renderer>,
}

impl Fence {
    pub(super) fn render(
        self,
        source: String,
        width: usize,
        layout: &mut VisualLayout,
        cache: &mut CodeCache,
    ) -> Lines {
        let Some(renderer) = self.renderer else {
            return snippets::frame(
                source,
                &self.lang,
                width,
                cache,
                layout.renderer,
                self.streaming,
            );
        };
        let output = renderer.template.map(|template| template.expand(&source));
        match renderer.target {
            Target::Visual(kind) => {
                let native = BUILTINS
                    .iter()
                    .any(|&(name, target)| target == kind && name.eq_ignore_ascii_case(&self.lang));
                let mark = if native && output.is_none() {
                    layout.add(source, kind)
                } else {
                    layout.add_fence(source, output, kind)
                };
                vec![mark.into()]
            }
            Target::Code(alias) => {
                let syntax = alias.as_deref().unwrap_or(&self.lang);
                let Some(output) = output else {
                    return snippets::frame(
                        source,
                        syntax,
                        width,
                        cache,
                        layout.renderer,
                        self.streaming,
                    );
                };
                let index = cache.snippets.len();
                let lines = snippets::frame(
                    output,
                    syntax,
                    width,
                    cache,
                    layout.renderer,
                    self.streaming,
                );
                if let Some(snippet) = cache.snippets.get_mut(index) {
                    snippet.source = source.into();
                }
                lines
            }
        }
    }
}

impl Registry {
    pub(crate) fn may_have_visual(&self, raw: &str) -> bool {
        let t = raw.trim_start();
        if !(t.starts_with("~~~") || t.starts_with("```")) {
            return true;
        }
        let lang = t
            .lines()
            .next()
            .unwrap()
            .trim_start_matches(['~', '`'])
            .split_whitespace()
            .next()
            .unwrap_or("");
        self.0
            .get(&lang.to_lowercase())
            .is_some_and(|r| matches!(r.target, Target::Visual(_)))
    }
}
