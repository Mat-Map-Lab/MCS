"""An example MCS plugin with a window of its own (tkinter, which comes with Python).

The window needs the main thread, so MCS's messages are read on another one and handed over in a
queue. Closing the window only hides it: "Open window" in MCS sends `show`, which brings it back.
"""

import queue
import threading
import tkinter as tk

from mcs_plugin import Mcs

mcs = Mcs()
todo = queue.Queue()  # what the window's thread has to do


@mcs.on("hello")
def hello(msg):
    if "telemetry" not in msg["granted"]:
        return mcs.status("Needs the telemetry permission (SETTINGS > Plugins)")
    mcs.send({"type": "subscribe", "topics": ["telemetry"], "hz": 2})
    mcs.status("Running")


@mcs.on("telemetry")
def telemetry(msg):
    v = next((v for v in msg["vehicles"] if v["connected"]), None)
    if v:
        text = f"{v['altRel']:.1f} m"
        todo.put(lambda: altitude.config(text=text))


@mcs.on("show")
def show(_msg):
    def front():
        window.deiconify()
        window.lift()
        window.focus_force()

    todo.put(front)


def listen():
    mcs.run()  # until MCS says stop or closes
    todo.put(window.destroy)


def work():
    while not todo.empty():
        todo.get()()
        if not alive():
            return
    window.after(100, work)


def alive():
    try:
        return bool(window.winfo_exists())
    except tk.TclError:
        return False


window = tk.Tk()
window.title("Altitude - MCS plugin")
window.geometry("260x110")
window.protocol("WM_DELETE_WINDOW", window.withdraw)
altitude = tk.Label(window, text="No vehicle", font=("", 28))
altitude.pack(expand=True)
window.withdraw()  # until MCS asks for it
threading.Thread(target=listen, daemon=True).start()
work()
window.mainloop()
