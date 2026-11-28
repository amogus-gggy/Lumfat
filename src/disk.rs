use crate::sys;
use lamfat::{IoBase, Read, Seek, SeekFrom, Write};

const HEADER: usize = 16;
const MAX_BLOCK: usize = 4096;

pub(crate) struct Disk<'a> {
    message: &'a mut [u8; HEADER + MAX_BLOCK],
    tid: usize,
    block_size: usize,
    length: u64,
    position: u64,
    tag: u32,
}

impl<'a> Disk<'a> {
    pub(crate) fn open(message: &'a mut [u8; HEADER + MAX_BLOCK]) -> Result<Self, ()> {
        // Lumd's GET_TID request is a one-byte opcode followed by a 64-byte path.
        let mut lookup = [0; 65];
        lookup[1..11].copy_from_slice(b"/bin/nvmed");
        let mut response = [0; 8];
        if sys::exchange(1, &lookup, &mut response)? != response.len() {
            return Err(());
        }
        let tid = usize::from_le_bytes(response);
        if tid == 0 {
            return Err(());
        }
        let mut disk = Self {
            message,
            tid,
            block_size: 0,
            length: 0,
            position: 0,
            tag: 0,
        };
        disk.command(0, 0, 0, 16)?;
        let size = u32::from_le_bytes(disk.message[20..24].try_into().unwrap()) as usize;
        let blocks = u64::from_le_bytes(disk.message[24..32].try_into().unwrap());
        if !matches!(size, 512 | 1024 | 2048 | 4096) || blocks == 0 {
            return Err(());
        }
        disk.length = blocks.checked_mul(size as u64).ok_or(())?;
        disk.block_size = size;
        Ok(disk)
    }

    fn command(&mut self, opcode: u8, lba: u64, send: usize, receive: usize) -> Result<(), ()> {
        self.tag = self.tag.wrapping_add(1);
        self.message[..HEADER].fill(0);
        self.message[0] = opcode;
        self.message[4..8].copy_from_slice(&self.tag.to_le_bytes());
        self.message[8..16].copy_from_slice(&lba.to_le_bytes());
        sys::send(self.tid, &self.message[..HEADER + send])?;

        let n = sys::receive(self.tid, self.message)?;
        if n != HEADER + receive
            || self.message[..4] != [0; 4]
            || self.message[4..8] != self.tag.to_le_bytes()
            || self.message[12..16] != (receive as u32).to_le_bytes()
        {
            return Err(());
        }
        Ok(())
    }

    fn block_window(&self, len: usize) -> (u64, usize, usize) {
        let lba = self.position / self.block_size as u64;
        let offset = (self.position % self.block_size as u64) as usize;
        let count = len.min(self.block_size - offset);
        (lba, offset, count)
    }
}

impl IoBase for Disk<'_> {
    type Error = ();
}

impl Read for Disk<'_> {
    fn read(&mut self, output: &mut [u8]) -> Result<usize, ()> {
        if output.is_empty() || self.position == self.length {
            return Ok(0);
        }
        let (lba, offset, count) = self.block_window(output.len());
        self.command(1, lba, 0, self.block_size)?;
        output[..count].copy_from_slice(&self.message[HEADER + offset..HEADER + offset + count]);
        self.position += count as u64;
        Ok(count)
    }
}

impl Write for Disk<'_> {
    fn write(&mut self, input: &[u8]) -> Result<usize, ()> {
        if input.is_empty() || self.position == self.length {
            return Ok(0);
        }
        let (lba, offset, count) = self.block_window(input.len());
        if count != self.block_size {
            self.command(1, lba, 0, self.block_size)?;
        }
        self.message[HEADER + offset..HEADER + offset + count].copy_from_slice(&input[..count]);
        self.command(2, lba, self.block_size, 0)?;
        self.position += count as u64;
        Ok(count)
    }

    fn flush(&mut self) -> Result<(), ()> {
        self.command(3, 0, 0, 0)
    }
}

impl Seek for Disk<'_> {
    fn seek(&mut self, from: SeekFrom) -> Result<u64, ()> {
        let position = match from {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::Current(n) => self.position.checked_add_signed(n),
            SeekFrom::End(n) => self.length.checked_add_signed(n),
        }
        .filter(|n| *n <= self.length)
        .ok_or(())?;
        self.position = position;
        Ok(position)
    }
}
