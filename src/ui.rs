use std::path::PathBuf;

use crate::geom::Monitor;
use crate::{capture, encode};

pub fn record(_cap: capture::Options, _key: &str, _seconds: f64, _mons: &[Monitor], _out: PathBuf, _opts: encode::Options) -> Result<Option<(encode::Info, usize)>, String> {
    Err("아직 없음".into())
}
