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

const HELP: &str = "\
{about}

쓰는 법: {usage}

{all-args}

예:
  screen2webp                                   동영상 · 이미지를 고르고 영역을 고른다(녹화는 F9로 정지)
  screen2webp --last                            지난번에 고른 영역 그대로
  screen2webp --region 100,100,920,600 --seconds 8   화면 조작 없이 8초
  screen2webp --image --last                    지난 영역을 이미지 한 장으로(무손실, 클립보드에도 복사)
  screen2webp --settings                        환경설정(저장할 폴더 · 백그라운드 상주 · 단축키)";

#[derive(Parser)]
#[command(name = "screen2webp", about = "화면의 한 영역을 작은 움직이는 webp로 녹화한다. 이미지 한 장(무손실)도 찍는다.", help_template = HELP, disable_help_flag = true, next_help_heading = "옵션")]
struct Args {
    /// 저장할 파일(.webp, 이미지는 .png도)이나 폴더. 기본: 사진\screen2webp\rec-날짜-시각.webp(이미지는 img-)
    #[arg(help_heading = "저장할 곳")]
    out: Option<PathBuf>,
    /// 녹화하지 않고 이미지 한 장을 찍는다(무손실, 줄이지 않는다). 저장하면서 클립보드에도 복사한다
    #[arg(long)]
    image: bool,
    /// X,Y,W,H (화면 픽셀). 주면 영역을 고르는 화면을 건너뛴다
    #[arg(long, allow_hyphen_values = true, value_name = "X,Y,W,H")]
    region: Option<String>,
    /// 지난번에 고른 영역을 그대로 쓴다
    #[arg(long)]
    last: bool,
    /// 이 시간이 지나면 저절로 멈춘다(0 = 직접 멈출 때까지)
    #[arg(long, default_value_t = 0.0, value_name = "초")]
    seconds: f64,
    /// 정지 단축키 (예: ctrl+alt+r)
    #[arg(long, default_value = "F9", value_name = "키")]
    key: String,
    /// 1초에 최대 몇 번 화면을 볼지. 바뀐 순간만 남으므로 올려도 가만히 있는 화면의 용량은 늘지 않는다
    #[arg(long, default_value_t = 8.0, value_name = "N")]
    fps: f64,
    /// 가로가 이보다 넓으면 줄여서 저장 (0 = 줄이지 않음)
    #[arg(long, default_value_t = 920, value_name = "N")]
    max_width: u32,
    /// 화질 0~100
    #[arg(long, default_value_t = 78.0, value_name = "N")]
    quality: f32,
    /// 첫 화면을 보여 주는 시간의 상한, 초
    #[arg(long, default_value_t = 0.8, value_name = "초")]
    lead: f64,
    /// 마지막 화면에서 멈춰 있는 시간, 초
    #[arg(long, default_value_t = 2.5, value_name = "초")]
    tail: f64,
    /// 가만히 있는 구간을 이 시간으로 줄인다, 초 (0 = 실제 시간 그대로)
    #[arg(long, default_value_t = 0.0, value_name = "초")]
    max_still: f64,
    /// 마우스 커서를 그리지 않는다
    #[arg(long)]
    no_cursor: bool,
    /// 누르는 동안의 빨간 고리를 그리지 않는다
    #[arg(long)]
    no_clicks: bool,
    /// 프레임을 PNG로도 남긴다(확인용, <파일 이름>-frames 폴더)
    #[arg(long)]
    frames: bool,
    /// 테두리와 정지 버튼을 띄우지 않는다(--region과 --seconds가 있어야 한다)
    #[arg(long)]
    no_ui: bool,
    /// 끝난 뒤 탐색기로 파일을 보여 주지 않는다(환경설정에서 열기로 해 두었어도)
    #[arg(long)]
    no_open: bool,
    /// 환경설정 창을 띄운다(저장할 폴더 · 백그라운드 상주 · 단축키)
    #[arg(long)]
    settings: bool,
    /// 백그라운드에 상주한다(트레이 아이콘 · 환경설정에서 정한 단축키)
    #[arg(long)]
    tray: bool,
    /// 이 안내를 보여 준다
    #[arg(long, short, action = clap::ArgAction::Help)]
    help: Option<bool>,
    /// (시험용) 프레임 PNG 폴더를 다시 묶는다 — Pillow로 묶은 것과 결과를 견줄 때
    #[arg(long, hide = true, value_name = "폴더")]
    encode_frames: Option<PathBuf>,
    /// (시험용) 묶는 일꾼 수(0 = 코어 수만큼, 1 = 한 줄로 — Pillow와 같은 파일이 나온다)
    #[arg(long, hide = true, default_value_t = 0, value_name = "N")]
    jobs: usize,
    /// (시험용) --region을 한 번 찍어 PNG로 남긴다
    #[arg(long, hide = true, value_name = "파일")]
    grab_png: Option<PathBuf>,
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
        return Err("--fps는 0보다 커야 합니다.".into());
    }
    if a.settings {
        return prefs::show().map(|_| ());
    }
    if a.tray {
        return tray::run();
    }
    let opts = encode::Options { quality: a.quality, max_width: a.max_width, lead: a.lead, tail: a.tail, max_still: a.max_still, dump: None, jobs: a.jobs };
    let report = |info: &encode::Info| say(&format!("{}\n{:.1}초 · {}프레임 · {}x{} · {}KB", info.path.display(), info.seconds, info.frames, info.size.0, info.size.1, info.kb));

    if let Some(dir) = &a.encode_frames {
        let rec = encode::load_frames(dir, 0.0)?;
        let t = std::time::Instant::now();
        let info = encode::save(&rec, &out_path(a.out.as_ref(), false, &Settings::load()), &opts, &AtomicUsize::new(0), &AtomicBool::new(false))?;
        say(&format!("묶는 데 {:.2}초", t.elapsed().as_secs_f64()));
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
        parse_region(s).ok_or("--region은 X,Y,W,H 네 숫자입니다(예: 100,100,920,600).")?
    } else if a.last {
        load_last().ok_or("지난번에 고른 영역이 없습니다. --last 없이 한 번 고르세요.")?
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
                    say("취소했습니다.");
                    return Ok(());
                }
            }
        }
    };
    let region = geom::clip_region(&asked, &mons).ok_or_else(|| format!("영역 {}x{} (왼쪽 위 {},{})이 화면 밖입니다.{}", asked.w, asked.h, asked.x, asked.y, if a.last { " 모니터 구성이 바뀌었으면 --last 없이 다시 고르세요." } else { "" }))?;
    if region != asked {
        say("화면 밖으로 나간 부분은 잘라 냈습니다.");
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
        say(&format!("영역 {}x{} (왼쪽 위 {},{})", region.w, region.h, region.x, region.y));
        let (w, h) = (region.w as u32, region.h as u32);
        let rgb = capture::grab_once(region)?;
        // 누르는 데 1초쯤 걸릴 수 있다(전체 화면) — 바로 붙여 넣을 수 있게 클립보드부터 채운다
        let copied = win::copy_image(&rgb, w, h);
        let info = encode::save_image(&rgb, w, h, &out)?;
        say(&format!("{}\n이미지 · {}x{} · {}KB{}", info.path.display(), info.size.0, info.size.1, info.kb, if copied { " · 클립보드에 복사" } else { "" }));
        if !copied {
            say("클립보드에 복사하지 못했습니다(다른 프로그램이 클립보드를 쓰고 있을 수 있습니다).");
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
    say(&format!("영역 {}x{} (왼쪽 위 {},{}) · 정지 {}", region.w, region.h, region.x, region.y, a.key.to_uppercase()));

    let (info, missed) = if a.no_ui {
        if !(a.seconds > 0.0) {
            return Err("--no-ui에는 --seconds가 있어야 합니다.".into());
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
                say("취소했습니다.");
                return Ok(());
            }
        }
    };
    if missed > 0 {
        say(&format!("화면을 못 찍은 순간이 있었습니다({missed}번). 그 앞뒤로 찍힌 것만 담았습니다."));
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
    let parsed = Args::command().try_get_matches().and_then(|m| {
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
            fail("예기치 못한 오류로 멈췄습니다.");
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
}
