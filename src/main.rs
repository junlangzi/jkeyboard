use jkeyboard::{backup, codec, shortcuts, typing};
use std::{
    env,
    fs::File,
    io::{self, Read, Write},
    process::ExitCode,
};

const HELP: &str = "Jkeyboard — bản kiểm thử Rust\n\
Chuyển bảng mã: convert <từ: 0–4> <sang: 0–4> [cờ: 0–31]\n\
Kiểm tra tệp cấu hình: inspect-backup <đường dẫn>\n\
Kiểm tra tổ hợp: shortcut <tổ hợp> [phạm vi] [tệp exe]\n\
Bảng mã 0: Unicode, 1: TCVN3, 2: VNI, 3: Unicode tổ hợp, 4: CP1258.\n\
Cờ 1: in hoa, 2: in thường, 4: hoa đầu câu, 8: hoa mỗi từ, 16: bỏ dấu.\n\
Lệnh convert đọc và ghi UTF-8 qua stdin/stdout.\n";

fn run(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    match args {
        [] => print!("{HELP}"),
        [help] if matches!(help.as_str(), "--help" | "-h") => print!("{HELP}"),
        [command, from, to, rest @ ..] if command == "convert" && rest.len() <= 1 => {
            let flags = rest.first().map_or(Ok(0), |raw| raw.parse::<u8>())?;
            if flags > 31 {
                return Err("Cờ chuyển mã phải nằm trong khoảng 0–31.".into());
            }
            let mut input = String::new();
            io::stdin().read_to_string(&mut input)?;
            let output = codec::convert(
                &input,
                codec::Encoding::try_from(from.parse::<usize>()?)?,
                codec::Encoding::try_from(to.parse::<usize>()?)?,
                codec::Options {
                    upper: flags & 1 != 0,
                    lower: flags & 2 != 0,
                    sentence_case: flags & 4 != 0,
                    title_case: flags & 8 != 0,
                    strip_marks: flags & 16 != 0,
                },
            );
            io::stdout().write_all(output.as_bytes())?;
        }
        [command, method, flags] if command == "compose" => {
            let flag = flags.parse::<u32>()?;
            let method = *typing::Method::ALL
                .get(method.parse::<usize>()?)
                .ok_or("Kiểu gõ không hợp lệ.")?;
            let options = typing::Options {
                method,
                spelling: flag & 1 != 0,
                restore: flag & 2 != 0,
                modern: flag & 4 != 0,
                uppercase: flag & 8 != 0,
                quick_start: flag & 16 != 0,
                quick_end: flag & 32 != 0,
                quick_telex: flag & 64 != 0,
                ..typing::Options::default()
            };
            let mut input = String::new();
            io::stdin().read_to_string(&mut input)?;
            let mut composition = typing::Composition::default();
            let mut units = Vec::with_capacity(input.len());
            for byte in input.bytes() {
                if byte == 8 {
                    composition.backspace();
                    units.pop();
                    continue;
                }
                if byte > 127 {
                    return Err("Ca thử tổ hợp chỉ dùng phím ASCII.".into());
                }
                let bracket = matches!(byte, b'[' | b']') && method == typing::Method::Telex;
                let result = if byte.is_ascii_alphanumeric() || bracket {
                    composition.input(byte, options)
                } else {
                    composition.finish(byte, options)
                };
                let pass = match result {
                    typing::Output::Pass => true,
                    typing::Output::Replace {
                        erase,
                        insert,
                        pass_key,
                    } => {
                        let length = units
                            .len()
                            .checked_sub(erase)
                            .ok_or("Số ký tự xóa không hợp lệ.")?;
                        units.truncate(length);
                        units.extend(insert);
                        pass_key
                    }
                };
                if pass {
                    units.push(u16::from(byte));
                }
            }
            io::stdout().write_all(String::from_utf16(&units)?.as_bytes())?;
        }
        [command, path] if command == "inspect-backup" => {
            let mut data = Vec::new();
            File::open(path)?
                .take(backup::MAX_FILE_SIZE as u64 + 1)
                .read_to_end(&mut data)?;
            let entries = backup::decode(&data).ok_or("Tệp cấu hình JLZCFG1 không hợp lệ.")?;
            println!("Tệp hợp lệ. Số mục cấu hình: {}.", entries.len());
        }
        [command, input, rest @ ..] if command == "shortcut" && rest.len() <= 2 => {
            let chord = shortcuts::Chord::parse(input).ok_or("Tổ hợp phím không hợp lệ.")?;
            if let Some(scope) = rest.first() {
                if !shortcuts::valid_scope(scope) {
                    return Err("Phạm vi áp dụng không hợp lệ.".into());
                }
                if let Some(app) = rest.get(1) {
                    println!(
                        "{}",
                        if shortcuts::matches_scope(scope, app) {
                            "Áp dụng"
                        } else {
                            "Loại trừ"
                        }
                    );
                }
            }
            println!("{}", chord.label());
        }
        _ => return Err("Cú pháp không hợp lệ. Dùng --help để xem các lệnh.".into()),
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
