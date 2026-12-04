//! A panic's message kept across the reset that follows it: written into RAM the start-up code
//! leaves alone, then logged by the next run.

use alloc::string::String;
use core::fmt::Write;
use core::mem::MaybeUninit;
use core::panic::PanicInfo;

/// Marks a record holding a message.
const MAGIC: u32 = 0x5041_4E43;

#[repr(C)]
struct Record {
    magic: u32,
    len: usize,
    text: [u8; 240],
}

#[unsafe(link_section = ".uninit.panic")]
static mut RECORD: MaybeUninit<Record> = MaybeUninit::uninit();

impl Write for Record {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let room = self.text.len() - self.len;
        // whole characters only, so the text stays UTF-8
        let mut take = s.len().min(room);
        while !s.is_char_boundary(take) {
            take -= 1;
        }
        self.text[self.len..self.len + take].copy_from_slice(&s.as_bytes()[..take]);
        self.len += take;
        Ok(())
    }
}

/// The message of the panic before the last reset, if any; forgets it.
pub fn take() -> Option<String> {
    // SAFETY: read once at start, before anything can panic; any bit pattern is a valid Record,
    // and `len` is checked before use.
    let record = unsafe { &mut *(&raw mut RECORD).cast::<Record>() };
    if record.magic != MAGIC || record.len > record.text.len() {
        return None;
    }
    record.magic = 0;
    Some(String::from_utf8_lossy(&record.text[..record.len]).into_owned())
}

#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    cortex_m::interrupt::disable();
    // SAFETY: interrupts are off and the program ends here: nothing else touches the record.
    let record = unsafe { &mut *(&raw mut RECORD).cast::<Record>() };
    record.len = 0;
    let _ = write!(record, "{info}");
    record.magic = MAGIC;
    cortex_m::peripheral::SCB::sys_reset();
}
