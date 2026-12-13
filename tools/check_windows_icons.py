"""Inspect Windows window and executable icons without sending input.

Examples (run in the same desktop session as the app):
    py -I tools/check_windows_icons.py --pid 1234 --require-window "Matt Game Recorder"
    py -I tools/check_windows_icons.py --exe path/to/matt-game-recorder.exe --exe path/to/setup.exe
"""

import argparse
import ctypes as c
from ctypes import wintypes as w
import json
from pathlib import Path
import sys

WM_GETICON = 0x007F
ICON_SLOTS = {"small": 0, "big": 1, "small2": 2}
GCLP_HICON, GCLP_HICONSM = -14, -34
GWL_EXSTYLE = -20
GW_OWNER = 4
WS_EX_TOOLWINDOW, WS_EX_APPWINDOW, WS_EX_NOACTIVATE = 0x80, 0x40000, 0x08000000
SMTO_ABORTIFHUNG, SMTO_ERRORONEXIT = 0x0002, 0x0020
DWMWA_CLOAKED = 14
EnumWindowsCallback = c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)


def bindings(dll, **definitions):
    library = c.WinDLL(dll, use_last_error=True)
    for name, (result, *arguments) in definitions.items():
        function = getattr(library, name)
        function.restype = result
        function.argtypes = arguments
    return library


user32 = bindings(
    "user32",
    EnumWindows=(w.BOOL, EnumWindowsCallback, w.LPARAM),
    GetWindowThreadProcessId=(w.DWORD, w.HWND, c.POINTER(w.DWORD)),
    GetWindowTextW=(c.c_int, w.HWND, w.LPWSTR, c.c_int),
    GetClassNameW=(c.c_int, w.HWND, w.LPWSTR, c.c_int),
    GetWindow=(w.HWND, w.HWND, w.UINT),
    GetWindowLongW=(w.LONG, w.HWND, c.c_int),
    IsWindowVisible=(w.BOOL, w.HWND),
    IsIconic=(w.BOOL, w.HWND),
    GetDpiForWindow=(w.UINT, w.HWND),
    SendMessageTimeoutW=(w.LPARAM, w.HWND, w.UINT, w.WPARAM, w.LPARAM, w.UINT, w.UINT, c.POINTER(c.c_size_t)),
    DestroyIcon=(w.BOOL, w.HICON),
)
class_icon = "GetClassLongPtrW" if c.sizeof(c.c_void_p) == 8 else "GetClassLongW"
get_class_long = getattr(user32, class_icon)
get_class_long.restype = c.c_size_t
get_class_long.argtypes = [w.HWND, c.c_int]
dwmapi = bindings("dwmapi", DwmGetWindowAttribute=(w.LONG, w.HWND, w.DWORD, c.c_void_p, w.DWORD))
shell32 = bindings("shell32", ExtractIconExW=(w.UINT, w.LPCWSTR, c.c_int, c.POINTER(w.HICON), c.POINTER(w.HICON), w.UINT))


def window_icon(hwnd, slot, dpi):
    handle = c.c_size_t()
    c.set_last_error(0)
    if not user32.SendMessageTimeoutW(
        hwnd, WM_GETICON, slot, dpi, SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT, 500, c.byref(handle)
    ):
        return {"error": c.get_last_error()}
    return bool(handle.value)


def windows_for_process(pid):
    windows = []

    @EnumWindowsCallback
    def inspect(hwnd, _):
        window_pid = w.DWORD()
        user32.GetWindowThreadProcessId(hwnd, c.byref(window_pid))
        if window_pid.value != pid:
            return True
        title = c.create_unicode_buffer(512)
        class_name = c.create_unicode_buffer(256)
        user32.GetWindowTextW(hwnd, title, len(title))
        user32.GetClassNameW(hwnd, class_name, len(class_name))
        style = user32.GetWindowLongW(hwnd, GWL_EXSTYLE)
        owner = user32.GetWindow(hwnd, GW_OWNER)
        visible = bool(user32.IsWindowVisible(hwnd))
        cloaked = w.DWORD()
        dwmapi.DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, c.byref(cloaked), c.sizeof(cloaked))
        dpi = user32.GetDpiForWindow(hwnd)
        # Conventional shell candidate, based on Win32 styles and visibility.
        shell_candidate = visible and not cloaked.value and not style & WS_EX_TOOLWINDOW and (
            bool(style & WS_EX_APPWINDOW) or not (owner or style & WS_EX_NOACTIVATE)
        )
        windows.append({
            "hwnd": hex(hwnd),
            "title": title.value,
            "class": class_name.value,
            "visible": visible,
            "minimized": bool(user32.IsIconic(hwnd)),
            "cloaked": bool(cloaked.value),
            "owner": hex(owner) if owner else None,
            "extended_style": f"0x{style & 0xffffffff:08x}",
            "shell_candidate": shell_candidate,
            "dpi": dpi,
            "window_icons": {name: window_icon(hwnd, slot, dpi) for name, slot in ICON_SLOTS.items()},
            "class_icons": {
                "small": bool(get_class_long(hwnd, GCLP_HICONSM)),
                "big": bool(get_class_long(hwnd, GCLP_HICON)),
            },
        })
        return True

    if not user32.EnumWindows(inspect, 0):
        raise c.WinError(c.get_last_error())
    return windows


def executable_icons(path):
    path = str(path.resolve(strict=True))
    groups = shell32.ExtractIconExW(path, -1, None, None, 0)
    large, small = w.HICON(), w.HICON()
    try:
        shell32.ExtractIconExW(path, 0, c.byref(large), c.byref(small), 1)
        return {"path": path, "icon_groups": groups, "big": bool(large), "small": bool(small)}
    finally:
        for icon in (large, small):
            if icon:
                user32.DestroyIcon(icon)


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--pid", type=int, help="Inspect all top-level windows of this process")
    parser.add_argument("--exe", type=Path, action="append", default=[], help="Check icon extraction from a PE file")
    parser.add_argument(
        "--require-window", action="append", default=[],
        help="Require a shell candidate with this exact title and both native window icons",
    )
    args = parser.parse_args()
    if args.pid is None and (args.require_window or not args.exe):
        parser.error("provide --pid for window checks or --exe for executable checks")
    windows = windows_for_process(args.pid) if args.pid is not None else []
    files = [executable_icons(path) for path in args.exe]
    print(json.dumps({"pid": args.pid, "windows": windows, "files": files}, indent=2))
    return int(
        any(
            not any(
                window["title"] == title and window["shell_candidate"]
                and window["window_icons"]["big"] is True and window["window_icons"]["small"] is True
                for window in windows
            )
            for title in args.require_window
        )
        or any(not (file["big"] and file["small"]) for file in files)
    )


if __name__ == "__main__":
    sys.exit(main())
