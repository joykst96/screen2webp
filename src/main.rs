//! screen2webp — 화면의 한 영역을 작은 움직이는 webp로 녹화한다 (Windows).
//!
//! 용량이 작게 나오는 까닭
//!   1. 화면이 바뀐 순간에만 프레임을 남긴다. 그대로인 동안은 앞 프레임의 길이만 늘어난다.
//!   2. 프레임마다 찍은 시각을 적어 두고 그 간격을 프레임 길이로 쓴다(프레임 속도가 고정이 아니다).
//!   3. 같은 자리를 픽셀 그대로 찍기 때문에 배경이 완전히 같아서, webp가 바뀐 부분만 저장한다(minimize_size).
#![windows_subsystem = "windows"] // 터미널 창을 띄우지 않는다(녹화에 찍히지 않게). 터미널에서 띄웠으면 그 터미널에 글자를 찍는다

mod capture;
mod encode;
mod geom;
mod lang;
mod pick;
mod prefs;
mod settings;
mod tray;
mod ui;
mod win;

use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::Arc;

use clap::{CommandFactory, FromArgMatches, Parser};

use geom::Rect;
use settings::Settings;

// 옵션마다의 안내 글자 · 값의 이름 · 안내의 틀은 여기 적지 않는다. lang.rs에 두 언어로 있고(lang::ARGS 등),
// command()가 지금 언어의 것을 입힌다. 옵션을 더하면 lang::ARGS에도 더한다(시험이 본다).
// 주석을 `///`로 달면 clap이 그것을 안내 글자로 읽으니 `//`로 단다
#[derive(Parser)]
#[command(name = "screen2webp", disable_help_flag = true)]
struct Args {
    // 저장할 파일이나 폴더
    out: Option<PathBuf>,
    #[arg(long)]
    image: bool,
    #[arg(long, allow_hyphen_values = true)]
    region: Option<String>,
    #[arg(long)]
    last: bool,
    #[arg(long, default_value_t = 0.0)]
    seconds: f64,
    #[arg(long, default_value = "F9")]
    key: String,
    #[arg(long, default_value_t = 8.0)]
    fps: f64,
    #[arg(long, default_value_t = 920)]
    max_width: u32,
    #[arg(long, default_value_t = 78.0)]
    quality: f32,
    #[arg(long, default_value_t = 0.8)]
    lead: f64,
    #[arg(long, default_value_t = 2.5)]
    tail: f64,
    #[arg(long, default_value_t = 0.0)]
    max_still: f64,
    #[arg(long)]
    no_cursor: bool,
    #[arg(long)]
    no_clicks: bool,
    #[arg(long)]
    frames: bool,
    #[arg(long)]
    no_ui: bool,
    #[arg(long)]
    no_open: bool,
    #[arg(long)]
    settings: bool,
    #[arg(long)]
    tray: bool,
    #[arg(long, short, action = clap::ArgAction::Help)]
    help: Option<bool>,
    // 아래 셋은 시험용(안내에 나오지 않는다)
    #[arg(long, hide = true)]
    encode_frames: Option<PathBuf>,
    #[arg(long, hide = true, default_value_t = 0)]
    jobs: usize,
    #[arg(long, hide = true)]
    grab_png: Option<PathBuf>,
}

/// 명령줄 정의에 지금 언어의 글자(안내의 틀 · 옵션마다의 안내 · 값의 이름)를 입힌다
fn command() -> clap::Command {
    Args::command().about(lang::about()).help_template(lang::help_template()).mut_args(|a| {
        let id = a.get_id().as_str().to_string();
        let Some((_, value, help)) = lang::ARGS.iter().find(|t| t.0 == id) else { return a };
        let a = a.help(lang::of(*help)).help_heading(if id == "out" { lang::heading_out() } else { lang::heading_options() });
        if value[0].is_empty() {
            a
        } else {
            a.value_name(lang::of(*value))
        }
    })
}

pub(crate) fn say(s: &str) {
    let mut o = std::io::stdout();
    let _ = writeln!(o, "{s}");
    let _ = o.flush();
}

/// 지난번에 고른 영역을 적어 두는 파일
fn state_path() -> PathBuf {
    PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join(".screen2webp.json")
}

fn load_last() -> Option<Rect> {
    let s = std::fs::read_to_string(state_path()).ok()?;
    let body = s.split_once("\"region\"")?.1;
    let inner = body.split_once('[')?.1.split_once(']')?.0;
    parse_region(inner)
}

/// 지난번에 고르는 화면에서 고른 프레임 수
fn load_fps() -> Option<f64> {
    parse_fps(&std::fs::read_to_string(state_path()).ok()?)
}

fn parse_fps(s: &str) -> Option<f64> {
    let body = s.split_once("\"fps\"")?.1.split_once(':')?.1;
    let v: f64 = body.split([',', '}']).next()?.trim().parse().ok()?;
    (v > 0.0 && v <= 60.0).then_some(v)
}

fn save_last(r: &Rect, fps: Option<f64>) {
    let fps = fps.map_or(String::new(), |f| format!(", \"fps\": {f}"));
    let _ = std::fs::write(state_path(), format!("{{\"region\": [{}, {}, {}, {}]{fps}}}", r.x, r.y, r.w, r.h));
}

fn parse_region(s: &str) -> Option<Rect> {
    let v: Vec<i32> = s.split(',').map(|p| p.trim().parse().ok()).collect::<Option<_>>()?;
    (v.len() == 4).then(|| Rect::new(v[0], v[1], v[2], v[3]))
}

/// 저장할 파일. 받은 것이 파일 이름(.webp, 이미지는 .png도)이면 그대로, 아니면 폴더로 보고 그 안에 날짜 · 시각으로 이름을 짓는다
/// 받은 것이 없으면 환경설정의 폴더(이미지 · 동영상 따로, 정하지 않았으면 사진\screen2webp)
fn out_path(given: Option<&PathBuf>, image: bool, set: &Settings) -> PathBuf {
    let out = given.cloned().unwrap_or_else(|| set.dir(image));
    if out.extension().is_some_and(|e| e.eq_ignore_ascii_case("webp") || (image && e.eq_ignore_ascii_case("png"))) {
        out
    } else {
        out.join(format!("{}-{}.webp", if image { "img" } else { "rec" }, win::stamp()))
    }
}

/// 끝난 뒤 탐색기로 저장한 폴더를 여는가: 환경설정에서 켜 둔 쪽만(이미지 · 동영상 따로), --no-open을 주면 늘 열지 않는다
fn opens(no_open: bool, image: bool, set: &Settings) -> bool {
    !no_open && set.open(image)
}

/// fps_given: --fps를 명령줄에 직접 주었는가(주었으면 고르는 화면이 지난번 값 대신 그 값에서 시작한다)
fn run(a: Args, fps_given: bool) -> Result<(), String> {
    if !(a.fps > 0.0) {
        return Err(lang::err_fps().into());
    }
    if a.settings {
        return prefs::show().map(|_| ());
    }
    if a.tray {
        return tray::run();
    }
    let opts = encode::Options { quality: a.quality, max_width: a.max_width, lead: a.lead, tail: a.tail, max_still: a.max_still, dump: None, jobs: a.jobs };
    let report = |info: &encode::Info| say(&format!("{}\n{}", info.path.display(), lang::video_summary(info.seconds, info.frames, info.size.0, info.size.1, info.kb)));

    if let Some(dir) = &a.encode_frames {
        let rec = encode::load_frames(dir, 0.0)?;
        let t = std::time::Instant::now();
        let info = encode::save(&rec, &out_path(a.out.as_ref(), false, &Settings::load()), &opts, &AtomicUsize::new(0), &AtomicBool::new(false))?;
        say(&lang::encoded_in(t.elapsed().as_secs_f64()));
        report(&info);
        return Ok(());
    }

    let mons = win::monitors();
    // 프레임 수: 고르는 화면에서는 거기서 고른 값(다음에 띄울 때를 위해 적어 둔다),
    // --region · --last는 명령줄의 값만 쓴다(적어 둔 값에 따라 스크립트의 결과가 달라지면 안 된다)
    let (mut fps, mut picked_fps) = (a.fps, load_fps());
    // 이미지 한 장인가: --image를 주었거나(고르는 화면이 이미지를 고른 채로 뜬다), 고르는 화면의 위쪽 띠에서 이미지를 골랐거나
    let mut image = a.image;
    let asked = if let Some(s) = &a.region {
        parse_region(s).ok_or(lang::err_region_arg())?
    } else if a.last {
        load_last().ok_or(lang::err_no_last())?
    } else {
        // 상주하기로 해 두었으면, 고르는 화면을 띄울 때 상주 프로그램도 돌고 있게 한다
        tray::ensure(&Settings::load());
        let first = if fps_given { a.fps } else { picked_fps.unwrap_or(a.fps) };
        loop {
            match pick::pick(&mons, load_last().and_then(|r| geom::clip_region(&r, &mons)), first, image) {
                pick::Pick::Region(p) => {
                    // 이미지는 프레임 수를 고르는 단계가 없다 — 적어 둔 값을 건드리지 않는다
                    if !p.image {
                        (fps, picked_fps) = (p.fps, Some(p.fps));
                    }
                    image = p.image;
                    break p.region;
                }
                // 위쪽 띠의 설정 단추: 환경설정 창을 닫으면 고르는 화면으로 돌아온다
                pick::Pick::Settings(kind_image) => {
                    image = kind_image;
                    prefs::show()?;
                }
                pick::Pick::Cancel => {
                    say(lang::cancelled());
                    return Ok(());
                }
            }
        }
    };
    let region = geom::clip_region(&asked, &mons).ok_or_else(|| lang::err_off_screen(asked.w, asked.h, asked.x, asked.y, if a.last { lang::off_screen_last() } else { "" }))?;
    if region != asked {
        say(lang::cropped());
    }

    if let Some(p) = &a.grab_png {
        let rgb = capture::grab_once(region)?;
        return image::save_buffer(p, &rgb, region.w as u32, region.h as u32, image::ExtendedColorType::Rgb8).map_err(|e| e.to_string());
    }
    save_last(&region, picked_fps);
    // 고르는 화면에서 환경설정을 바꿨을 수 있다 — 고른 뒤에 읽는다
    let set = Settings::load();
    let out = out_path(a.out.as_ref(), image, &set);

    if image {
        say(&lang::region(region.w, region.h, region.x, region.y));
        let (w, h) = (region.w as u32, region.h as u32);
        let rgb = capture::grab_once(region)?;
        // 누르는 데 1초쯤 걸릴 수 있다(전체 화면) — 바로 붙여 넣을 수 있게 클립보드부터 채운다
        let copied = win::copy_image(&rgb, w, h);
        let info = encode::save_image(&rgb, w, h, &out)?;
        say(&format!("{}\n{}", info.path.display(), lang::image_summary(info.size.0, info.size.1, info.kb, if copied { lang::copied() } else { "" })));
        if !copied {
            say(lang::clipboard_failed());
        }
        if opens(a.no_open, true, &set) {
            win::reveal(&info.path);
        }
        return Ok(());
    }

    let opts = encode::Options { dump: a.frames.then(|| out.with_file_name(format!("{}-frames", out.file_stem().unwrap_or_default().to_string_lossy()))), ..opts };
    // 그려 넣는 커서의 크기는 영역이 있는 모니터의 배율을 따른다
    let scale = geom::home_monitor(&region, &mons).map_or(1.0, |m| m.scale);
    let cap = capture::Options { region, fps, cursor: !a.no_cursor, clicks: !a.no_clicks, scale };
    say(&lang::region_stop(region.w, region.h, region.x, region.y, &a.key.to_uppercase()));

    let (info, missed) = if a.no_ui {
        if !(a.seconds > 0.0) {
            return Err(lang::err_no_ui().into());
        }
        let shared = Arc::new(capture::Shared::default());
        let s2 = shared.clone();
        let secs = a.seconds;
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs_f64(secs));
            s2.stop.store(true, Relaxed);
        });
        let rec = capture::run(&cap, &shared)?;
        (encode::save(&rec, &out, &opts, &AtomicUsize::new(0), &AtomicBool::new(false))?, rec.missed)
    } else {
        match ui::record(cap, &a.key, a.seconds, &mons, out.clone(), opts)? {
            Some(v) => v,
            None => {
                say(lang::cancelled());
                return Ok(());
            }
        }
    };
    if missed > 0 {
        say(&lang::missed(missed));
    }
    report(&info);
    if opens(a.no_open, false, &set) {
        win::reveal(&info.path);
    }
    Ok(())
}

fn main() {
    win::dpi_aware();
    let console = win::attach_console();
    let fail = |msg: &str| {
        // 창 없이 띄웠으면(더블클릭 · 바로가기) 터미널이 없어 오류가 안 보인다 — 창으로 알린다
        if console {
            let _ = writeln!(std::io::stderr(), "{msg}");
        } else {
            win::message_box(msg);
        }
    };
    let parsed = command().try_get_matches().and_then(|m| {
        let fps_given = m.value_source("fps") == Some(clap::parser::ValueSource::CommandLine);
        Args::from_arg_matches(&m).map(|a| (a, fps_given))
    });
    let (args, fps_given) = match parsed {
        Ok(v) => v,
        Err(e) => {
            let help = !e.use_stderr();
            if help && console {
                say(&e.to_string());
            } else {
                fail(&e.to_string());
            }
            std::process::exit(if help { 0 } else { 2 });
        }
    };
    let code = match std::panic::catch_unwind(|| run(args, fps_given)) {
        Ok(Ok(())) => 0,
        Ok(Err(msg)) => {
            fail(&msg);
            1
        }
        Err(_) => {
            fail(lang::err_panic());
            101
        }
    };
    std::process::exit(code);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn out_paths() {
        let p = |s: &str, image| out_path(Some(&PathBuf::from(s)), image, &Settings::default());
        assert_eq!(p("a.webp", false), PathBuf::from("a.webp"));
        assert_eq!(p("a.WEBP", true), PathBuf::from("a.WEBP"));
        assert_eq!(p("a.png", true), PathBuf::from("a.png"));
        // 녹화는 webp뿐이다 — .png는 폴더로 본다(예전 그대로)
        let rec = p("a.png", false);
        assert_eq!(rec.parent(), Some(std::path::Path::new("a.png")));
        assert!(rec.file_name().unwrap().to_string_lossy().starts_with("rec-"));
        let img = p("shots", true);
        assert_eq!(img.parent(), Some(std::path::Path::new("shots")));
        let name = img.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.starts_with("img-") && name.ends_with(".webp"), "{name}");
        // 저장할 곳을 주지 않으면 환경설정의 폴더(이미지 · 동영상 따로), 정하지 않은 쪽은 기본 폴더
        let set = Settings { image_dir: r"D:\shots".into(), ..Settings::default() };
        assert_eq!(out_path(None, true, &set).parent(), Some(std::path::Path::new(r"D:\shots")));
        assert_eq!(out_path(None, false, &set).parent(), Some(settings::default_dir().as_path()));
        // 저장할 곳을 주면 환경설정을 따르지 않는다
        assert_eq!(out_path(Some(&PathBuf::from("a.webp")), true, &set), PathBuf::from("a.webp"));
    }

    #[test]
    fn opens_folder() {
        // 켜 둔 쪽만 연다(이미지 · 동영상 따로). 설정 파일이 없으면 둘 다 연다(예전 그대로)
        let set = Settings::default();
        assert!(opens(false, true, &set) && opens(false, false, &set));
        let set = Settings { open_image: false, ..Settings::default() };
        assert!(!opens(false, true, &set) && opens(false, false, &set));
        let set = Settings { open_video: false, ..Settings::default() };
        assert!(opens(false, true, &set) && !opens(false, false, &set));
        // --no-open을 주면 켜 두었어도 열지 않는다
        assert!(!opens(true, true, &Settings::default()) && !opens(true, false, &Settings::default()));
    }

    #[test]
    fn every_option_has_help_in_both_languages() {
        // 옵션과 lang::ARGS가 하나씩, 같은 차례로 맞는다(옵션을 더하고 안내를 빠뜨리면 여기서 걸린다)
        let ids: Vec<String> = Args::command().get_arguments().map(|a| a.get_id().as_str().to_string()).collect();
        let texts: Vec<&str> = lang::ARGS.iter().map(|t| t.0).collect();
        assert_eq!(ids, texts);
        for l in [lang::Lang::Ko, lang::Lang::En] {
            let cmd = lang::with(l, command);
            for a in cmd.get_arguments() {
                assert!(a.get_help().is_some_and(|h| !h.to_string().is_empty()), "{l:?} {}", a.get_id());
                assert!(a.get_help_heading().is_some(), "{l:?} {}", a.get_id());
            }
        }
    }

    #[test]
    fn help_follows_language() {
        let help = |l| lang::with(l, || command().render_help().to_string());
        let ko = help(lang::Lang::Ko);
        assert!(ko.contains("쓰는 법: screen2webp [OPTIONS] [OUT]") && ko.contains("\n저장할 곳:\n  [OUT]  저장할 파일") && ko.contains("--seconds <초> ") && ko.contains("\n예:\n"), "{ko}");
        let en = help(lang::Lang::En);
        assert!(en.contains("Usage: screen2webp [OPTIONS] [OUT]") && en.contains("\nOutput:\n  [OUT]  File") && en.contains("--seconds <SEC> ") && en.contains("\nExamples:\n"), "{en}");
        // 영어 안내에는 한글이 없다. 숨긴 옵션의 값 이름도(오류 문구에 나온다)
        let hangul = |s: &str| s.chars().any(|c| ('\u{AC00}'..='\u{D7A3}').contains(&c));
        assert!(!hangul(&en), "{en}");
        let err = lang::with(lang::Lang::En, || command().try_get_matches_from(["screen2webp", "--encode-frames"]).unwrap_err().to_string());
        assert!(err.contains("<DIR>") && !hangul(&err), "{err}");
    }
}
