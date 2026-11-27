use core::arch::asm;

fn syscall(number: usize, a: usize, b: usize, c: usize) -> usize {
    let result;
    // Nyvela restores the general-purpose registers other than RAX.
    unsafe {
        asm!("int 0x80", inlateout("rax") number => result,
             in("rdi") a, in("rsi") b, in("rdx") c, in("r10") 0usize,
             options(nostack));
    }
    result
}

pub(crate) fn exit(status: usize) -> ! {
    syscall(0, status, 0, 0);
    loop {
        core::hint::spin_loop();
    }
}

pub(crate) fn print(bytes: &[u8]) {
    syscall(1, 1, bytes.as_ptr().addr(), bytes.len());
}

pub(crate) fn read_key() -> Result<u8, ()> {
    let mut byte = 0u8;
    match syscall(3, 0, (&mut byte as *mut u8).addr(), 1) {
        1 => Ok(byte),
        _ => Err(()),
    }
}

pub(crate) fn send(tid: usize, bytes: &[u8]) -> Result<(), ()> {
    (syscall(5, tid, bytes.as_ptr().addr(), bytes.len()) == 1)
        .then_some(())
        .ok_or(())
}

pub(crate) fn receive(tid: usize, output: &mut [u8]) -> Result<usize, ()> {
    let start = syscall(48, 0, 0, 0);
    loop {
        let mut sender = 0usize;
        let length = syscall(
            6,
            output.as_mut_ptr().addr(),
            output.len(),
            (&mut sender as *mut usize).addr(),
        );
        if sender == tid && (1..=output.len()).contains(&length) {
            return Ok(length);
        }
        if syscall(48, 0, 0, 0).wrapping_sub(start) >= 35_000 {
            return Err(());
        }
        syscall(2, 0, 0, 0);
    }
}

pub(crate) fn exchange(tid: usize, request: &[u8], response: &mut [u8]) -> Result<usize, ()> {
    send(tid, request)?;
    receive(tid, response)
}
