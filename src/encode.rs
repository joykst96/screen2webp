//! 묶기. 찍은 시각의 간격을 프레임 길이로 쓰고, libwebp의 움직이는 webp 인코더에 넘긴다.
//!
//! 프레임 몇 장씩을 일감으로 나눠 여러 코어가 따로 묶은 뒤 이어 붙인다(encode_pool). 처음부터 끝까지 한 줄로 묶는 길
//! (encode_serial)은 Pillow와 같은 파일이 나오는 기준이자, 나눠 묶은 것을 이어 붙일 수 없을 때의 안전망이다.
use std::mem::zeroed;
use std::path::{Path, PathBuf};
use std::ptr::null;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;

use image::imageops::FilterType;
use image::{ImageBuffer, Rgb};
use libwebp_sys as webp;

use crate::capture::Recording;

/// libwebp의 압축 단계. 6이 아니라 4다 — 6에 투명도 화질 100이면 libwebp가 투명도 판을 모든 조합을 다 해 보는 식으로
/// 누르는데(alpha_enc.c · vp8l_enc.c), 안 바뀐 픽셀을 투명으로 넣는 이 도구는 프레임마다 그 길을 타서 13~21배 느렸다.
/// 4로 낮춰도 용량은 0.1~1% 늘 뿐이고 화질은 같다(실제 녹화 셋과 사진이 섞인 화면에서 잰 값).
const METHOD: i32 = 4;

/// 한 일감의 프레임 수. 작을수록 코어에 고르게 나뉘지만, 일감의 첫 장은 앞 장을 "지우고 그리기"로 넣을 수 없어서
/// 한 장씩 나누면 화질이 조금 떨어진다(평균 0.2~0.5dB). 4장이면 한 줄로 묶은 것과 차이가 없었다.
const CHUNK: usize = 4;

/// 버릴 앞 장의 길이(밀리초)
const PRE_MS: i32 = 100;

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
    /// 프레임을 PNG로도 남길 폴더
    pub dump: Option<PathBuf>,
    /// 묶는 일꾼 수(0 = 코어 수만큼, 1 = 한 줄로 — Pillow와 같은 파일이 나온다)
    pub jobs: usize,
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
    fn new(w: u32, h: u32, quality: f32) -> Result<Self, String> {
        unsafe {
            let mut opts: webp::WebPAnimEncoderOptions = zeroed();
            if webp::WebPAnimEncoderOptionsInitInternal(&mut opts, webp::WEBP_MUX_ABI_VERSION as i32) == 0 {
                return Err("webp 인코더를 준비하지 못했습니다.".into());
            }
            opts.anim_params.loop_count = 0; // 끝없이 되풀이
            opts.anim_params.bgcolor = 0;
            opts.minimize_size = 1; // 프레임 사이의 차이만 남긴다 — 용량이 작은 까닭
            opts.kmin = 3; // minimize_size가 켜져 있으면 libwebp가 쓰지 않는다. Pillow가 넘기는 값 그대로 둔다
            opts.kmax = 5;
            opts.allow_mixed = 0;
            let mut config = webp::WebPConfig::new().map_err(|_| "webp 설정을 준비하지 못했습니다.")?;
            config.lossless = 0;
            config.quality = quality;
            config.alpha_quality = 100;
            config.method = METHOD;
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

    /// 프레임을 넣는다. throwaway는 결과에서 뺄 프레임 — 다음 프레임이 기댈 화면만 되면 되므로 가장 빠른 설정으로 넣는다.
    fn add(&mut self, rgb: &[u8], at_ms: i32, throwaway: bool) -> Result<(), String> {
        unsafe {
            let mut config = self.config;
            if throwaway {
                config.method = 0;
            }
            let mut pic = webp::WebPPicture::new().map_err(|_| "webp 그림을 준비하지 못했습니다.")?;
            pic.width = self.w;
            pic.height = self.h;
            pic.use_argb = 1; // RGB 그대로 넘긴다
            let ok = webp::WebPPictureImportRGB(&mut pic, rgb.as_ptr(), self.w * 3) != 0 && webp::WebPAnimEncoderAdd(self.enc, &mut pic, at_ms, &config) != 0;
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

/// 묶는 데 쓰는 것들(save가 한 번 계산해서 두 길에 넘긴다)
struct Work<'a> {
    rec: &'a Recording,
    o: &'a Options,
    /// 저장할 크기
    size: (u32, u32),
    /// 프레임마다의 길이(밀리초)
    ms: Vec<i32>,
    progress: &'a AtomicUsize,
    cancel: &'a AtomicBool,
}

impl Work<'_> {
    fn new_anim(&self) -> Result<Anim, String> {
        Anim::new(self.size.0, self.size.1, self.o.quality)
    }

    /// 저장할 크기로 맞춘 프레임을 인코더에 넣는다
    fn add(&self, anim: &mut Anim, rgb: &[u8], at: i32, throwaway: bool) -> Result<(), String> {
        if self.size == (self.rec.w, self.rec.h) {
            anim.add(rgb, at, throwaway)
        } else {
            let src: ImageBuffer<Rgb<u8>, &[u8]> = ImageBuffer::from_raw(self.rec.w, self.rec.h, rgb).ok_or("프레임의 크기가 맞지 않습니다.")?;
            anim.add(image::imageops::resize(&src, self.size.0, self.size.1, FilterType::Lanczos3).as_raw(), at, throwaway)
        }
    }

    fn dump(&self, i: usize, rgb: &[u8]) -> Result<(), String> {
        if let Some(dir) = &self.o.dump {
            let p = dir.join(format!("{:04}-{:07.2}.png", i, self.rec.frames[i].t));
            image::save_buffer(&p, rgb, self.rec.w, self.rec.h, image::ExtendedColorType::Rgb8).map_err(|e| format!("{}: {e}", p.display()))?;
        }
        Ok(())
    }

    fn cancelled(&self) -> Result<(), String> {
        if self.cancel.load(Relaxed) {
            Err("취소했습니다.".into())
        } else {
            Ok(())
        }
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

    let seconds = ms.iter().map(|&v| v as f64).sum::<f64>() / 1000.0;
    let work = Work { rec, o, size, ms, progress, cancel };
    let jobs = if o.jobs == 0 { std::thread::available_parallelism().map_or(1, |n| n.get()) } else { o.jobs };
    // 일감이 둘은 나와야 나눠 묶는 뜻이 있다
    let pooled = if jobs > 1 && rec.frames.len() > CHUNK { encode_pool(&work, jobs)? } else { None };
    let data = match pooled {
        Some(data) => data,
        None => {
            progress.store(0, Relaxed);
            encode_serial(&work)?
        }
    };
    std::fs::write(out, &data).map_err(|e| format!("{}: {e}", out.display()))?;
    Ok(Info { path: out.to_path_buf(), seconds, frames: rec.frames.len(), size, kb: (data.len() as f64 / 1024.0).round() as u64 })
}

/// 처음부터 끝까지 한 줄로 묶는다. Pillow와 같은 파일이 나오는 길
fn encode_serial(w: &Work) -> Result<Vec<u8>, String> {
    let mut anim = w.new_anim()?;
    let mut at = 0i32;
    w.rec.each(|i, rgb| {
        w.cancelled()?;
        w.dump(i, rgb)?;
        w.add(&mut anim, rgb, at, false)?;
        at += w.ms[i];
        w.progress.store(i + 1, Relaxed);
        Ok(())
    })?;
    anim.finish(at)
}

/// 일감 하나: 프레임 a..b
struct Job {
    /// 몇 번째 일감인가
    k: usize,
    a: usize,
    b: usize,
    /// 프레임 a-1의 화면(첫 일감이면 비어 있다)
    prev: Vec<u8>,
}

/// 따로 묶은 일감 하나
struct Part {
    data: Vec<u8>,
    /// 앞에서 뺄 프레임 수(버릴 앞 장)
    skip: usize,
    /// 들어 있어야 할 프레임 수(버릴 앞 장 포함)
    expect: usize,
}

/// 프레임을 CHUNK장씩 일감으로 내고, 일꾼들이 가져가 따로 묶은 뒤 이어 붙인다.
///
/// 프레임은 앞 프레임과의 차이로 들어가므로 일감의 첫 장이 문제다 — 그냥 따로 묶으면 일감마다 전체 화면으로 시작해서
/// 용량이 크게 는다(실제 녹화에서 +5~125%). 그래서 일꾼은 앞 일감의 마지막 장을 먼저 넣고(그 장은 결과에서 뺀다)
/// 제 일감을 이어서 넣는다. 인코더는 앞 프레임의 원본 픽셀과 견주어 차이를 내므로(풀린 결과와 견주지 않는다),
/// 첫 장도 한 줄로 묶을 때와 같은 차이로 들어간다.
///
/// None: 이어 붙일 수 없다(인코더가 같은 프레임을 합쳤다) — 한 줄로 묶어야 한다.
fn encode_pool(w: &Work, jobs: usize) -> Result<Option<Vec<u8>>, String> {
    let n = w.rec.frames.len();
    // 일감의 끝 자리들. 첫 일감은 두 장 이상(한 장이면 인코더가 멈춘 그림으로 내서 프레임 길이가 사라진다)
    let ends: Vec<usize> = std::iter::successors(Some(CHUNK.max(2).min(n)), |&e| (e < n).then(|| (e + CHUNK).min(n))).collect();
    // 줄은 짧게: 일감마다 화면 한 장(prev)을 들고 있어서, 길면 큰 영역에서 메모리를 많이 쓴다
    let (tx, rx) = std::sync::mpsc::sync_channel::<Job>(1);
    let rx = Mutex::new(rx);
    let parts: Mutex<Vec<Option<Part>>> = Mutex::new((0..ends.len()).map(|_| None).collect());
    let failed: Mutex<Option<String>> = Mutex::new(None);
    let abort = AtomicBool::new(false);
    let fed = std::thread::scope(|s| {
        for _ in 0..jobs.min(ends.len()) {
            s.spawn(|| loop {
                let got = rx.lock().unwrap().recv();
                let Ok(job) = got else { return };
                if abort.load(Relaxed) {
                    continue; // 줄은 끝까지 비운다 — 일감을 내는 쪽이 꽉 찬 줄에서 멈춰 있지 않게
                }
                let k = job.k;
                match encode_job(w, job) {
                    Ok(part) => parts.lock().unwrap()[k] = Some(part),
                    Err(e) => {
                        abort.store(true, Relaxed);
                        failed.lock().unwrap().get_or_insert(e);
                    }
                }
            });
        }
        // 앞에서부터 한 번 훑으며 일감을 낸다. 일감의 마지막 장은 다음 일감의 앞 장이 된다
        let (mut k, mut a, mut prev) = (0usize, 0usize, Vec::new());
        let fed = w.rec.each(|i, rgb| {
            w.cancelled()?;
            if abort.load(Relaxed) {
                return Err(String::new()); // 까닭은 failed에 있다
            }
            w.dump(i, rgb)?;
            if i + 1 == ends[k] {
                let job = Job { k, a, b: i + 1, prev: std::mem::replace(&mut prev, rgb.to_vec()) };
                tx.send(job).map_err(|_| "묶는 일꾼이 멈췄습니다.".to_string())?;
                (k, a) = (k + 1, i + 1);
            }
            Ok(())
        });
        drop(tx); // 일꾼들은 줄이 비면 끝난다
        fed
    });
    if let Some(e) = failed.into_inner().unwrap() {
        return Err(e);
    }
    fed?;
    let parts: Vec<Part> = parts.into_inner().unwrap().into_iter().collect::<Option<_>>().ok_or("묶이지 않은 프레임이 있습니다.")?;
    merge(&parts, w.size)
}

/// 일감 하나를 따로 묶는다
fn encode_job(w: &Work, job: Job) -> Result<Part, String> {
    let mut anim = w.new_anim()?;
    let mut at = 0i32;
    let skip = usize::from(!job.prev.is_empty());
    let mut cur = if skip == 1 { job.prev } else { vec![0u8; w.rec.w as usize * w.rec.h as usize * 3] };
    if skip == 1 {
        w.add(&mut anim, &cur, at, true)?;
        at += PRE_MS;
    }
    w.rec.each_from(&mut cur, job.a..job.b, |i, rgb| {
        w.cancelled()?;
        w.add(&mut anim, rgb, at, false)?;
        at += w.ms[i];
        w.progress.fetch_add(1, Relaxed);
        Ok(())
    })?;
    Ok(Part { data: anim.finish(at)?, skip, expect: job.b - job.a + skip })
}

/// 따로 묶은 일감들의 프레임을 차례로 한 파일에 담는다(프레임은 다시 누르지 않고 그대로 옮긴다).
///
/// None: 프레임 수가 넣은 것과 다른 일감이 있다. 인코더는 앞 프레임과 픽셀이 전부 같은 프레임을 앞 프레임에 합치는데
/// (줄여서 저장하면 드물게 그렇게 된다), 버릴 앞 장과 합쳐졌으면 그 프레임의 길이를 잃는다 — 한 줄로 묶어야 한다.
fn merge(parts: &[Part], size: (u32, u32)) -> Result<Option<Vec<u8>>, String> {
    use webp::WebPMuxError::WEBP_MUX_OK as OK;
    struct Mux(*mut webp::WebPMux);
    impl Drop for Mux {
        fn drop(&mut self) {
            unsafe { webp::WebPMuxDelete(self.0) };
        }
    }
    unsafe {
        let out = Mux(webp::WebPMuxNew());
        if out.0.is_null() {
            return Err("webp를 이어 붙일 준비를 하지 못했습니다.".into());
        }
        for (k, part) in parts.iter().enumerate() {
            let wd = webp::WebPData { bytes: part.data.as_ptr(), size: part.data.len() };
            let m = Mux(webp::WebPMuxCreateInternal(&wd, 0, webp::WEBP_MUX_ABI_VERSION as i32));
            if m.0.is_null() {
                return Err(format!("따로 묶은 것({k}번째)을 읽지 못했습니다."));
            }
            let mut cnt = 0;
            webp::WebPMuxNumChunks(m.0, webp::WebPChunkId::WEBP_CHUNK_ANMF, &mut cnt);
            if cnt as usize != part.expect {
                return Ok(None);
            }
            for nth in 1..=cnt as u32 {
                let mut fi: webp::WebPMuxFrameInfo = zeroed();
                if webp::WebPMuxGetFrame(m.0, nth, &mut fi) != OK {
                    return Err(format!("따로 묶은 것({k}번째)에서 프레임을 꺼내지 못했습니다."));
                }
                let pushed = nth as usize <= part.skip || webp::WebPMuxPushFrame(out.0, &fi, 1) == OK;
                webp::WebPDataClear(&mut fi.bitstream);
                if !pushed {
                    return Err(format!("따로 묶은 것({k}번째)의 프레임을 옮기지 못했습니다."));
                }
            }
        }
        let params = webp::WebPMuxAnimParams { bgcolor: 0, loop_count: 0 };
        let mut data = webp::WebPData::default();
        if webp::WebPMuxSetAnimationParams(out.0, &params) != OK || webp::WebPMuxSetCanvasSize(out.0, size.0 as i32, size.1 as i32) != OK || webp::WebPMuxAssemble(out.0, &mut data) != OK {
            return Err("따로 묶은 것들을 이어 붙이지 못했습니다.".into());
        }
        let v = std::slice::from_raw_parts(data.bytes, data.size).to_vec();
        webp::WebPDataClear(&mut data);
        Ok(Some(v))
    }
}

/// 이미지 한 장을 무손실로 누를 때 들이는 품(libwebp의 quality — 무손실에서는 화질이 아니라 얼마나 애써 누르느냐다).
/// method=4 · 75는 Pillow의 `lossless=True, quality=75, method=4`와 같은 설정이다. method=6 · 100은 1~2% 작아질 뿐인데
/// 열 배쯤 걸렸다(1920x1080 화면에서 955KB · 1.1초 → 940KB · 12초, Pillow로 잰 값). 같은 화면의 PNG는 1358KB.
const STILL_EFFORT: f32 = 75.0;

/// 저장한 이미지 한 장
pub struct Still {
    pub path: PathBuf,
    pub size: (u32, u32),
    pub kb: u64,
}

/// RGB 한 장을 무손실 webp로 누른다(풀면 픽셀이 그대로다)
pub fn lossless(rgb: &[u8], w: u32, h: u32) -> Result<Vec<u8>, String> {
    if w == 0 || h == 0 || rgb.len() != w as usize * h as usize * 3 {
        return Err("이미지의 크기가 맞지 않습니다.".into());
    }
    unsafe {
        let mut config = webp::WebPConfig::new().map_err(|_| "webp 설정을 준비하지 못했습니다.")?;
        config.lossless = 1;
        config.quality = STILL_EFFORT;
        config.method = METHOD;
        if webp::WebPValidateConfig(&config) == 0 {
            return Err("webp 설정 값이 맞지 않습니다.".into());
        }
        let mut pic = webp::WebPPicture::new().map_err(|_| "webp 그림을 준비하지 못했습니다.")?;
        pic.width = w as i32;
        pic.height = h as i32;
        pic.use_argb = 1;
        let mut wr: webp::WebPMemoryWriter = zeroed();
        webp::WebPMemoryWriterInit(&mut wr);
        pic.writer = Some(webp::WebPMemoryWrite);
        pic.custom_ptr = &mut wr as *mut _ as *mut core::ffi::c_void;
        let ok = webp::WebPPictureImportRGB(&mut pic, rgb.as_ptr(), w as i32 * 3) != 0 && webp::WebPEncode(&config, &mut pic) != 0;
        let code = pic.error_code;
        webp::WebPPictureFree(&mut pic);
        let out = if ok { Ok(std::slice::from_raw_parts(wr.mem, wr.size).to_vec()) } else { Err(format!("이미지를 webp로 누르지 못했습니다({code:?}).")) };
        webp::WebPMemoryWriterClear(&mut wr);
        out
    }
}

/// 이미지 한 장을 무손실로 저장한다. 줄이지 않는다(픽셀 그대로가 무손실이다). 확장자가 .png면 PNG, 아니면 webp
pub fn save_image(rgb: &[u8], w: u32, h: u32, out: &Path) -> Result<Still, String> {
    if let Some(dir) = out.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let bytes = if out.extension().is_some_and(|e| e.eq_ignore_ascii_case("png")) {
        image::save_buffer(out, rgb, w, h, image::ExtendedColorType::Rgb8).map_err(|e| format!("{}: {e}", out.display()))?;
        std::fs::metadata(out).map_or(0, |m| m.len())
    } else {
        let data = lossless(rgb, w, h)?;
        std::fs::write(out, &data).map_err(|e| format!("{}: {e}", out.display()))?;
        data.len() as u64
    };
    Ok(Still { path: out.to_path_buf(), size: (w, h), kb: (bytes as f64 / 1024.0).round() as u64 })
}

/// 프레임 PNG 폴더("NNNN-초.png", `--frames`가 남긴 것)를 찍은 것처럼 읽어 들인다. Pillow로 묶은 것과 결과를 견줄 때 쓴다.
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

#[cfg(test)]
mod tests {
    use super::*;

    /// 무늬가 있는 바탕 위에서 네모가 움직이는 녹화(화면은 보지 않는다)
    fn fake(w: u32, h: u32, n: usize) -> Recording {
        let mut rec = Recording { w, h, frames: Vec::new(), t_end: n as f64 * 0.1, missed: 0 };
        let mut last = vec![0u8; (w * h * 3) as usize];
        let mut base = vec![0u8; (w * h * 3) as usize];
        for y in 0..h {
            for x in 0..w {
                let v = if x % 20 == 0 || y % 20 == 0 { 200 } else { 244 };
                base[((y * w + x) * 3) as usize..][..3].copy_from_slice(&[v, v, (x * 255 / w) as u8]);
            }
        }
        for i in 0..n {
            let mut im = base.clone();
            let x0 = 4 + (i as u32 * 7) % (w - 40);
            for y in h / 2..h / 2 + 24 {
                for x in x0..x0 + 30 {
                    im[((y * w + x) * 3) as usize..][..3].copy_from_slice(&[59, 125, 216]);
                }
            }
            rec.push(&im, &mut last, i as f64 * 0.1);
        }
        rec
    }

    fn opts(jobs: usize, max_width: u32) -> Options {
        Options { quality: 78.0, max_width, lead: 0.8, tail: 2.5, max_still: 0.0, dump: None, jobs }
    }

    fn encode(rec: &Recording, o: &Options) -> Vec<u8> {
        let p = std::env::temp_dir().join(format!("screen2webp-test-{}-{:?}-{}-{}.webp", std::process::id(), std::thread::current().id(), o.jobs, o.max_width));
        save(rec, &p, o, &AtomicUsize::new(0), &AtomicBool::new(false)).unwrap();
        let data = std::fs::read(&p).unwrap();
        let _ = std::fs::remove_file(&p);
        data
    }

    /// 파일을 풀어 (화면 크기, 프레임마다의 RGBA와 끝나는 시각)을 낸다
    fn decode(data: &[u8]) -> ((u32, u32), Vec<(Vec<u8>, i32)>) {
        unsafe {
            let mut o: webp::WebPAnimDecoderOptions = zeroed();
            assert!(webp::WebPAnimDecoderOptionsInitInternal(&mut o, webp::WEBP_DEMUX_ABI_VERSION as i32) != 0);
            o.color_mode = webp::WEBP_CSP_MODE::MODE_RGBA;
            let wd = webp::WebPData { bytes: data.as_ptr(), size: data.len() };
            let dec = webp::WebPAnimDecoderNewInternal(&wd, &o, webp::WEBP_DEMUX_ABI_VERSION as i32);
            assert!(!dec.is_null());
            let mut info: webp::WebPAnimInfo = zeroed();
            assert!(webp::WebPAnimDecoderGetInfo(dec, &mut info) != 0);
            let len = (info.canvas_width * info.canvas_height * 4) as usize;
            let mut frames = Vec::new();
            while webp::WebPAnimDecoderHasMoreFrames(dec) != 0 {
                let (mut buf, mut t) = (std::ptr::null_mut(), 0);
                assert!(webp::WebPAnimDecoderGetNext(dec, &mut buf, &mut t) != 0);
                frames.push((std::slice::from_raw_parts(buf, len).to_vec(), t));
            }
            webp::WebPAnimDecoderDelete(dec);
            ((info.canvas_width, info.canvas_height), frames)
        }
    }

    /// 나눠 묶은 것을 풀면 한 줄로 묶은 것과 같은 화면이 같은 시각에 나온다
    fn assert_same_video(rec: &Recording, max_width: u32, size: (u32, u32)) {
        let (one, many) = (decode(&encode(rec, &opts(1, max_width))), decode(&encode(rec, &opts(4, max_width))));
        assert_eq!(one.0, size);
        assert_eq!(many.0, size);
        assert_eq!(one.1.len(), rec.frames.len());
        assert_eq!(many.1.len(), rec.frames.len());
        for (i, ((a, ta), (b, tb))) in one.1.iter().zip(&many.1).enumerate() {
            assert_eq!(ta, tb, "프레임 {i}의 시각");
            let diff: u64 = a.iter().zip(b).map(|(x, y)| x.abs_diff(*y) as u64).sum();
            assert!((diff as f64 / a.len() as f64) < 0.5, "프레임 {i}이 다르다: 평균 차이 {}", diff as f64 / a.len() as f64);
        }
    }

    #[test]
    fn pooled_matches_serial() {
        assert_same_video(&fake(200, 120, 30), 0, (200, 120));
        // 일감이 딱 떨어지지 않는 프레임 수, 일꾼보다 적은 일감
        assert_same_video(&fake(200, 120, 5), 0, (200, 120));
        assert_same_video(&fake(200, 120, 9), 0, (200, 120));
    }

    #[test]
    fn pooled_matches_serial_when_resized() {
        assert_same_video(&fake(400, 240, 22), 200, (200, 120));
    }

    #[test]
    fn few_frames_go_serial() {
        // 일감이 하나뿐이면 한 줄로 묶는다 — 일꾼 수와 상관없이 같은 파일
        for n in [1, 2, CHUNK] {
            let rec = fake(200, 120, n);
            assert_eq!(encode(&rec, &opts(1, 0)), encode(&rec, &opts(8, 0)), "{n}프레임");
        }
    }

    #[test]
    fn merge_refuses_when_frames_were_folded() {
        // 프레임 수가 넣은 것과 다르면(인코더가 같은 프레임을 합쳤다) 이어 붙이지 않는다 → save가 한 줄로 묶는다
        let data = encode(&fake(200, 120, 3), &opts(1, 0));
        let part = |expect| Part { data: data.clone(), skip: 0, expect };
        assert!(merge(&[part(3)], (200, 120)).unwrap().is_some());
        assert!(merge(&[part(4)], (200, 120)).unwrap().is_none());
    }

    #[test]
    fn identical_frames_after_resize_fall_back() {
        // 줄이면 앞 프레임과 같아지는 프레임(한 픽셀만 살짝 다르다)이 일감의 첫 장이면 버릴 앞 장과 합쳐진다.
        // 그래도 프레임 길이를 잃지 않는다 — 한 줄로 묶은 것과 전체 길이가 같다.
        let (w, h, n) = (400u32, 240u32, 12usize);
        let mut rec = fake(w, h, n);
        let mut frames: Vec<Vec<u8>> = Vec::new();
        rec.each(|_, rgb| {
            frames.push(rgb.to_vec());
            Ok(())
        })
        .unwrap();
        let mut dup = frames[CHUNK - 1].clone();
        dup[0] ^= 1; // 픽셀은 다르지만 반으로 줄이면 같아진다
        frames[CHUNK] = dup;
        let ts: Vec<f64> = rec.frames.iter().map(|f| f.t).collect();
        rec.frames.clear();
        let mut last = vec![0u8; (w * h * 3) as usize];
        for (f, t) in frames.iter().zip(ts) {
            rec.push(f, &mut last, t);
        }
        // 나눠 묶은 것은 이어 붙이지 못한다
        let o = opts(4, 200);
        let ms = durations(&rec.frames.iter().map(|f| f.t).collect::<Vec<_>>(), rec.t_end, &o);
        let work = Work { rec: &rec, o: &o, size: (200, 120), ms, progress: &AtomicUsize::new(0), cancel: &AtomicBool::new(false) };
        assert!(encode_pool(&work, 4).unwrap().is_none());
        // 그래서 save는 한 줄로 묶은 것을 낸다
        let (one, many) = (encode(&rec, &opts(1, 200)), encode(&rec, &o));
        assert_eq!(one, many);
        assert_eq!(decode(&one).1.len(), n - 1); // 합쳐진 한 장이 빠졌다
    }

    #[test]
    fn still_image_is_lossless() {
        // 무손실로 누른 것을 풀면 픽셀이 그대로다(무늬 · 색 띠 · 네모가 있는 화면)
        let (w, h) = (203u32, 121u32);
        let rec = fake(w, h, 1);
        let mut rgb = Vec::new();
        rec.each(|_, f| {
            rgb = f.to_vec();
            Ok(())
        })
        .unwrap();
        let data = lossless(&rgb, w, h).unwrap();
        assert_eq!(&data[12..16], b"VP8L"); // 무손실 비트스트림
        unsafe {
            let (mut dw, mut dh) = (0, 0);
            let p = webp::WebPDecodeRGB(data.as_ptr(), data.len(), &mut dw, &mut dh);
            assert!(!p.is_null());
            assert_eq!((dw as u32, dh as u32), (w, h));
            assert!(std::slice::from_raw_parts(p, rgb.len()) == &rgb[..]);
            webp::WebPFree(p as *mut _);
        }
        assert!(lossless(&rgb, w + 1, h).is_err()); // 크기가 안 맞는 버퍼는 읽지 않는다

        // 파일로: webp와 png 둘 다 픽셀이 그대로다
        for ext in ["webp", "png"] {
            let p = std::env::temp_dir().join(format!("screen2webp-test-{}-still.{ext}", std::process::id()));
            let info = save_image(&rgb, w, h, &p).unwrap();
            assert_eq!(info.size, (w, h));
            let bytes = std::fs::read(&p).unwrap();
            let _ = std::fs::remove_file(&p);
            if ext == "png" {
                assert!(image::load_from_memory(&bytes).unwrap().into_rgb8().as_raw() == &rgb);
            } else {
                assert_eq!(bytes, data);
            }
        }
    }

    #[test]
    fn cancel_stops_pooled_encoding() {
        let rec = fake(200, 120, 30);
        let p = std::env::temp_dir().join(format!("screen2webp-test-{}-cancel.webp", std::process::id()));
        let err = save(&rec, &p, &opts(4, 0), &AtomicUsize::new(0), &AtomicBool::new(true)).err();
        assert_eq!(err.as_deref(), Some("취소했습니다."));
        assert!(!p.exists());
    }
}
