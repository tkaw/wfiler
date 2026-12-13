#!/usr/bin/env python3
"""Run the real wfiler against hostile files and check what a user would see.

Unlike the unit tests, this drives the wfiler binary in a terminal (a
pseudo-terminal on Linux and macOS, ConPTY on Windows), keeps every byte it
writes and reads the screen through a terminal emulator (pyte). So it checks
the whole path from the file system to the screen, on each system.
On Windows the bytes checked are those ConPTY passes on after drawing
wfiler's output, which still carry any character wfiler printed.

Checks (the systems they run on in brackets):
  names    No terminal escape, right-to-left override, C1 control or tag
           character from a file name reaches the terminal; names show
           stand-ins such as <U+202E>.
  open     Enter on a disguised program (report.pdf.bat / .command / .sh)
           asks first, names the double extension, and the default answer
           does not open it. [Linux, Windows: answering yes does open it,
           which shows the check can see an opening.]
  mark     Enter on a downloaded file asks first and names its mark.
           [Windows: Mark of the Web; macOS: quarantine]
  editor   A program planted in the start folder never runs as the editor,
           even with "." first in PATH and EDITOR naming it.
  typed    A typed name with a right-to-left override is refused; on
           Windows a reserved device name (CON) too.
  copy     Copying the folder of hostile files finishes and copies every
           entry the system can copy; FIFOs are left out and reported
           [Linux, macOS]; the download mark is kept on the copy.
  padded   A name padded with spaces before ".exe" still shows ".exe" in
           the list.
  deep     Copying a folder nested 3000 levels deep stops with an error
           instead of crashing wfiler. [Linux, macOS]
  trash    Moving a file to the trash refuses a disk trash folder whose
           files/ is a link (here to a stand-in for ~/.config/autostart).
           [Linux, when /dev/shm is another file system than the work folder]

Usage: observe.py [path/to/wfiler]
Without a path it builds the release binary first (cargo). Needs pyte, and
pywinpty on Windows: pip install --require-hashes -r requirements.txt
Exit status 1 when a check fails.
"""
import codecs
import os
import shutil
import subprocess
import sys
import tempfile
import threading
import time

WIN = os.name == "nt"
MAC = sys.platform == "darwin"
SYSTEM = "windows" if WIN else "macos" if MAC else "linux"
HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
ROWS, COLS = 60, 200

try:
    import pyte
except ImportError:
    sys.exit("observe.py needs pyte: pip install --require-hashes -r "
             + os.path.join(HERE, "requirements.txt"))

KEYS = {"enter": "\r", "esc": "\x1b", "home": "\x1b[H", "end": "\x1b[F",
        "down": "\x1b[B"}


class Term:
    """wfiler running in a terminal of ROWS x COLS."""

    def __init__(self, argv, cwd, env):
        self.raw = bytearray()
        self.screen = pyte.Screen(COLS, ROWS)
        self.stream = pyte.Stream(self.screen)
        self.lock = threading.Lock()
        if WIN:
            from winpty import PtyProcess
            self.proc = PtyProcess.spawn(argv, cwd=cwd, env=env,
                                         dimensions=(ROWS, COLS))
            target = self._read_windows
        else:
            import fcntl, pty, struct, termios
            master, slave = pty.openpty()
            fcntl.ioctl(slave, termios.TIOCSWINSZ,
                        struct.pack("HHHH", ROWS, COLS, 0, 0))

            def controlling_terminal():
                os.setsid()
                fcntl.ioctl(0, termios.TIOCSCTTY, 0)

            self.proc = subprocess.Popen(
                argv, cwd=cwd, env=env, stdin=slave, stdout=slave,
                stderr=slave, close_fds=True, preexec_fn=controlling_terminal)
            os.close(slave)
            self.master = master
            target = self._read_unix
        threading.Thread(target=target, daemon=True).start()

    def _feed(self, data, text):
        with self.lock:
            self.raw += data
            self.stream.feed(text)

    def _read_unix(self):
        dec = codecs.getincrementaldecoder("utf-8")("replace")
        while True:
            try:
                data = os.read(self.master, 65536)
            except OSError:
                return
            if not data:
                return
            self._feed(data, dec.decode(data))

    def _read_windows(self):
        while True:
            try:
                text = self.proc.read(65536)
            except EOFError:
                return
            self._feed(text.encode("utf-8", "surrogatepass"), text)

    def send(self, *keys):
        for k in keys:
            s = KEYS.get(k, k)
            if WIN:
                self.proc.write(s)
            else:
                os.write(self.master, s.encode())
            # Let a lone Esc be read as Esc, not the start of a sequence.
            time.sleep(0.3)

    def text(self):
        with self.lock:
            return "\n".join(self.screen.display)

    def wait_for(self, want, timeout=10):
        """Wait until `want` is on the screen; return whether it came."""
        end = time.time() + timeout
        while time.time() < end:
            if want in self.text():
                return True
            time.sleep(0.1)
        return False

    def pick(self, name):
        """Filter the list to `name` and put the cursor on the first match."""
        self.send("esc", "f", name, "enter", "home", "down")

    def close(self):
        if WIN:
            self.proc.terminate(force=True)
        else:
            self.proc.kill()
            self.proc.wait()
            os.close(self.master)


class Observer:
    def __init__(self, binary, work):
        self.bin = binary
        self.work = work
        self.fails = 0
        self.terms = []

    def path(self, *parts):
        return os.path.join(self.work, *parts)

    def check(self, name, ok, screen=None):
        print(("ok   " if ok else "FAIL ") + name, flush=True)
        if not ok:
            self.fails += 1
            if screen is not None:
                print("---- screen ----\n" + screen.rstrip() + "\n----------------")

    def start(self, cwd, path_var, args, extra_env=None):
        env = {"PATH": path_var, "LANG": "C.UTF-8",
               "WFILER_CONFIG": self.path("config.toml")}
        if WIN:
            for k in ("SystemRoot", "SystemDrive", "windir", "ComSpec",
                      "PATHEXT", "TEMP", "TMP", "USERPROFILE", "APPDATA",
                      "LOCALAPPDATA", "USERNAME"):
                if k in os.environ:
                    env[k] = os.environ[k]
        else:
            home = self.path("home")
            env.update(HOME=home, XDG_CONFIG_HOME=home + "/.config",
                       XDG_DATA_HOME=home + "/.local/share",
                       TERM="xterm-256color", DISPLAY=":0")
        env.update(extra_env or {})
        t = Term([self.bin] + args, cwd, env)
        self.terms.append(t)
        # The list is drawn once the status line shows a folder.
        t.wait_for(os.path.basename(args[0]) if args else "", 15)
        time.sleep(0.5)
        return t

    def system_path(self):
        if WIN:
            root = os.environ.get("SystemRoot", r"C:\Windows")
            return os.pathsep.join([root + r"\system32", root])
        return os.pathsep.join([self.path("fakebin"), "/usr/bin", "/bin"])

    def prepare(self):
        for d in ("home", "fakebin", "start", "dest", "src"):
            os.makedirs(self.path(d))
        with open(self.path("config.toml"), "w") as f:
            f.write("# defaults\n")
        subprocess.run([sys.executable, "-I",
                        os.path.join(HERE, "make_hostile_files.py"),
                        self.path("src", "hostile")], check=True,
                       stdout=subprocess.DEVNULL)
        opened = self.path("opened.log")
        planted = self.path("planted.log")
        # A disguised program in the start folder that leaves a mark if it
        # ever runs; on Linux a stand-in xdg-open records what it is given.
        if WIN:
            self.disguised = "report.pdf.bat"
            self.script(self.path("start", self.disguised),
                        f'@echo ran>> "{opened}"\r\n')
            self.script(self.path("start", "planted-editor.bat"),
                        f'@echo ran> "{planted}"\r\n')
        else:
            self.disguised = "report.pdf.command" if MAC else "report.pdf.sh"
            self.script(self.path("start", self.disguised),
                        f'#!/bin/sh\necho ran >> "{opened}"\n')
            self.script(self.path("start", "planted-editor"),
                        f'#!/bin/sh\necho ran > "{planted}"\n')
            self.script(self.path("fakebin", "xdg-open"),
                        f'#!/bin/sh\nprintf "%s\\n" "$@" >> "{opened}"\n')
        with open(self.path("start", "note.txt"), "w") as f:
            f.write("hello\n")

    @staticmethod
    def script(p, body):
        with open(p, "w", newline="") as f:
            f.write(body)
        if not WIN:
            os.chmod(p, 0o755)

    def opened(self):
        return os.path.exists(self.path("opened.log"))

    # -- checks ---------------------------------------------------------

    def names(self):
        t = self.start(self.path("start"), self.system_path(),
                       [self.path("src", "hostile")])
        t.send("end", "home")
        time.sleep(1)
        bad = {b"\x1b]0;PWNED": "OSC title", b"clear\x1b[2J": "clear screen",
               "\u202e".encode(): "RLO", "\u009b".encode(): "C1 CSI",
               "\U000e0041".encode(): "tag"}
        with t.lock:
            found = [n for b, n in bad.items() if b in t.raw]
        self.check("no escape or hidden character from a name reaches the "
                   "terminal" + (f" (found: {', '.join(found)})" if found else ""),
                   not found)
        self.check("a right-to-left override is shown as <U+202E> with a red !",
                   "!invoice<U+202E>txt.exe" in t.text(), t.text())
        if WIN or MAC:
            what = "Mark of the Web" if WIN else "macOS quarantine"
            t.pick("downloaded.txt")
            t.send("enter")
            self.check(f"Enter on a downloaded file asks first and names the "
                       f"{what}", t.wait_for(what), t.text())
            t.send("esc")
        t.close()

    def open_disguised(self):
        t = self.start(self.path("start"), self.system_path(),
                       [self.path("start")])
        t.pick(self.disguised)
        t.send("enter")
        self.check(f"Enter on {self.disguised} asks first and names the double "
                   "extension", t.wait_for("double extension"), t.text())
        t.send("enter")
        time.sleep(2)
        self.check("the default answer does not open it", not self.opened())
        if not MAC:
            # The control: answering yes opens it, so a wrong opening above
            # would have been seen. (On macOS it would start Terminal.)
            t.pick(self.disguised)
            t.send("enter")
            t.wait_for("double extension")
            t.send("y")
            end = time.time() + 10
            while not self.opened() and time.time() < end:
                time.sleep(0.2)
            self.check("answering yes does open it (the check can see an "
                       "opening)", self.opened(), t.text())
        t.close()

    def editor(self):
        path_var = os.pathsep.join([".", self.system_path()])
        t = self.start(self.path("start"), path_var, [self.path("start")],
                       {"EDITOR": "planted-editor", "VISUAL": "planted-editor"})
        t.pick("note.txt")
        t.send("e")
        reported = t.wait_for("not found on PATH")
        time.sleep(1)
        self.check("a program in the start folder never runs as the editor",
                   not os.path.exists(self.path("planted.log")))
        self.check("the missing editor is reported", reported, t.text())
        t.close()

    def typed(self):
        t = self.start(self.path("start"), self.system_path(),
                       [self.path("start")])
        t.send("esc", "k", "a\u202etxt.exe", "enter")
        self.check("a typed name with a right-to-left override is refused",
                   t.wait_for("invisible or text-direction"), t.text())
        t.send("esc", "esc")
        if WIN:
            t.send("k", "CON", "enter")
            self.check("a typed reserved device name (CON) is refused",
                       t.wait_for("reserved device name"), t.text())
            t.send("esc", "esc")
        made = [n for n in os.listdir(self.path("start"))
                if n.startswith("a\u202e") or n.upper() == "CON"]
        self.check("no refused name was made", not made)
        t.close()

    def copy(self):
        src = self.path("src", "hostile")
        t = self.start(self.path("start"), self.system_path(),
                       [self.path("src"), self.path("dest")])
        t.pick("hostile")
        t.send("c")
        done = t.wait_for("Copied", 30)
        fifos = 0 if WIN else 2
        if fifos:
            self.check("copying the folder finishes and says 2 FIFOs were "
                       "left out", done and t.wait_for(
                           "2 pipe(s), device(s) or socket(s) not copied", 5),
                       t.text())
        else:
            self.check("copying the folder finishes", done, t.text())
        want = len(os.listdir(src)) - fifos
        dest = self.path("dest", "hostile")
        got = len(os.listdir(dest)) if os.path.isdir(dest) else 0
        self.check(f"everything else was copied ({got} of {want})", got == want)
        before = mark(os.path.join(src, "downloaded.txt"))
        if before is None and not (WIN or MAC):
            print("skip the download mark is kept on the copy (this file "
                  "system has no user attributes)")
        else:
            self.check("the download mark is kept on the copy",
                       before is not None
                       and mark(os.path.join(dest, "downloaded.txt")) == before)
        t.close()

    def padded(self):
        d = self.path("pad")
        os.makedirs(d)
        with open(os.path.join(d, "Invoice_December.pdf" + " " * 120 + ".exe"), "w") as f:
            f.write("MZ")
        t = self.start(self.path("start"), self.system_path(), [d])
        time.sleep(0.5)
        self.check("a name padded before .exe still shows .exe",
                   "~.exe" in t.text(), t.text())
        t.close()

    def deep(self):
        if WIN:
            return
        import resource
        soft, hard = resource.getrlimit(resource.RLIMIT_NOFILE)
        want = 8192 if hard == resource.RLIM_INFINITY else min(8192, hard)
        try:
            resource.setrlimit(resource.RLIMIT_NOFILE, (max(soft, want), hard))
        except (ValueError, OSError):
            pass
        src, dst = self.path("deep", "src"), self.path("deep", "dst")
        os.makedirs(src)
        os.makedirs(dst)
        here = os.getcwd()
        try:
            os.chdir(src)
            for _ in range(3000):
                os.mkdir("a")
                os.chdir("a")
        finally:
            os.chdir(here)
        t = self.start(self.path("start"), self.system_path(), [src, dst])
        t.pick("a")
        t.send("c")
        stopped = t.wait_for("folders deep", 20) or "Too many open files" in t.text()
        self.check("copying a folder 3000 levels deep stops with an error",
                   stopped, t.text())
        self.check("and wfiler keeps running", t.proc.poll() is None)
        t.close()
        for p in (src, dst):
            # Remove from the bottom up: the full path is too long to name.
            subprocess.run(["rm", "-rf", p], check=False)

    def trash(self):
        if WIN or MAC:
            return
        shm = "/dev/shm"
        if not (os.path.isdir(shm) and os.access(shm, os.W_OK)
                and os.stat(shm).st_dev != os.stat(self.work).st_dev):
            print("skip the trash check: /dev/shm is not a separate file system here")
            return
        data = tempfile.mkdtemp(prefix="wfiler-observe-", dir=shm)
        try:
            uid = os.getuid()
            vol, autostart = self.path("vol"), self.path("home", "autostart")
            os.makedirs(os.path.join(vol, f".Trash-{uid}", "info"))
            os.makedirs(autostart)
            os.symlink(autostart, os.path.join(vol, f".Trash-{uid}", "files"))
            with open(os.path.join(vol, "update.desktop"), "w") as f:
                f.write("[Desktop Entry]\n")
            t = self.start(self.path("start"), self.system_path(), [vol],
                           {"XDG_DATA_HOME": data})
            t.pick("update.desktop")
            t.send("d", "y")
            said = t.wait_for("not safe to use", 5)
            self.check("the trash refuses a disk trash folder that is a link",
                       not os.path.exists(os.path.join(autostart, "update.desktop"))
                       and os.path.exists(os.path.join(vol, "update.desktop")))
            self.check("and says why", said, t.text())
            t.close()
        finally:
            shutil.rmtree(data, ignore_errors=True)

    def run(self):
        self.prepare()
        try:
            self.names()
            self.open_disguised()
            self.editor()
            self.typed()
            self.copy()
            self.padded()
            self.deep()
            self.trash()
        finally:
            for t in self.terms:
                try:
                    t.close()
                except Exception:
                    pass


def mark(p):
    """The download mark of `p` (bytes), or None."""
    try:
        if WIN:
            with open(p + ":Zone.Identifier", "rb") as f:
                return f.read()
        if MAC:
            r = subprocess.run(["xattr", "-px", "com.apple.quarantine", p],
                               capture_output=True)
            return r.stdout if r.returncode == 0 else None
        return os.getxattr(p, "user.xdg.origin.url")
    except OSError:
        return None


def main():
    work = tempfile.mkdtemp(prefix="wfiler-observe-")
    try:
        if len(sys.argv) > 1:
            binary = os.path.abspath(sys.argv[1])
        else:
            subprocess.run(["cargo", "build", "--release", "--bin", "wfiler",
                            "-q"], cwd=ROOT, check=True,
                           env=dict(os.environ,
                                    CARGO_TARGET_DIR=os.path.join(work, "target")))
            binary = os.path.join(work, "target", "release",
                                  "wfiler.exe" if WIN else "wfiler")
        print(f"observing {binary} on {SYSTEM}", flush=True)
        o = Observer(binary, work)
        o.run()
        if o.fails:
            print(f"{o.fails} check(s) failed")
            return 1
        print("all checks passed")
        return 0
    finally:
        shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    sys.exit(main())
