//! The firmware's defmt log, read as a debug probe does: the frames in RTT up buffer 0, decoded
//! with the table of the firmware's ELF.

use defmt_decoder::{DecodeError, StreamDecoder, Table};
use esp32c6_rax::Esp32c6;

pub struct Rtt {
    /// The address of the RTT control block.
    control_block: u32,
    table: &'static Table,
    decoder: Box<dyn StreamDecoder + Send + Sync + 'static>,
    /// Where the next byte is in the buffer: kept here, the target's own read offset left as it is
    /// (the firmware writes without waiting for a reader).
    read: u32,
}

impl Rtt {
    /// None when the ELF has no RTT control block or no defmt table.
    pub fn new(elf: &[u8]) -> Option<Self> {
        let control_block = {
            let object = goblin::elf::Elf::parse(elf).ok()?;
            object
                .syms
                .iter()
                .find(|s| object.strtab.get_at(s.st_name) == Some("_SEGGER_RTT"))?
                .st_value as u32
        };
        // for the program's life: the decoder borrows it
        let table: &'static Table = Box::leak(Box::new(Table::parse(elf).ok()??));
        Some(Self {
            control_block,
            table,
            decoder: table.new_stream_decoder(),
            read: 0,
        })
    }

    /// The firmware starts again, its buffer empty.
    pub fn restart(&mut self) {
        self.decoder = self.table.new_stream_decoder();
        self.read = 0;
    }

    /// Adds the lines written since the last call to `log`.
    pub fn poll(&mut self, chip: &Esp32c6, log: &mut Vec<String>) {
        let bytes = self.bytes(chip).unwrap_or_default();
        if bytes.is_empty() {
            return;
        }
        self.decoder.received(&bytes);
        loop {
            match self.decoder.decode() {
                Ok(frame) => {
                    let level = frame
                        .level()
                        .map(|l| l.as_str().to_uppercase())
                        .unwrap_or_default();
                    log.push(format!("{level:<5} {}", frame.display_message()));
                }
                Err(DecodeError::Malformed) => log.push("(malformed defmt frame)".into()),
                Err(DecodeError::UnexpectedEof) => break,
            }
        }
    }

    fn bytes(&mut self, chip: &Esp32c6) -> Option<Vec<u8>> {
        // the control block: its name (16 bytes), the counts of up and down buffers, then the up
        // buffers: name, address, size, write offset, read offset, flags
        let field = |i: u32| chip.read_u32(self.control_block + 24 + 4 * i);
        let (buffer, size, write) = (field(1)?, field(2)?, field(3)?);
        if write == self.read || write >= size {
            return None;
        }
        let part = |from: u32, to: u32| chip.read_bytes(buffer + from, (to - from) as usize);
        let bytes = if write > self.read {
            part(self.read, write)?
        } else {
            let mut bytes = part(self.read, size)?;
            bytes.extend(part(0, write)?);
            bytes
        };
        self.read = write;
        Some(bytes)
    }
}
