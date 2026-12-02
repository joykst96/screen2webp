//! 묶기. 찍은 시각의 간격을 프레임 길이로 쓰고, libwebp의 움직이는 webp 인코더에 한 장씩 넘긴다.
use std::mem::zeroed;
use std::path::{Path, PathBuf};
use std::ptr::null;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};

use image::imageops::FilterType;
use image::{ImageBuffer, Rgb};
use libwebp_sys as webp;

use crate::capture::Recording;

pub struct Options {
    /// 화질 0~100
    pub quality: f32,
    /// 가로가 이보다 넓으면 줄여서 저장(0 = 줄이지 않음)
    pub max_width: u32,
    /// 첫 화면을 보여 주는 시간의 상한(초)
    pub lead: f64,
    /// 마지막 화면에서 멈춰 있는 시간(초)
    pub tail: f64,
    /// 가만히 있는 구간의 상한(초, 0 = 그대로)
    pub max_still: f64,
    /// 빨리 묶는다(용량은 커진다)
    pub fast: bool,
    /// 프레임을 PNG로도 남길 폴더
    pub dump: Option<PathBuf>,
}

pub struct Info {
    pub path: PathBuf,
    pub seconds: f64,
    pub frames: usize,
    pub size: (u32, u32),
    pub kb: u64,
}

/// 프레임마다의 길이(밀리초). 찍은 시각의 간격이 곧 길이다(프레임 속도가 고정이 아니다).
pub fn durations(ts: &[f64], t_end: f64, o: &Options) -> Vec<i32> {
    let mut d: Vec<f64> = ts.windows(2).map(|w| w[1] - w[0]).collect();
    d.push((t_end - ts[ts.len() - 1]).max(0.0));
    if o.max_still > 0.0 {
        d.iter_mut().for_each(|v| *v = v.min(o.max_still));
    }
    if d.len() > 1 {
        d[0] = d[0].min(o.lead); // 시작하기 전에 가만히 있던 시간은 줄인다
    }
    let n = d.len();
    d[n - 1] = o.tail; // 마지막 화면은 잠깐 멈춰 보여 준다
    d.iter().map(|v| ((v * 1000.0).round() as i32).max(20)).collect()
}

/// libwebp의 움직이는 webp 인코더. Pillow가 부르는 것과 같은 설정으로 부른다(같은 프레임이면 같은 파일이 나온다).
struct Anim {
    enc: *mut webp::WebPAnimEncoder,
    config: webp::WebPConfig,
    w: i32,
    h: i32,
}

impl Anim {
    fn new(w: u32, h: u32, quality: f32, fast: bool) -> Result<Self, String> {
        unsafe {
            let mut opts: webp::WebPAnimEncoderOptions = zeroed();
            if webp::WebPAnimEncoderOptionsInitInternal(&mut opts, webp::WEBP_MUX_ABI_VERSION as i32) == 0 {
                return Err("webp 인코더를 준비하지 못했습니다.".into());
            }
            opts.anim_params.loop_count = 0; // 끝없이 되풀이
            opts.anim_params.bgcolor = 0;
            opts.minimize_size = i32::from(!fast); // 프레임 사이의 차이만 남긴다 — 용량이 작은 까닭
            opts.kmin = 3;
            opts.kmax = 5;
            opts.allow_mixed = 0;
            let mut config = webp::WebPConfig::new().map_err(|_| "webp 설정을 준비하지 못했습니다.")?;
            config.lossless = 0;
            config.quality = quality;
            config.alpha_quality = 100;
            config.method = if fast { 4 } else { 6 };
            if webp::WebPValidateConfig(&config) == 0 {
                return Err("webp 설정 값이 맞지 않습니다(화질은 0~100).".into());
            }
            let enc = webp::WebPAnimEncoderNewInternal(w as i32, h as i32, &opts, webp::WEBP_MUX_ABI_VERSION as i32);
            if enc.is_null() {
                return Err(format!("webp 인코더를 만들지 못했습니다({w}x{h})."));
            }
            Ok(Self { enc, config, w: w as i32, h: h as i32 })
        }
    }

    fn add(&mut self, rgb: &[u8], at_ms: i32) -> Result<(), String> {
        unsafe {
            let mut pic = webp::WebPPicture::new().map_err(|_| "webp 그림을 준비하지 못했습니다.")?;
            pic.width = self.w;
            pic.height = self.h;
            pic.use_argb = 1; // RGB 그대로 넘긴다
            let ok = webp::WebPPictureImportRGB(&mut pic, rgb.as_ptr(), self.w * 3) != 0 && webp::WebPAnimEncoderAdd(self.enc, &mut pic, at_ms, &self.config) != 0;
            webp::WebPPictureFree(&mut pic);
            if ok {
                Ok(())
            } else {
                Err(format!("프레임을 넣지 못했습니다: {}", self.error()))
            }
        }
    }

    fn finish(self, end_ms: i32) -> Result<Vec<u8>, String> {
        unsafe {
            webp::WebPAnimEncoderAdd(self.enc, std::ptr::null_mut(), end_ms, null());
            let mut data = webp::WebPData::default();
            if webp::WebPAnimEncoderAssemble(self.enc, &mut data) == 0 {
                return Err(format!("webp로 묶지 못했습니다: {}", self.error()));
            }
            let out = std::slice::from_raw_parts(data.bytes, data.size).to_vec();
            webp::WebPDataClear(&mut data);
            Ok(out)
        }
    }

    fn error(&self) -> String {
        unsafe { std::ffi::CStr::from_ptr(webp::WebPAnimEncoderGetError(self.enc)).to_string_lossy().into_owned() }
    }
}

impl Drop for Anim {
    fn drop(&mut self) {
        unsafe { webp::WebPAnimEncoderDelete(self.enc) };
    }
}

/// 찍은 것을 webp로 묶는다. progress에는 넣은 프레임 수가 쌓이고, cancel이 켜지면 그만둔다.
pub fn save(rec: &Recording, out: &Path, o: &Options, progress: &AtomicUsize, cancel: &AtomicBool) -> Result<Info, String> {
    if rec.frames.is_empty() {
        return Err(if rec.missed > 0 { "찍힌 프레임이 없습니다(화면을 읽지 못했습니다).".into() } else { "찍힌 프레임이 없습니다.".to_string() });
    }
    let ts: Vec<f64> = rec.frames.iter().map(|f| f.t).collect();
    let ms = durations(&ts, rec.t_end, o);
    let size = if o.max_width > 0 && rec.w > o.max_width { (o.max_width, ((rec.h as f64) * (o.max_width as f64) / (rec.w as f64)).round().max(1.0) as u32) } else { (rec.w, rec.h) };

    if let Some(dir) = &o.dump {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        // 같은 이름으로 다시 찍었을 때 지난번 프레임이 섞이지 않게
        if let Ok(rd) = std::fs::read_dir(dir) {
            for f in rd.flatten() {
                let name = f.file_name().to_string_lossy().into_owned();
                let b = name.as_bytes();
                if name.ends_with(".png") && b.len() > 5 && b[..4].iter().all(u8::is_ascii_digit) && b[4] == b'-' {
                    let _ = std::fs::remove_file(f.path());
                }
            }
        }
    }
    if let Some(dir) = out.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }

    let mut anim = Anim::new(size.0, size.1, o.quality, o.fast)?;
    let mut at = 0i32;
    rec.each(|i, rgb| {
        if cancel.load(Relaxed) {
            return Err("취소했습니다.".into());
        }
        if let Some(dir) = &o.dump {
            let p = dir.join(format!("{:04}-{:07.2}.png", i, ts[i]));
            image::save_buffer(&p, rgb, rec.w, rec.h, image::ExtendedColorType::Rgb8).map_err(|e| format!("{}: {e}", p.display()))?;
        }
        if size == (rec.w, rec.h) {
            anim.add(rgb, at)?;
        } else {
            let src: ImageBuffer<Rgb<u8>, &[u8]> = ImageBuffer::from_raw(rec.w, rec.h, rgb).ok_or("프레임의 크기가 맞지 않습니다.")?;
            anim.add(image::imageops::resize(&src, size.0, size.1, FilterType::Lanczos3).as_raw(), at)?;
        }
        at += ms[i];
        progress.store(i + 1, Relaxed);
        Ok(())
    })?;
    let data = anim.finish(at)?;
    std::fs::write(out, &data).map_err(|e| format!("{}: {e}", out.display()))?;
    Ok(Info { path: out.to_path_buf(), seconds: ms.iter().map(|&v| v as f64).sum::<f64>() / 1000.0, frames: rec.frames.len(), size, kb: (data.len() as f64 / 1024.0).round() as u64 })
}

/// 프레임 PNG 폴더("NNNN-초.png", `--frames`가 남긴 것)를 찍은 것처럼 읽어 들인다. 파이썬판과 결과를 견줄 때 쓴다.
pub fn load_frames(dir: &Path, tail_gap: f64) -> Result<Recording, String> {
    let mut files: Vec<(f64, PathBuf)> = Vec::new();
    for f in std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?.flatten() {
        let name = f.file_name().to_string_lossy().into_owned();
        if let Some(t) = name.strip_suffix(".png").and_then(|s| s.split_once('-')).and_then(|(_, t)| t.parse::<f64>().ok()) {
            files.push((t, f.path()));
        }
    }
    files.sort_by(|a, b| a.1.cmp(&b.1));
    let first = files.first().ok_or_else(|| format!("{}: 프레임 PNG가 없습니다.", dir.display()))?;
    let (w, h) = image::image_dimensions(&first.1).map_err(|e| e.to_string())?;
    let mut rec = Recording { w, h, frames: Vec::new(), t_end: 0.0, missed: 0 };
    let mut last = vec![0u8; w as usize * h as usize * 3];
    for (t, p) in &files {
        let im = image::open(p).map_err(|e| format!("{}: {e}", p.display()))?.into_rgb8();
        if im.dimensions() != (w, h) {
            return Err(format!("{}: 크기가 다릅니다.", p.display()));
        }
        rec.push(im.as_raw(), &mut last, *t);
    }
    rec.t_end = files[files.len() - 1].0 + tail_gap;
    Ok(rec)
}
