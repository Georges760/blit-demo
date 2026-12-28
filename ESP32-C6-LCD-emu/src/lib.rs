//! Waveshare's ESP32-C6-LCD-1.47 and ESP32-C6-LCD-1.3 on esp32c6-rax: the ESP32-C6 running the
//! board's firmware, its ST7789, its RGB LED, its BOOT and RESET buttons, the firmware's
//! defmt log; and the board drawn in 3D, the panel's picture on its face.

pub mod board;
pub mod motion;
pub mod panel;
pub mod render;
pub mod rtt;
pub mod texture;
