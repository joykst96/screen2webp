"""시험이 클립보드를 쓰는 동안, 들어 있던 것을 챙겨 두었다가 되돌린다(글자 · 그림만). dev/image.py · dev/pick.py가 쓴다."""
import ctypes
import io

from PIL import Image, ImageGrab

u, k = ctypes.windll.user32, ctypes.windll.kernel32
u.OpenClipboard.argtypes = k.GlobalLock.argtypes = k.GlobalUnlock.argtypes = [ctypes.c_void_p]
u.GetClipboardData.restype = u.SetClipboardData.restype = k.GlobalLock.restype = k.GlobalAlloc.restype = ctypes.c_void_p
u.GetClipboardData.argtypes = [ctypes.c_uint]
u.SetClipboardData.argtypes = [ctypes.c_uint, ctypes.c_void_p]
k.GlobalAlloc.argtypes = [ctypes.c_uint, ctypes.c_size_t]
CF_DIB, CF_UNICODETEXT = 8, 13


def get_text():
    if not u.OpenClipboard(None):
        return None
    try:
        hmem = u.GetClipboardData(CF_UNICODETEXT)
        if not hmem:
            return None
        p = k.GlobalLock(hmem)
        try:
            return ctypes.wstring_at(p)
        finally:
            k.GlobalUnlock(hmem)
    finally:
        u.CloseClipboard()


def put(fmt, data):
    """클립보드를 비우고 data를 fmt로 넣는다"""
    if not u.OpenClipboard(None):
        raise SystemExit("클립보드를 열지 못했다")
    try:
        u.EmptyClipboard()
        hmem = k.GlobalAlloc(2, len(data))
        ctypes.memmove(k.GlobalLock(hmem), data, len(data))
        k.GlobalUnlock(hmem)
        u.SetClipboardData(fmt, hmem)
    finally:
        u.CloseClipboard()


def put_text(s):
    put(CF_UNICODETEXT, (s + "\0").encode("utf-16-le"))


def image():
    """클립보드의 그림(RGB). 그림이 아니면 None"""
    im = ImageGrab.grabclipboard()
    return im.convert("RGB") if isinstance(im, Image.Image) else None


def keep():
    """들어 있던 것을 챙겨 두고, 되돌리는 함수를 돌려준다"""
    text = get_text()
    other = None if text is not None else ImageGrab.grabclipboard()

    def restore():
        if text is not None:
            put_text(text)
            print("클립보드: 들어 있던 글자를 되돌렸다")
        elif isinstance(other, Image.Image):
            b = io.BytesIO()
            other.convert("RGB").save(b, "BMP")
            put(CF_DIB, b.getvalue()[14:])  # 파일 머리말 14바이트를 뺀 것이 CF_DIB다
            print("클립보드: 들어 있던 그림을 되돌렸다")
        elif other:
            print("클립보드: 들어 있던 것이 글자 · 그림이 아니라 되돌리지 못했다(시험 그림이 남아 있다)")
        else:
            print("클립보드: 비어 있었다(시험 그림이 남아 있다)")

    return restore
