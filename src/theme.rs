use ratatui::prelude::*;

mod plugins;
pub(crate) use plugins::{StyleSet, explicit_color, plugin_text};

// Terminal theme.
pub const NIGHT_ACCENT: Color = Color::Rgb(122, 162, 247);
pub const SAPPHIRE: Color = Color::from_u32(0x52bdff);
pub const SKY: Color = Color::from_u32(0x00e5ff);
pub const IMAGE_TITLE: Color = Color::from_u32(0x00bcd4);
pub const AQUA: Color = Color::from_u32(0x24dcd4);
pub const TEAL: Color = Color::from_u32(0x45e3d8);
pub const MINT: Color = Color::from_u32(0x37ddb1);
pub const GREEN: Color = Color::from_u32(0x1ac79c);

pub const PEACH: Color = Color::from_u32(0xff9452);
pub const CORAL: Color = Color::from_u32(0xff646a);

pub const TEXT: Color = Color::from_u32(0xf5f9fc);
pub const SUBTEXT1: Color = Color::from_u32(0xc4d6e2);
pub const SUBTEXT0: Color = Color::from_u32(0x8ca6b8);
pub const OVERLAY1: Color = Color::from_u32(0x60859c);
pub const TABLE_RULE: Color = Color::from_u32(0x47667b);

// Only text cells use indexed colors as semantic slots. Kitty anchors
// carry image IDs in the same field and bypass color resolution.
pub const H1: Color = Color::Indexed(0);
pub const H2: Color = Color::Indexed(1);
pub const H3: Color = Color::Indexed(2);
pub const H4: Color = Color::Indexed(3);
pub const H5: Color = Color::Indexed(4);
pub const H6: Color = Color::Indexed(5);
pub const STRONG: Color = Color::Indexed(6);
pub const INLINE_CODE: Color = Color::Indexed(7);
pub const WEB_LINK: Color = Color::Indexed(8);
pub const FILE_LINK: Color = Color::Indexed(9);
pub const PICTURE: Color = Color::Indexed(10);
pub const LIST_MARKER: Color = Color::Indexed(11);
pub const TASK_DONE: Color = Color::Indexed(12);

// An explicit icon RGB may coincide with a foreground recolored by the base
// theme or the selected theme. Reserve slots only for those collisions.
const ICON_BASE: u8 = 13;
const ICON_RGB: &[Color] = &[
    TEXT,
    SUBTEXT1,
    SUBTEXT0,
    OVERLAY1,
    TABLE_RULE,
    SAPPHIRE,
    SKY,
    IMAGE_TITLE,
    AQUA,
    TEAL,
    MINT,
    GREEN,
    PEACH,
    CORAL,
    NIGHT_ACCENT,
];

fn icon_color(color: Color) -> Color {
    match ICON_RGB.iter().position(|&rgb| color == rgb) {
        Some(i) => Color::Indexed(ICON_BASE + i as u8),
        None => color,
    }
}

fn foreground(color: Color, is_tide: bool) -> Color {
    let (base, rgb) = match color {
        H1 => (SKY, 0xc0d9ff),
        H2 => (SKY, 0x95bffa),
        H3 => (SAPPHIRE, 0xe08ba0),
        H4 => (TEAL, 0xa8c8df),
        H5 => (SUBTEXT1, 0x94adca),
        H6 => (SUBTEXT0, 0x8ea7b8),
        STRONG => (Color::Reset, 0x74d6c1),
        INLINE_CODE => (AQUA, 0x22b0bf),
        WEB_LINK => (SAPPHIRE, 0x99c7fc),
        FILE_LINK => (SAPPHIRE, 0x85d6d0),
        PICTURE => (SAPPHIRE, 0xc6b6ef),
        LIST_MARKER => (AQUA, 0x84deaf),
        TASK_DONE => return MINT,
        _ if is_tide => return tide(terminal(color)),
        _ => return color,
    };
    if is_tide { Color::from_u32(rgb) } else { base }
}

fn terminal(color: Color) -> Color {
    match color {
        Color::Reset => TEXT,
        Color::DarkGray => OVERLAY1,
        Color::Gray => SUBTEXT0,
        Color::Cyan => AQUA,
        Color::LightBlue | Color::Blue => SAPPHIRE,
        Color::LightGreen => MINT,
        Color::Green => GREEN,
        Color::LightYellow | Color::Yellow => PEACH,
        Color::LightRed | Color::Red => CORAL,
        other => other,
    }
}

fn tide(color: Color) -> Color {
    Color::from_u32(match color {
        TEXT => 0xcddae4,
        SUBTEXT1 => 0xb8ccdc,
        SUBTEXT0 => 0x89a1b6,
        OVERLAY1 => 0x607d92,
        TABLE_RULE => 0x415f73,
        SAPPHIRE => 0x83b5eb,
        SKY => 0x66d8ea,
        IMAGE_TITLE => 0xc7b4f5,
        AQUA => 0x7adbc6,
        TEAL => 0x82cfca,
        MINT => 0x84deaf,
        GREEN => 0x72d5ac,
        PEACH => 0xf2bd84,
        CORAL => 0xf08c93,
        _ => return color,
    })
}

pub fn mute_row(buffer: &mut Buffer, row: Rect) {
    let row = row.intersection(buffer.area);
    if row.is_empty() {
        return;
    }
    let start = buffer.index_of(row.x, row.y);
    for cell in &mut buffer.content[start..start + row.width as usize] {
        if !matches!(cell.symbol(), " " | "▀" | crate::graphics::ANCHOR) {
            cell.modifier.insert(Modifier::DIM);
        }
    }
}

fn muted(r: u8, g: u8, b: u8, background: Color) -> Color {
    let (br, bg, bb) = match background {
        Color::Rgb(r, g, b) => (r, g, b),
        _ => (11, 15, 19),
    };
    let mix = |c: u8, base: u8| ((72 * u16::from(c) + 28 * u16::from(base)) / 100) as u8;
    Color::Rgb(mix(r, br), mix(g, bg), mix(b, bb))
}

impl crate::Plugins {
    pub fn base_theme(&self) -> &str {
        self.styles
            .theme(&self.selected)
            .map_or(&self.selected, |p| p.base)
    }
    pub fn color_override(&self, fg: Color, symbol: &str) -> Option<Color> {
        self.styles
            .theme(&self.selected)
            .and_then(|p| p.color(fg, symbol))
    }
    /// Resolve semantic colors only inside the requested rectangle.
    pub fn apply(&self, buffer: &mut Buffer, area: Rect) {
        let r = buffer.area.intersection(area);
        if r.is_empty() {
            return;
        }
        for y in r.rows() {
            let offset = buffer.index_of(y.x, y.y);
            self.apply_cells(&mut buffer.content[offset..offset + y.width as usize]);
        }
    }
    pub fn apply_cells(&self, cells: &mut [ratatui::buffer::Cell]) {
        self.apply_cells_with(cells, |_| None)
    }
    /// Resolve application-owned foreground slots in the same pass. Returning
    /// None delegates to the regular theme. Graphics always bypass this hook.
    pub fn apply_cells_with(
        &self,
        cells: &mut [ratatui::buffer::Cell],
        extra: impl Fn(Color) -> Option<Color>,
    ) {
        let theme = self.selected.as_str();
        let plugins = &self.styles;
        let plugin = plugins.theme(theme);
        let theme = plugin.map_or(theme, |t| t.base);
        let background = plugin.and_then(|t| t.background).unwrap_or(Color::Reset);
        let is_tide = theme == "tide" && plugin.is_none();
        for cell in cells {
            if is_tide && cell.fg == Color::Reset && cell.bg == Color::Reset && cell.symbol() == " "
            {
                cell.fg = tide(TEXT);
                continue;
            }
            if cell.symbol() == crate::graphics::ANCHOR
                || (cell.bg != Color::Reset && cell.symbol() == "▀")
            {
                continue;
            }
            if cell.bg == Color::Reset || theme == "plain" {
                cell.bg = background;
            }
            cell.fg = if let Some(color) = extra(cell.fg) {
                color
            } else if let Color::Indexed(index @ ICON_BASE..) = cell.fg
                && let Some(&color) = ICON_RGB.get(usize::from(index - ICON_BASE))
                && theme != "plain"
            {
                color
            } else if let Some(color) = plugin.and_then(|t| t.color(cell.fg, cell.symbol())) {
                color
            } else {
                let fg = foreground(cell.fg, theme == "tide");
                match theme {
                    "tide" => fg,
                    "night" => match fg {
                        Color::Reset => Color::Rgb(192, 202, 245),
                        Color::DarkGray => Color::Rgb(113, 124, 160),
                        other => other,
                    },
                    "plain" => Color::Reset,
                    _ => terminal(fg),
                }
            };
            if cell.modifier.contains(Modifier::DIM)
                && let Color::Rgb(r, g, b) = cell.fg
            {
                cell.modifier.remove(Modifier::DIM);
                cell.fg = muted(r, g, b, cell.bg);
            }
        }
    }
}
