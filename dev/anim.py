"""시험용: (200,200)에 400x300 창을 띄워 3초 동안 네모를 움직이고 그 뒤로는 가만히 있는다."""
import ctypes, sys, time, tkinter as tk
ctypes.windll.shcore.SetProcessDpiAwareness(2)
total = float(sys.argv[1]) if len(sys.argv) > 1 else 7
r = tk.Tk(); r.overrideredirect(True); r.attributes("-topmost", True); r.geometry("400x300+200+200")
c = tk.Canvas(r, bg="white", highlightthickness=0); c.pack(fill="both", expand=True)
c.create_text(200, 30, text="screen2webp 시험", font=("Malgun Gothic", 14))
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
