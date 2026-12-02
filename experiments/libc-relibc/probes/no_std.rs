#![no_std]
#![no_main]

use core::arch::asm;

#[link(name = "c")]
unsafe extern "C" {
    fn puts(message: *const i8) -> i32;
}

#[unsafe(no_mangle)]
pub extern "C" fn _start() -> ! {
    unsafe {
        puts(b"hello from Rust no_std\0".as_ptr().cast());
        asm!("syscall", in("rax") 60_u64, in("rdi") 0_u64, options(noreturn));
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    loop {
        core::hint::spin_loop();
    }
}
