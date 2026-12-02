//! 환경설정: 저장할 폴더(이미지 · 동영상), 끝난 뒤 폴더 열기(이미지 · 동영상), 백그라운드 상주, 상주 중의 단축키.
//! 지난 영역 파일(`~/.screen2webp.json`)과 따로 둔다 — 그 파일은 찍을 때마다 통째로 다시 쓰는 값이고, 이쪽은 사용자가 정한 값이다.
use std::path::PathBuf;

use serde_json::{json, Value};

use crate::lang;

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

/// 설정 파일의 글자에서 언어 값(`"lang"`: "auto" · "ko" · "en")을 읽는다. 없거나 글자가 아니면 None.
/// 환경설정 창에는 언어를 고르는 줄이 없다 — 파일에 손으로 적는 값이라 Settings에 두지 않고 따로 읽는다(lang.rs가 쓴다)
pub fn lang_value(text: &str) -> Option<String> {
    serde_json::from_str::<Value>(text).ok()?.get("lang")?.as_str().map(str::to_string)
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

    fn value(&self) -> Value {
        json!({ "image_dir": self.image_dir, "video_dir": self.video_dir, "tray": self.tray, "key_video": self.key_video, "key_image": self.key_image, "open_image": self.open_image, "open_video": self.open_video })
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(&self.value()).unwrap_or_default()
    }

    /// 파일에 적혀 있던 언어 값(kept_lang)을 그대로 다시 적은 것
    fn to_json_with(&self, kept_lang: &str) -> String {
        let mut v = self.value();
        v["lang"] = json!(kept_lang);
        serde_json::to_string_pretty(&v).unwrap_or_default()
    }

    pub fn load() -> Settings {
        std::fs::read_to_string(path()).map_or_else(|_| Settings::default(), |t| Settings::parse(&t))
    }

    pub fn save(&self) -> Result<(), String> {
        self.save_to(&path())
    }

    fn save_to(&self, p: &std::path::Path) -> Result<(), String> {
        // 환경설정 창에 없는 값(언어)은 파일에 적혀 있던 대로 둔다 — 창에서 저장한다고 지워지면 안 된다
        let kept = std::fs::read_to_string(p).ok().and_then(|t| lang_value(&t));
        let text = kept.map_or_else(|| self.to_json(), |l| self.to_json_with(&l));
        std::fs::write(p, text).map_err(|e| lang::err_save_settings(p.display(), e))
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

    #[test]
    fn language_value() {
        assert_eq!(lang_value(r#"{"lang": "en", "tray": true}"#).as_deref(), Some("en"));
        assert_eq!(lang_value(r#"{"lang": "auto"}"#).as_deref(), Some("auto"));
        assert_eq!(lang_value(r#"{"tray": true}"#), None);
        assert_eq!(lang_value(r#"{"lang": 3}"#), None);
        assert_eq!(lang_value("{"), None);
        // 언어 값이 있어도 다른 값은 그대로 읽는다
        assert_eq!(Settings::parse(r#"{"lang": "en", "tray": true}"#), Settings { tray: true, ..Settings::default() });
        // 언어 값은 저장할 때 적혀 있던 것만 다시 적는다 — 없던 파일에는 생기지 않는다
        let s = Settings::default();
        assert!(!s.to_json().contains("lang"));
        assert_eq!(lang_value(&s.to_json_with("en")).as_deref(), Some("en"));
        assert_eq!(Settings::parse(&s.to_json_with("en")), s);
    }

    #[test]
    fn saving_keeps_language_value() {
        // 환경설정 창에서 저장해도 파일에 손으로 적어 둔 언어 값이 남는다
        let p = std::env::temp_dir().join(format!("screen2webp-test-{}-settings.json", std::process::id()));
        std::fs::write(&p, r#"{"lang": "en", "tray": false}"#).unwrap();
        let s = Settings { tray: true, key_image: "ctrl+f7".into(), ..Settings::default() };
        s.save_to(&p).unwrap();
        let text = std::fs::read_to_string(&p).unwrap();
        assert_eq!(lang_value(&text).as_deref(), Some("en"));
        assert_eq!(Settings::parse(&text), s);
        // 언어 값이 없던 파일에는 생기지 않는다
        std::fs::write(&p, "{}").unwrap();
        s.save_to(&p).unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), s.to_json());
        let _ = std::fs::remove_file(&p);
        // 못 쓰면 문구 하나로 알린다
        let bad = std::env::temp_dir().join("screen2webp-no-such-dir").join("x.json");
        assert!(s.save_to(&bad).unwrap_err().starts_with("설정을 저장하지 못했습니다. "));
    }
}
