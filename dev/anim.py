"""시험용: 400x300 창을 띄워 3초 동안 네모를 움직이고 그 뒤로는 가만히 있는다.

    uv run --no-project dev/anim.py [초=7] [X=200] [Y=200]

X · Y는 창의 왼쪽 위(화면 픽셀). 보조 모니터에 띄우려면 그 모니터의 좌표를 준다(예: 2120 200, 왼쪽 모니터면 -1720 200).
"""
import ctypes, sys, time, tkinter as tk
ctypes.windll.shcore.SetProcessDpiAwareness(2)
total = float(sys.argv[1]) if len(sys.argv) > 1 else 7
x0 = int(sys.argv[2]) if len(sys.argv) > 2 else 200
y0 = int(sys.argv[3]) if len(sys.argv) > 3 else 200
r = tk.Tk(); r.overrideredirect(True); r.attributes("-topmost", True); r.geometry(f"400x300+{x0}+{y0}")
c = tk.Canvas(r, bg="white", highlightthickness=0); c.pack(fill="both", expand=True)
c.create_text(200, 30, text="screen2webp 시험", font=("Malgun Gothic", 14))
c.create_text(200, 60, text=f"{x0},{y0}", font=("Malgun Gothic", 10), fill="#666666")
box = c.create_rectangle(20, 120, 80, 180, fill="#3b7dd8", outline="")
t0 = time.time()
def step():
    el = time.time() - t0
    if 1.0 <= el <= 4.0:
        x = 20 + (el - 1.0) / 3.0 * 300
        c.coords(box, x, 120, x + 60, 180)
    if el < total: r.after(30, step)
    else: r.destroy()
step(); r.mainloop()
