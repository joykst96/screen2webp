//! 아이콘(assets/icon.ico)을 실행 파일의 리소스로 넣는다 — 탐색기 · 작업 표시줄 · 트레이 · 환경설정 창이 쓴다.
//! 리소스 컴파일러(Windows SDK의 rc.exe)가 없으면 넣지 않고 빌드는 그대로 된다:
//! 그때는 실행 파일의 아이콘이 기본 모양이고, 트레이 · 환경설정 창은 그려서 만든 아이콘을 쓴다(win::app_icon).
use embed_resource::CompilationResult;

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    match embed_resource::compile("assets/app.rc", embed_resource::NONE) {
        CompilationResult::NotAttempted(why) => println!("cargo:warning=아이콘을 넣지 못했습니다(리소스 컴파일러 없음): {why}"),
        CompilationResult::Failed(why) => panic!("아이콘 리소스를 만들지 못했습니다: {why}"),
        CompilationResult::NotWindows | CompilationResult::Ok => {}
    }
}
