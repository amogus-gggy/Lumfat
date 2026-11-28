# Lumfat

Lumfat reads and writes a FAT32 volume through Lumen's userspace NVMe block
service. It supports directories, long filenames, and files created by tools
such as mtools. It uses the first NVMe namespace, with the FAT32 volume at
LBA 0.

Clone this repository next to [Lumen](https://github.com/amogus-gggy/Lumen).
Lumen's build embeds `build/fat.bin` as `/bin/fat`.

```sh
rustup target add x86_64-unknown-none
make
```

In the Lumen repository, create a FAT32 image with `dosfstools` and boot with
that image attached.

```sh
make fat-image
make run QEMU_NVME_IMAGE=build/fat32.img
```

Run `run fat` at the Lumen shell. Inside Lumfat, use these commands.

| Command | Effect |
| --- | --- |
| `ls [path]` | List a directory |
| `cat <path>` | Print a file |
| `mkdir <path>` | Create a directory |
| `write <path> <text>` | Create or replace a file with the supplied text |
| `exit` | Unmount the volume and return to Lumen |

Use quotes around paths with spaces in `write`, for example
`write "docs/Long Name.txt" Hello`. Exit Lumfat before detaching the disk or
opening its image with a host filesystem tool.
