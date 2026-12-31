"""Small driver for a real editor process on an isolated X11 display."""
import subprocess as sp
import time


def x(*args):
    return sp.check_output(["xdotool", *map(str, args)], timeout=14, text=True).strip()


def key(name):
    x("key", "--clearmodifiers", name)
    time.sleep(.36)


class Window:
    def __init__(self, binary, workspace, source, env):
        self.proc = sp.Popen([binary, workspace, source], env=env)

    def __enter__(self):
        try:
            self.win = x("search", "--sync", "--onlyvisible", "--pid", self.proc.pid,
                         "--name", "^SIGIL$").splitlines()[0]
            x("windowfocus", self.win)
            time.sleep(1.5)
            return self
        except BaseException:
            self.close()
            raise

    def click(self, a, b):
        x("mousemove", "--window", self.win, a, b)
        time.sleep(.25)
        x("click", 1)
        time.sleep(.6)

    def wait(self, check, message):
        for _ in range(75):
            assert self.proc.poll() is None, "SIGIL exited"
            if check():
                return
            time.sleep(.1)
        raise AssertionError(message)

    def close(self):
        self.proc.terminate()
        try:
            self.proc.wait(timeout=6)
        except sp.TimeoutExpired:
            self.proc.kill()
            self.proc.wait()

    def __exit__(self, *_):
        self.close()
