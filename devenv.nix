{ pkgs, ... }:

let
  # Libraries the BLIT desktop backend opens at run time (the emulators' windows).
  runtimeLibs = with pkgs; [
    wayland
    libxkbcommon
    fontconfig
    vulkan-loader
  ];
in
{
  # https://devenv.sh/languages/
  languages.rust = {
    enable = true;
    channel = "stable";
    # the ESP32-C6's RISC-V core, the RP2040's Cortex-M0+
    targets = [ "riscv32imac-unknown-none-elf" "thumbv6m-none-eabi" ];
  };

  # probe-rs flashes the ESP32-C6 through its USB Serial/JTAG and decodes defmt; elf2uf2-rs
  # copies an RP2040 firmware onto the RPI-RP2 drive of its USB boot loader; picotool for the
  # rest
  packages = [ pkgs.elf2uf2-rs pkgs.picotool pkgs.probe-rs-tools pkgs.pkg-config ]
    ++ runtimeLibs;
  env.LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath runtimeLibs;

  # the fonts the displays and the emulators' windows draw with, rendered or embedded at build time
  env.BLIT_DEMO_FONTS = "${pkgs.dejavu_fonts}/share/fonts/truetype";

  # WIFI_SSID and WIFI_PASSWORD, for c6-mempool, from `.env` when there is one, kept out of git
  dotenv.enable = true;

  # On Hyprland the emulators' windows float, centred: rules on their titles (BLIT sets no app
  # id), added at each shell's start, kept until Hyprland reloads its config.
  enterShell = ''
    if [ -n "''${HYPRLAND_INSTANCE_SIGNATURE:-}" ] && command -v hyprctl >/dev/null; then
      rule='match:title ^(RP2040-LCD-1.28|ESP32-C6-LCD-1.47|ESP32-C6-LCD-1.3) emulator$'
      for effect in "float on" "center on"; do
        hyprctl keyword windowrule "$effect, $rule" >/dev/null || true
      done
    fi
  '';
}
