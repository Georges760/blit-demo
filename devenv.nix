{ pkgs, ... }:

{
  # https://devenv.sh/languages/
  languages.rust = {
    enable = true;
    channel = "stable";
    # the ESP32-C6's RISC-V core, the RP2040's Cortex-M0+
    targets = [ "riscv32imac-unknown-none-elf" "thumbv6m-none-eabi" ];
  };

  # espflash flashes the ESP32-C6 through its USB Serial/JTAG and decodes defmt; elf2uf2-rs
  # copies an RP2040 firmware onto the RPI-RP2 drive of its USB boot loader; probe-rs and
  # picotool for the rest
  packages = [ pkgs.espflash pkgs.elf2uf2-rs pkgs.picotool pkgs.probe-rs-tools ];

  # the fonts the displays draw with, rendered at build time
  env.BLIT_DEMO_FONTS = "${pkgs.dejavu_fonts}/share/fonts/truetype";
}
