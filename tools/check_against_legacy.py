"""Compare Jkeyboard's stable formats and converter with the OpenKey-derived C++ reference code."""
import argparse
import itertools
import pathlib
import re
import subprocess
import tempfile

PROJECT = pathlib.Path(__file__).resolve().parents[1]
WORKSPACE = PROJECT.parent
LEGACY = None
ENGINE = None
WIN32 = None
COMPILER = None

ORACLE = r"""
#include <iostream>
#include <iterator>
#include <fcntl.h>
#include <io.h>
#include <windows.h>
#include "ConvertTool.h"
#include "Engine.h"
#include "ConfigBackup.h"

int main(int argc, char** argv) {
    _setmode(_fileno(stdin), _O_BINARY);
    _setmode(_fileno(stdout), _O_BINARY);
    if (argc == 2 && std::string(argv[1]) == "fixture") {
        std::vector<ConfigBackup::Entry> entries{
            {0, REG_DWORD, L"vLanguage", {1, 0, 0, 0}},
            {1, REG_SZ, L"Rules", {'F', 0, '1', 0, 0, 0}},
            {2, REG_BINARY, L"Data", {0, 0xff, 0x80, 0x01}},
        };
        auto file = ConfigBackup::encode(entries);
        std::cout.write(reinterpret_cast<const char*>(file.data()), file.size());
        return 0;
    }
    if (argc == 4 && std::string(argv[1]) == "compose") {
        vInputType = std::stoi(argv[2]);
        const int flags = std::stoi(argv[3]);
        vLanguage = 1;
        vCodeTable = 0;
        vCheckSpelling = flags & 1;
        vRestoreIfWrongSpelling = flags & 2;
        vUseModernOrthography = flags & 4;
        vUpperCaseFirstChar = flags & 8;
        vQuickStartConsonant = flags & 16;
        vQuickEndConsonant = flags & 32;
        vQuickTelex = flags & 64;
        auto* state = static_cast<vKeyHookState*>(vKeyInit());
        std::wstring output;
        char ch;
        while (std::cin.get(ch)) {
            auto it = _characterMap.find(static_cast<unsigned char>(ch));
            if (ch != '\n' && ch != '\b' && it == _characterMap.end()) return 3;
            const Uint32 data = ch == '\n' ? KEY_ENTER : ch == '\b' ? KEY_DELETE : it->second;
            vKeyHandleEvent(Keyboard, KeyDown, static_cast<Uint16>(data), data & CAPS_MASK ? 1 : 0);
            if (state->code == vDoNothing) {
                if (ch == '\b') {if (!output.empty()) output.pop_back();}
                else output.push_back(ch);
                continue;
            }
            if (state->backspaceCount > output.size()) return 4;
            output.resize(output.size() - state->backspaceCount);
            for (int i = state->newCharCount-1; i>=0; --i) {
                const auto code = state->charData[i];
                auto unit = (code & (CHAR_CODE_MASK | PURE_CHARACTER_MASK)) ? static_cast<Uint16>(code) : keyCodeToCharacter(code);
                output.push_back(unit ? unit : static_cast<Uint16>(code));
            }
            if (state->code == vRestore || state->code == vRestoreAndStartNewSession) {
                output.push_back(ch);
                if (state->code == vRestoreAndStartNewSession) startNewSession();
            }
        }
        std::cout << wideStringToUtf8(output);
        return 0;
    }
    if (argc != 4) return 2;
    convertToolFromCode = std::stoi(argv[1]);
    convertToolToCode = std::stoi(argv[2]);
    const int flags = std::stoi(argv[3]);
    convertToolToAllCaps = flags & 1;
    convertToolToAllNonCaps = flags & 2;
    convertToolToCapsFirstLetter = flags & 4;
    convertToolToCapsEachWord = flags & 8;
    convertToolRemoveMark = flags & 16;
    std::string input((std::istreambuf_iterator<char>(std::cin)), std::istreambuf_iterator<char>());
    try {
        std::cout << convertUtil(input);
    } catch (const std::range_error&) {
        return 42;
    }
}
"""


def build_oracle(directory):
    test = (LEGACY / "tests/symbol_case_test.cpp").read_text(encoding="utf-8")
    globals_ = re.findall(r"^int v\w+=0;$", test, re.M)
    if not globals_:
        raise ValueError("legacy globals missing")
    source = directory / "reference.cpp"
    source.write_text("\n".join(globals_) + "\n" + ORACLE, encoding="utf-8")
    exe = directory / "reference.exe"
    units = ["Engine.cpp", "Vietnamese.cpp", "ConvertTool.cpp", "Macro.cpp", "SmartSwitchKey.cpp"]
    subprocess.run(
        [COMPILER, "-std=c++14", "-static", "-DUNICODE", "-D_UNICODE",
         "-I", ENGINE, "-I", WIN32, source, *(ENGINE / unit for unit in units),
         "-o", exe, "-ladvapi32"],
        check=True,
    )
    return exe


def run(exe, args, data=b"", check=True):
    return subprocess.run(
        [exe, *map(str, args)], input=data, capture_output=True, check=check, timeout=15,
    )


def compare(reference, rust, directory):
    sample = (
        "Tiếng Việt, Trường Sa và Hoàng Sa. Đường Nguyễn Huệ! Ành ấy? "
        "chị Tâm; cộng đồng, cộng hòa. Bảy bậc: ÁÀẢÃẠ ĂẮẰẲẴẶ ÂẤẦẨẪẬ\n"
        "eéèẻẽẹ ÊẾỀỂỄỆ iíìỉĩị oóòỏõọ ÔỐỒỔỖỘ ƠỚỜỞỠỢ uúùủũụ ƯỨỪỬỮỰ yýỳỷỹỵ đĐ. "
        "anh@yeu.example, OK. https://example.com/Ành; 123 !?\r\n"
        "Kết thúc với dấu: ệ"
    ).encode("utf-8")
    inputs = [sample] + [run(reference, [0, code, 0], sample).stdout for code in range(1, 5)]
    count = 0
    invalid_legacy_output = []
    for source, destination, flags in itertools.product(range(5), range(5), [0, 1, 2, 4, 8, 16, 17, 20]):
        data = inputs[source]
        legacy_output = run(reference, [source, destination, flags], data, check=False)
        actual = run(rust, ["convert", source, destination, flags], data).stdout
        if legacy_output.returncode == 42:
            assert "\ufffd" in actual.decode("utf-8")
            invalid_legacy_output.append((source, destination, flags))
            continue
        legacy_output.check_returncode()
        expected = legacy_output.stdout
        if actual != expected:
            index = next((i for i, (a, b) in enumerate(zip(actual, expected)) if a != b),
                         min(len(actual), len(expected)))
            raise AssertionError(
                f"convert ({source}, {destination}, {flags}) at byte {index}: "
                f"Rust {actual[index:index+24]!r}, legacy {expected[index:index+24]!r}"
            )
        count += 1
    fixture = directory / "original.jlzcfg"
    fixture.write_bytes(run(reference, ["fixture"]).stdout)
    inspected = run(rust, ["inspect-backup", fixture]).stdout
    assert b"3." in inspected, inspected
    corrupted = bytearray(fixture.read_bytes())
    corrupted[-1] ^= 1
    fixture.write_bytes(corrupted)
    assert run(rust, ["inspect-backup", fixture], check=False).returncode != 0
    print(f"PASS {count} converter cases and 2 backup validity cases against legacy C++.")
    if invalid_legacy_output:
        print(f"Legacy raised invalid UTF-16 errors in {len(invalid_legacy_output)} cases; "
              f"Rust emitted valid UTF-8 with replacement characters: {invalid_legacy_output}.")


def compare_typing(reference, rust):
    groups = [
        (0, 3, ["tieengs ", "Vieetj ", "Tooi ", "yeeu ", "hoaf ", "quyeenf ",
                "nguowif ", "dduowngf ", "dduwowngf ", "Nguyeenx ", "thuowng ",
                "nghieeng ", "chaof ", "chaox ", "suas ", "bawn ", "thuws ",
                "Thuys ", "casc ", "nhuwngx ", "thuowcs ", "quas ", "gif ",
                "khoong ", "khuyr ", "bawngs ", "ddas ", "truwowngf ",
                "thuaxn ", "truooingf ", "phuowng ", "toois ", "aasy ",
                "asf ", "ass ", "hoafz ", "baasj ", "moons ", "cos ",
                "nguoif ", "online ", "hello ", "software ", "search "]),
        (0, 3, ["as \bf ", "tieengs  \b\bf ", "chaof \bs "]),
        (0, 11, ["anh@yeu ", "vieets. tieeps ", "cau. moi ", "mail@viethoa ", "test? tieeps "]),
        (0, 35, ["ok ", "OK ", "bak ", "hag "]),
        (0, 7, ["hoaf ", "Thuyr ", "khoer ", "thuwowngr "]),
        (0, 67, ["cc ", "gg ", "kk ", "nn ", "qq ", "pp ", "tt "]),
        (1, 3, ["Vie6t5 ", "Tie6ng1 ", "Thu7o7ng2 ", "Thuong72 ", "da9ng85 ", "hoa2 ",
                "cho2 ", "d9a6y1 ", "a81 ", "hie63u ", "Nguye6n4 "]),
        (2, 3, ["w ", "Chaof ", "huwowsng "]),
        (3, 3, ["w ", "Chaof ", "huwowsng "]),
    ]
    passed = 0
    different = []
    for method, flags, samples in groups:
        for sample in samples:
            data = sample.encode("ascii")
            original = run(reference, ["compose", method, flags], data).stdout.decode("utf-8")
            migrated = run(rust, ["compose", method, flags], data).stdout.decode("utf-8")
            if original == migrated:
                passed += 1
            else:
                different.append((method, flags, sample, original, migrated))
    print(f"Typing match: {passed}/{passed + len(different)}.")
    for method, flags, sample, original, migrated in different:
        line = f"  {method}/{flags} {sample!r}: legacy {original!r}, Rust {migrated!r}"
        print(line.encode("ascii", "backslashreplace").decode("ascii"))
    return different


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("executable", type=pathlib.Path)
    parser.add_argument("--reference-source", type=pathlib.Path, required=True)
    parser.add_argument("--compiler", type=pathlib.Path, required=True)
    parser.add_argument("--typing", action="store_true")
    args = parser.parse_args()
    LEGACY = args.reference_source.resolve()
    ENGINE = LEGACY / "Sources/OpenKey/engine"
    WIN32 = LEGACY / "Sources/OpenKey/win32/OpenKey/OpenKey"
    COMPILER = args.compiler.resolve()
    with tempfile.TemporaryDirectory(prefix="jkeyboard-compare-") as scratch:
        directory = pathlib.Path(scratch)
        reference=build_oracle(directory)
        if args.typing:
            if compare_typing(reference,args.executable.resolve()):
                raise SystemExit(1)
        else:
            compare(reference, args.executable.resolve(), directory)
