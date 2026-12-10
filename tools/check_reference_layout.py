"""Compare compiled dialog geometry/captions/fonts with a captured reference EXE.
The reference EXE is mapped as resource data, never executed.
"""
import argparse, ctypes, hashlib, json, re, struct
from pathlib import Path
from check_main_resources import DIALOGS, configure_loader, dialog_controls
PROJECT = Path(__file__).resolve().parents[1]

def extract(path):
    loader = configure_loader(); module = loader.LoadLibraryExW(str(path.resolve()), None, 2)
    if not module: raise ctypes.WinError(ctypes.get_last_error())
    result = {}
    try:
        for name, identifier in DIALOGS.items():
            resource = loader.FindResourceW(module, identifier, 5)
            pointer = loader.LockResource(loader.LoadResource(module, resource))
            size = loader.SizeofResource(module, resource)
            if not pointer or not size: raise ValueError(f'Missing {name}')
            data = ctypes.string_at(pointer, size)
            head = struct.unpack_from('<HHIIIHhhhh', data); offset = 26
            def value():
                nonlocal offset
                n, = struct.unpack_from('<H', data, offset)
                if n == 0xffff: offset += 4; return None
                start = offset
                while struct.unpack_from('<H',data,offset)[0]: offset += 2
                text = data[start:offset].decode('utf-16le'); offset += 2; return text
            value(); value(); value()
            font = None
            if head[4] & 0x40:
                point, weight, italic, charset = struct.unpack_from('<HHBB',data,offset); offset += 6
                font = dict(point=point,weight=weight,italic=italic,charset=charset,face=value())
            result[name] = dict(size_dlu=list(head[-2:]),font=font,controls=[list(c) for c in dialog_controls(data)])
    finally: loader.FreeLibrary(module)
    return result

def normalize(text):
    if not isinstance(text,str):return text
    return re.sub(r'v\d+\.\d+\.\d+', 'vVERSION', text.replace('Junlangzi','Jkeyboard'))

def check(current, reference):
    passed = 0
    for name, original in reference['dialogs'].items():
        actual = current[name]
        expected_size = original['size_dlu'].copy()
        if name == 'IDD_DIALOG_MAIN': expected_size[1] += 8
        assert actual['size_dlu'] == expected_size, (name,'dialog size',actual['size_dlu'],expected_size)
        assert actual['font'] == original['font'],(name,'template font')
        expected = []
        for row in original['controls']:
            row = row.copy()
            if name == 'IDD_DIALOG_MAIN':
                if row[0] in (1046,8026,8042):continue # Enlarged navigation is drawn at runtime.
                row[4] += 8
                if row[0] == 8002: row[3] = 10; row[5] = 192
            if name == 'IDD_ADV_KEYS' and row[0] in (5003,5004):
                row[1] = 128 # Button instead of Edit: retained fix for picker-field edge bleed.
            if name == 'IDD_DIALOG_CONVERT_TOOL' and row[0] == 8430 and row[4] == 79:
                row[0] = 8431 # Separate internal ID for the second group heading.
            if name == 'IDD_ADV_BACKUP' and row[0] in (8431,8120):
                row[4] += 10
                if row[0] == 8120: row[6] -= 10
            row[2] = normalize(row[2]); expected.append(row)
        rows = [row.copy() for row in actual['controls'] if not (name == 'IDD_ADVANCED' and row[0] == 8204)]
        for row in rows: row[2] = normalize(row[2])
        if rows != expected:
            for index,(a,b) in enumerate(zip(rows,expected)):
                if a != b: raise AssertionError((name,'control',index,a,b))
            raise AssertionError((name,'control count',len(rows),len(expected)))
        passed += len(rows)
    return passed

if __name__ == '__main__':
    parser = argparse.ArgumentParser(); parser.add_argument('executable',nargs='?',type=Path)
    parser.add_argument('--reference',type=Path); parser.add_argument('--write-golden',type=Path)
    args = parser.parse_args()
    if args.reference:
        reference = dict(source=args.reference.name,sha256=hashlib.sha256(args.reference.read_bytes()).hexdigest(),dialogs=extract(args.reference))
        if args.write_golden:args.write_golden.write_text(json.dumps(reference,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')
    else:reference=json.loads((PROJECT/'assets/reference_layout.json').read_text(encoding='utf-8'))
    if args.executable:
        count=check(extract(args.executable),reference)
        print(f'PASS: {len(reference["dialogs"])} dialogs, {count} controls: reference geometry, captions and template fonts.')
