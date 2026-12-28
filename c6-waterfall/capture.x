/* The radio writes its captures at 0x40840000 (src/radio.rs): the statics end below, the stack,
   at the other end of the RAM, stays above. */
ASSERT(_bss_end <= 0x40840000, "the statics reach the radio's capture memory");
