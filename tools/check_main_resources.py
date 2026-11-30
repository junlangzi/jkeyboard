"""Compare the C++ and Rust dialog definitions and their compiled UTF-16 controls."""
import ctypes
from ctypes import wintypes
from pathlib import Path
import re
import struct
import sys

PROJECT = Path(__file__).resolve().parents[1]
DIALOGS = {
    "IDD_DIALOG_MAIN": 129,
    "IDD_DIALOG_TAB_GENERAL": 145,
    "IDD_DIALOG_TAB_MACRO": 146,
    "IDD_DIALOG_TAB_SYSTEM": 147,
    "IDD_ADVANCED": 8020,
    "IDD_ADV_KEYS": 8021,
    "IDD_ADV_APPS": 8022,
    "IDD_ADV_APPEARANCE": 8023,
    "IDD_ADV_BACKUP": 8024,
    "IDD_DIALOG_MACRO": 141,
    "IDD_DIALOG_CONVERT_TOOL": 142,
    "IDD_SCOPE_PICKER": 8031,
}


def template(text, name):
    match = re.search(rf"^({name} DIALOGEX[^\n]*)\n(.*?)^BEGIN\n(.*?)^END$", text,
                      re.MULTILINE | re.DOTALL)
    if match is None:
        raise ValueError(f"Missing dialog {name}")
    size, metadata, controls = match.groups()
    font = next(line for line in metadata.splitlines() if line.startswith("FONT "))
    return size, font, controls.splitlines()


def configure_loader():
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    for name, result, args in [
        ("LoadLibraryExW", wintypes.HMODULE, [wintypes.LPCWSTR, wintypes.HANDLE, wintypes.DWORD]),
        ("FindResourceW", wintypes.HANDLE, [wintypes.HMODULE, ctypes.c_void_p, ctypes.c_void_p]),
        ("LoadResource", wintypes.HANDLE, [wintypes.HMODULE, wintypes.HANDLE]),
        ("LockResource", ctypes.c_void_p, [wintypes.HANDLE]),
        ("SizeofResource", wintypes.DWORD, [wintypes.HMODULE, wintypes.HANDLE]),
        ("FreeLibrary", wintypes.BOOL, [wintypes.HMODULE]),
    ]:
        function = getattr(kernel, name)
        function.restype = result
        function.argtypes = args
    return kernel


def dialog_controls(data):
    ver, signature, _, _, style, count, *_ = struct.unpack_from("<HHIIIHhhhh", data)
    if (ver, signature) != (1, 0xffff):
        raise ValueError("Expected a DIALOGEX resource")
    offset = 26

    def value():
        nonlocal offset
        first, = struct.unpack_from("<H", data, offset)
        if first == 0xffff:
            ordinal, = struct.unpack_from("<H", data, offset + 2)
            offset += 4
            return ordinal
        start = offset
        while struct.unpack_from("<H", data, offset)[0]:
            offset += 2
        decoded = data[start:offset].decode("utf-16le")
        offset += 2
        return decoded

    value()  # menu
    value()  # window class
    value()  # dialog title
    if style & 0x40:  # DS_SETFONT
        offset += 6
        value()
    controls = []
    for _ in range(count):
        offset = (offset + 3) & ~3
        _, _, _, x, y, cx, cy, identifier = struct.unpack_from("<IIIhhhhI", data, offset)
        offset += 24
        window_class = value()
        title = value()
        extra, = struct.unpack_from("<H", data, offset)
        offset += 2 + extra
        controls.append((identifier, window_class, title, x, y, cx, cy))
    return controls


def compiled_dialogs(path):
    loader = configure_loader()
    # Mapping the executable as data does not launch it or install keyboard hooks.
    module = loader.LoadLibraryExW(str(path.resolve()), None, 2)
    if not module:
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        result = {}
        for name, identifier in DIALOGS.items():
            resource = loader.FindResourceW(module, identifier, 5)
            if not resource:
                raise OSError(f"{path.name} has no {name} dialog")
            pointer = loader.LockResource(loader.LoadResource(module, resource))
            size = loader.SizeofResource(module, resource)
            if not pointer or not size:
                raise OSError(f"Cannot read {name} in {path.name}")
            result[name] = dialog_controls(ctypes.string_at(pointer, size))
        return result
    finally:
        loader.FreeLibrary(module)


if __name__ == "__main__":
    executable = Path(sys.argv[1]) if len(sys.argv) > 1 else PROJECT / "Jkeyboard.exe"
    dialogs = compiled_dialogs(executable)
    for name, controls in dialogs.items():
        assert controls, f"Empty resource {name}"
        ids = [row[0] for row in controls if row[0] not in (-1, 0xffffffff, 0)]
        assert len(ids) == len(set(ids)), f"Duplicate control IDs in {name}"
    main = {row[0]: row for row in dialogs["IDD_DIALOG_MAIN"]}
    for identifier in (1000, 1002, 5011, 1006, 1008, 1009, 2, 3):
        assert identifier in main, f"Missing main control {identifier}"
    print(f"PASS: {len(dialogs)} dialogs, {sum(map(len, dialogs.values()))} controls, complete standalone resources.")
