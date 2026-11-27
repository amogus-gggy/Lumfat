#![no_main]
#![no_std]

mod disk;
mod sys;

use core::{arch::global_asm, panic::PanicInfo, ptr};
use disk::Disk;
use lamfat::{
    DefaultTimeProvider, Dir, Error, FatType, FileSystem, FsOptions, LossyOemCpConverter, Read,
    Write,
};

global_asm!(
    ".section .text._start,\"ax\",@progbits",
    ".global _start",
    "_start:",
    "cld",
    "and rsp, -16",
    "call fat_main",
    "ud2",
);

static mut MESSAGE: [u8; 4112] = [0; 4112];

type Volume<'a> = FileSystem<Disk<'a>>;
type Directory<'a, 'disk> = Dir<'a, Disk<'disk>, DefaultTimeProvider, LossyOemCpConverter>;

fn read_line(buffer: &mut [u8]) -> Result<Option<&str>, ()> {
    let mut len = 0;
    let mut excess = 0usize;
    loop {
        match sys::read_key()? {
            b'\n' | b'\r' => {
                sys::print(b"\n");
                if excess != 0 {
                    return Ok(None);
                }
                return core::str::from_utf8(&buffer[..len])
                    .map(Some)
                    .map_err(|_| ());
            }
            8 if excess > 0 => excess -= 1,
            8 if len > 0 => {
                len -= 1;
                sys::print(b"\x08");
            }
            byte @ b' '..=b'~' if len < buffer.len() => {
                buffer[len] = byte;
                len += 1;
                sys::print(&[byte]);
            }
            b' '..=b'~' => excess = excess.saturating_add(1),
            _ => {}
        }
    }
}

fn open_dir<'a, 'disk>(
    fs: &'a Volume<'disk>,
    path: &str,
) -> Result<Directory<'a, 'disk>, Error<()>> {
    path.split('/')
        .filter(|component| !component.is_empty())
        .try_fold(fs.root_dir(), |dir, component| dir.open_dir(component))
}

fn parent_and_name<'a, 'disk, 'path>(
    fs: &'a Volume<'disk>,
    path: &'path str,
) -> Result<(Directory<'a, 'disk>, &'path str), Error<()>> {
    let (parent, name) = path.rsplit_once('/').unwrap_or(("", path));
    if name.is_empty() {
        return Err(Error::InvalidInput);
    }
    Ok((open_dir(fs, parent)?, name))
}

fn list(fs: &Volume<'_>, path: &str) -> Result<(), Error<()>> {
    let dir = open_dir(fs, path)?;
    for entry in dir.iter() {
        let entry = entry?;
        if let Some(name) = entry.long_file_name_as_ucs2_units() {
            for ch in char::decode_utf16(name.iter().copied()) {
                let mut encoded = [0; 4];
                sys::print(
                    ch.unwrap_or(char::REPLACEMENT_CHARACTER)
                        .encode_utf8(&mut encoded)
                        .as_bytes(),
                );
            }
        } else {
            sys::print(entry.short_file_name_as_bytes());
        }
        if entry.is_dir() {
            sys::print(b"/");
        }
        sys::print(b"\n");
    }
    Ok(())
}

fn cat(fs: &Volume<'_>, path: &str) -> Result<(), Error<()>> {
    let (dir, name) = parent_and_name(fs, path)?;
    let mut file = dir.open_file(name)?;
    let mut buffer = [0; 512];
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            return Ok(());
        }
        sys::print(&buffer[..n]);
    }
}

fn write(fs: &Volume<'_>, path: &str, data: &str) -> Result<(), Error<()>> {
    let (dir, name) = parent_and_name(fs, path)?;
    let mut file = dir.create_file(name)?;
    file.write_all(data.as_bytes())?;
    file.truncate()?;
    file.flush()
}

fn mkdir(fs: &Volume<'_>, path: &str) -> Result<(), Error<()>> {
    let (dir, name) = parent_and_name(fs, path.trim_end_matches('/'))?;
    dir.create_dir(name).map(|_| ())
}

fn write_args(args: &str) -> Option<(&str, &str)> {
    let args = args.trim_start();
    if let Some(quoted) = args.strip_prefix('"') {
        let (path, remaining) = quoted.split_once('"')?;
        Some((path, remaining.strip_prefix(' ')?))
    } else {
        args.split_once(' ')
    }
}

fn run(fs: &Volume<'_>) -> Result<(), ()> {
    sys::print(b"FAT32 mounted. Type help for commands.\n");
    let mut line = [0; 256];
    loop {
        sys::print(b"fat> ");
        let Some(input) = read_line(&mut line)? else {
            sys::print(b"Input line is too long.\n");
            continue;
        };
        let line = input.trim_start();
        let (command, args) = line.split_once(' ').unwrap_or((line, ""));
        let path = args.trim().trim_start_matches('/');
        let result = match command {
            "" => Ok(()),
            "exit" => return Ok(()),
            "help" => {
                sys::print(b"ls [path]\ncat <path>\nmkdir <path>\nwrite <path> <text>\nexit\n");
                Ok(())
            }
            "ls" => list(fs, path),
            "cat" if !path.is_empty() => cat(fs, path).map(|()| sys::print(b"\n")),
            "mkdir" if !path.is_empty() => mkdir(fs, path),
            "write" => {
                if let Some((path, data)) = write_args(args) {
                    write(fs, path.trim_start_matches('/'), data)
                } else {
                    sys::print(b"Usage: write <path> <text>\n");
                    Ok(())
                }
            }
            _ => {
                sys::print(b"Unknown or incomplete command. Type help.\n");
                Ok(())
            }
        };
        if let Err(error) = result {
            sys::print(match error {
                Error::NotFound => b"Path not found.\n",
                Error::NotEnoughSpace => b"Volume is full.\n",
                _ => b"FAT32 operation failed.\n",
            });
        }
    }
}

#[unsafe(no_mangle)]
extern "C" fn fat_main() -> ! {
    // This program has one thread and one request in flight.
    let message = unsafe { &mut *ptr::addr_of_mut!(MESSAGE) };
    let Ok(disk) = Disk::open(message) else {
        sys::print(b"NVMe service unavailable.\n");
        sys::exit(1);
    };
    let Ok(fs) = FileSystem::new(disk, FsOptions::new()) else {
        sys::print(b"No FAT32 volume at the start of the NVMe namespace.\n");
        sys::exit(1);
    };
    if fs.fat_type() != FatType::Fat32 {
        sys::print(b"The NVMe volume is not FAT32.\n");
        let _ = fs.unmount();
        sys::exit(1);
    }
    let result = run(&fs);
    let unmount = fs.unmount();
    if unmount.is_err() {
        sys::print(b"FAT32 unmount failed.\n");
    }
    sys::exit(usize::from(result.is_err() || unmount.is_err()));
}

#[panic_handler]
fn panic(_: &PanicInfo<'_>) -> ! {
    sys::print(b"FAT32 program panicked.\n");
    sys::exit(1);
}
