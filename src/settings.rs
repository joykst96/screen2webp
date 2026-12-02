//! 환경설정: 저장할 폴더(이미지 · 동영상), 끝난 뒤 폴더 열기(이미지 · 동영상), 백그라운드 상주, 상주 중의 단축키.
//! 지난 영역 파일(`~/.screen2webp.json`)과 따로 둔다 — 그 파일은 찍을 때마다 통째로 다시 쓰는 값이고, 이쪽은 사용자가 정한 값이다.
use std::path::PathBuf;

use serde_json::{json, Value};

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// 이미지를 저장할 폴더. 비어 있으면 기본(사진\screen2webp)
    pub image_dir: String,
    /// 동영상을 저장할 폴더. 비어 있으면 기본(사진\screen2webp)
    pub video_dir: String,
    /// 백그라운드에 상주(트레이 아이콘 · 단축키)
    pub tray: bool,
    /// 상주 중에 동영상 고르는 화면을 띄우는 단축키("ctrl+shift+f9" 꼴, 비어 있으면 없음)
    pub key_video: String,
    /// 상주 중에 이미지 고르는 화면을 띄우는 단축키
    pub key_image: String,
    /// 이미지를 찍은 뒤 저장한 폴더를 탐색기로 연다
    pub open_image: bool,
    /// 녹화가 끝난 뒤 저장한 폴더를 탐색기로 연다
    pub open_video: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { image_dir: String::new(), video_dir: String::new(), tray: false, key_video: "ctrl+shift+f9".into(), key_image: "ctrl+shift+f10".into(), open_image: true, open_video: true }
    }
}

fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default())
}

/// 설정 파일. 시험은 SCREEN2WEBP_SETTINGS로 다른 파일을 쓴다(사용자의 설정을 건드리지 않게)
pub fn path() -> PathBuf {
    std::env::var_os("SCREEN2WEBP_SETTINGS").map(PathBuf::from).unwrap_or_else(|| home().join(".screen2webp-settings.json"))
}

/// 저장 폴더를 정하지 않았을 때의 폴더
pub fn default_dir() -> PathBuf {
    home().join("Pictures").join("screen2webp")
}

impl Settings {
    /// 저장할 폴더(정하지 않았으면 기본)
    pub fn dir(&self, image: bool) -> PathBuf {
        let d = if image { &self.image_dir } else { &self.video_dir };
        if d.trim().is_empty() {
            default_dir()
        } else {
            PathBuf::from(d)
        }
    }

    /// 끝난 뒤 저장한 폴더를 탐색기로 여는가
    pub fn open(&self, image: bool) -> bool {
        if image {
            self.open_image
        } else {
            self.open_video
        }
    }

    /// 파일의 글자에서 읽는다. 없는 값 · 모양이 다른 값은 기본값으로 둔다
    pub fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        let Ok(v) = serde_json::from_str::<Value>(text) else { return s };
        let str_of = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
        if let Some(x) = str_of("image_dir") {
            s.image_dir = x;
        }
        if let Some(x) = str_of("video_dir") {
            s.video_dir = x;
        }
        if let Some(x) = v.get("tray").and_then(Value::as_bool) {
            s.tray = x;
        }
        if let Some(x) = str_of("key_video") {
            s.key_video = x;
        }
        if let Some(x) = str_of("key_image") {
            s.key_image = x;
        }
        if let Some(x) = v.get("open_image").and_then(Value::as_bool) {
            s.open_image = x;
        }
        if let Some(x) = v.get("open_video").and_then(Value::as_bool) {
            s.open_video = x;
        }
        s
    }

    pub fn to_json(&self) -> String {
        let v = json!({ "image_dir": self.image_dir, "video_dir": self.video_dir, "tray": self.tray, "key_video": self.key_video, "key_image": self.key_image, "open_image": self.open_image, "open_video": self.open_video });
        serde_json::to_string_pretty(&v).unwrap_or_default()
    }

    pub fn load() -> Settings {
        std::fs::read_to_string(path()).map_or_else(|_| Settings::default(), |t| Settings::parse(&t))
    }

    pub fn save(&self) -> Result<(), String> {
        let p = path();
        std::fs::write(&p, self.to_json()).map_err(|e| format!("설정을 저장하지 못했습니다. {}: {e}", p.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let s = Settings { image_dir: r"D:\그림\캡처".into(), video_dir: r#"C:\a "b"\c"#.into(), tray: true, key_video: "alt+f8".into(), key_image: String::new(), open_image: false, open_video: true };
        assert_eq!(Settings::parse(&s.to_json()), s);
    }

    #[test]
    fn missing_and_broken() {
        assert_eq!(Settings::parse(""), Settings::default());
        assert_eq!(Settings::parse("{"), Settings::default());
        // 있는 값만 읽고 나머지는 기본값. 모양이 다른 값(글자 자리에 숫자)은 버린다
        let s = Settings::parse(r#"{"tray": true, "image_dir": 3, "key_image": "ctrl+f1"}"#);
        assert_eq!(s, Settings { tray: true, key_image: "ctrl+f1".into(), ..Settings::default() });
        // 예전 설정 파일에는 폴더 열기 값이 없다 — 예전처럼 연다
        assert!(s.open(true) && s.open(false));
        let s = Settings::parse(r#"{"open_image": false, "open_video": "no"}"#);
        assert!(!s.open(true) && s.open(false));
    }

    #[test]
    fn dirs() {
        let s = Settings { image_dir: r"D:\shots".into(), video_dir: "  ".into(), ..Settings::default() };
        assert_eq!(s.dir(true), PathBuf::from(r"D:\shots"));
        assert_eq!(s.dir(false), default_dir());
    }
}
