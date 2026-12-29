#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    Gif,
    Video,
}

pub fn motion(src: &str) -> Option<Motion> {
    let path = src.split(['?', '#']).next()?;
    let decoded = percent_encoding::percent_decode_str(path)
        .decode_utf8()
        .ok()?;
    match decoded.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
        "gif" => Some(Motion::Gif),
        "mp4" | "m4v" | "mov" | "webm" | "mkv" | "avi" | "3gp" => Some(Motion::Video),
        _ => None,
    }
}

pub fn time(ms: u64) -> String {
    let s = ms / 1000;
    format!("{:02}:{:02}", s / 60, s % 60)
}
