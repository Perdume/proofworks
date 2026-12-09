//! WebAssembly exports that time the key stretch of each format; each returns
//! a byte of the result so the work cannot be optimized away.
#![no_std]
extern crate alloc;
use lockkit::hash::{Digest, Sha1, Sha512, office_spin};
use lockkit::mac::{Rng, pbkdf2};

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {}
}

mod heap {
    // A bump allocator over a static arena: enough for a benchmark that runs
    // each export a few times.
    use core::alloc::{GlobalAlloc, Layout};
    use core::sync::atomic::{AtomicUsize, Ordering};
    const SIZE: usize = 64 << 20;
    static mut ARENA: [u8; SIZE] = [0; SIZE];
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    pub struct Bump;
    unsafe impl GlobalAlloc for Bump {
        unsafe fn alloc(&self, l: Layout) -> *mut u8 {
            let start = (NEXT.load(Ordering::Relaxed) + l.align() - 1) & !(l.align() - 1);
            if start + l.size() > SIZE {
                NEXT.store(0, Ordering::Relaxed); // wrap: earlier results are no longer read
                return core::ptr::addr_of_mut!(ARENA).cast::<u8>();
            }
            NEXT.store(start + l.size(), Ordering::Relaxed);
            unsafe { core::ptr::addr_of_mut!(ARENA).cast::<u8>().add(start) }
        }
        unsafe fn dealloc(&self, _: *mut u8, _: Layout) {}
    }
    #[global_allocator]
    static A: Bump = Bump;
}

#[unsafe(no_mangle)]
pub extern "C" fn agile(n: u32) -> u32 {
    office_spin::<Sha512>(&Sha512::digest(&[b"salt", b"pw"]), n)[0] as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn standard(n: u32) -> u32 {
    office_spin::<Sha1>(&Sha1::digest(&[b"salt", b"pw"]), n)[0] as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn winzip() -> u32 {
    let mut dk = [0u8; 66];
    pbkdf2::<Sha1>(b"900101", b"0123456789abcdef", 1000, &mut dk);
    dk[0] as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn pdf_r6() -> u32 {
    let mut rng = Rng::new(&[1; 32]).unwrap();
    let ne = lockkit::pdf::new_encryption("900101", "owner", lockkit::pdf::Permissions::ALL, &mut rng).unwrap();
    ne.dict.u[0] as u32
}
