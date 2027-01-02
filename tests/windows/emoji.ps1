# Run from the repository root on an idle, unlocked Windows desktop:
#   pwsh -NoProfile -File tests/windows/emoji.ps1
# Requires Python 3 with Pillow >= 11.2.1 (capture by HWND). No clipboard reads
# or writes. SendInput is used only while our own fixture sticker is active.
[CmdletBinding()]
param([switch]$SkipBuild)
$ErrorActionPreference = 'Stop'
if (!(Test-Path 'src/guide_stage.rs')) { throw 'Run from the OhMemoJang root.' }
if (!$SkipBuild) {
    cargo build --locked --offline
    if ($LASTEXITCODE) { throw 'Build failed' }
}
$app = (Resolve-Path 'target/debug/ohmemojang.exe').Path
$fixture = Join-Path $PWD "target/emoji-test-$([Guid]::NewGuid())"
$data = Join-Path $fixture 'OhMemoJang/data'
Write-Host "Isolated profile and captures: $fixture"
$previousStage = $env:OHMEMO_STAGE
$previousMode = $env:OHMEMO_STAGE_MODE
try {
    $env:OHMEMO_STAGE = $data
    $env:OHMEMO_STAGE_MODE = 'resize' # One empty, 340 x 330 pt sticker.
    cargo test --locked --offline guide_stage::guide_stage -- --ignored --exact
    if ($LASTEXITCODE -or !(Test-Path "$data/data.db")) { throw 'No sticker fixture' }
} finally {
    $env:OHMEMO_STAGE = $previousStage
    $env:OHMEMO_STAGE_MODE = $previousMode
}

@'
import ctypes as c
from ctypes import wintypes as w
from contextlib import contextmanager
import json, os, sqlite3, subprocess, sys, time
from pathlib import Path
from PIL import ImageGrab

app, root = map(Path, sys.argv[1:])
db = root / 'OhMemoJang/data/data.db'
history = root / 'OhMemoJang/clipboard_history'
history.mkdir()
(history / 'settings.txt').write_text('enabled=false\nclipboy=false\ndefault_on=1\n')
env = dict(os.environ, APPDATA=str(root), LOCALAPPDATA=str(root), OHMEMOJANG_SANDBOX='1')

def read(sql, args=()):
    conn = sqlite3.connect(db.as_uri() + '?mode=ro', uri=True, timeout=2)
    try:
        return json.loads(conn.execute(sql, args).fetchone()[0])
    finally:
        conn.close()

target = read("SELECT value FROM meta WHERE key='workspace'")['session'][0]['note']
u = c.WinDLL('user32', use_last_error=True)
u.SetThreadDpiAwarenessContext(c.c_void_p(-4))
u.GetForegroundWindow.restype = w.HWND
u.GetPropW.restype = w.HANDLE
u.GetPropW.argtypes = [w.HWND, w.LPCWSTR]
enum_cb = c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)

def owner(h):
    pid = w.DWORD()
    u.GetWindowThreadProcessId(w.HWND(h), c.byref(pid))
    return pid.value

def sticker(proc):
    found = []
    @enum_cb
    def visit(h, _):
        if (owner(h) == proc.pid and u.IsWindowVisible(w.HWND(h))
                and u.GetPropW(h, 'OhMemoJang.StickerEdges')):
            found.append(h)
        return True
    for _ in range(120):
        if proc.poll() is not None:
            raise RuntimeError('App exited before opening the sticker')
        u.EnumWindows(visit, 0)
        if found:
            time.sleep(.5)
            return found[0]
        time.sleep(.1)
    raise RuntimeError('No fixture sticker')

@contextmanager
def running():
    proc = subprocess.Popen([str(app)], env=env, creationflags=subprocess.CREATE_NO_WINDOW)
    try:
        h = sticker(proc)
        for _ in range(10):
            if u.GetForegroundWindow() == h:
                break
            u.SetForegroundWindow(w.HWND(h))
            time.sleep(.12)
        if owner(h) != proc.pid or u.GetForegroundWindow() != h:
            raise RuntimeError('Fixture could not take focus. No keys sent.')
        yield proc, h
    finally:
        if proc.poll() is None:
            proc.kill()  # Restart from the already committed SQLite state.
        proc.wait(timeout=8)

def guard():
    if proc.poll() is not None or owner(h) != proc.pid or u.GetForegroundWindow() != h:
        raise RuntimeError('Fixture lost focus. Stopping input.')
    if any(u.GetAsyncKeyState(k) & 0x8000 for k in (1, 2, 16, 17, 18, 91, 92)):
        raise RuntimeError('Mouse button or keyboard modifier held. Stopping input.')

def click(y):
    guard()
    rect = w.RECT()
    if not u.GetClientRect(w.HWND(h), c.byref(rect)):
        raise c.WinError(c.get_last_error())
    at = (round(y * rect.bottom / 330) << 16) | round(25 * rect.right / 340)
    for msg in (0x200, 0x201, 0x202):  # move, press, release without moving the real pointer
        if not u.SendMessageTimeoutW(w.HWND(h), msg, int(msg == 0x201), at, 2, 3000, None):
            raise RuntimeError('Sticker stopped responding')
        time.sleep(.08)

class Keyboard(c.Structure):
    _fields_ = [('vk', w.WORD), ('scan', w.WORD), ('flags', w.DWORD),
                ('time', w.DWORD), ('extra', c.c_size_t)]

class Payload(c.Union):
    _fields_ = [('key', Keyboard), ('mouse', c.c_byte * (32 if c.sizeof(c.c_void_p) == 8 else 24))]

class Input(c.Structure):
    _fields_ = [('type', w.DWORD), ('data', Payload)]

def send(keys):
    guard()
    events = [Input(1, Payload(key=Keyboard(vk, scan, flags | up, 0, 0)))
              for vk, scan, flags in keys for up in (0, 2)]
    packets = (Input * len(events))(*events)
    if u.SendInput(len(events), packets, c.sizeof(Input)) != len(events):
        raise c.WinError(c.get_last_error())
    time.sleep(.14)

def text(value):
    # VK_PACKET, like Win+. One down/up pair per UTF-16 code unit, even
    # when a non-BMP character is split over two successive key presses.
    send((0, unit, 4) for unit in memoryview(value.encode('utf-16-le')).cast('H'))

def key(vk):
    send([(vk, u.MapVirtualKeyW(vk, 0), int(vk != 8))])

def saved(expected):
    for _ in range(60):
        record = read("SELECT rec FROM notes WHERE id=?", (target,))
        actual = record['title'], record['body'], record['document']['tabs'][0]['body']
        if actual == (title, expected, expected):
            print('DB title, body and document match:', ascii(expected), flush=True)
            return
        time.sleep(.12)
    raise AssertionError(f'Expected {title!a}, {expected!a}. Saved {actual!a}')

def capture(name):
    guard()
    # PrintWindow returns solid black for UpdateLayeredWindowIndirect.
    # Only capture the fixture rectangle when the sticker is in front.
    if not u.SetWindowPos(w.HWND(h),w.HWND(-1),0,0,0,0,0x13):
        raise c.WinError(c.get_last_error())
    time.sleep(.2)
    guard()
    rc = w.RECT()
    if not u.GetWindowRect(w.HWND(h), c.byref(rc)):
        raise c.WinError(c.get_last_error())
    u.WindowFromPoint.argtypes = [w.POINT]
    u.WindowFromPoint.restype = w.HWND
    for fx in (0.08, 0.5, 0.92):
        for fy in (0.08, 0.5, 0.92):
            p = w.POINT(int(rc.left+(rc.right-rc.left)*fx), int(rc.top+(rc.bottom-rc.top)*fy))
            if u.WindowFromPoint(p) != h:
                raise RuntimeError(f"Another window covers the fixture: {p.x},{p.y} hwnd={h} actual={u.WindowFromPoint(p)} pid={owner(u.WindowFromPoint(p))}")
    image = ImageGrab.grab(bbox=(rc.left, rc.top, rc.right, rc.bottom), include_layered_windows=True, all_screens=True)
    image.save(root / (name + '.png'))
    w0, h0 = image.size
    body = image.crop((w0 // 30, h0 // 5, w0 * 2 // 3, h0 * 2 // 5))
    red = sum(n for n, (r, g, b) in body.getcolors(body.width * body.height)
              if r > 170 and r - max(g, b) > 80)
    print(name, image.size, 'red pixels in sticker body:', red, flush=True)
    return red >= 5

left, right, end, back, delete = 0x25, 0x27, 0x23, 0x08, 0x2E
prefix = '\uac00\U0001f600\u2764\ufe0f'
skin = '\U0001f44d\U0001f3fd'
job = '\U0001f469\u200d\U0001f4bb'
family = '\U0001f468\u200d\U0001f469\u200d\U0001f467\u200d\U0001f466'
tail = '\ub098'
title = 'T' + skin
before = prefix + skin + job + family + tail
after = prefix + family + skin + job + tail + '!'
with running() as (proc, h):
    click(49)
    text(title + family)
    key(back)
    click(78)
    text(before)
    saved(before)
    color = capture('input')
    for vk in (left, back, left, delete, back): # remove family, job and skin
        key(vk)
    saved(prefix + tail)
    text(family + skin + job)
    key(right)
    text('!')
    saved(after)

with running() as (proc, h):
    click(78)
    key(end)
    text('?')
    saved(after + '?')
    reloaded_color = capture('reload')
if not (color and reloaded_color):
    raise AssertionError('No red heart detected. Inspect input.png and reload.png.')
print('Native emoji input, editing, persistence and color OK')
'@ | python -X utf8 - $app $fixture
if ($LASTEXITCODE) { throw 'Native emoji test failed' }
