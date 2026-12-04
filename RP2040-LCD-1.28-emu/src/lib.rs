//! The Waveshare RP2040-LCD-1.28 on rp2040-rax: the RP2040 running the board's firmware, its round
//! GC9A01 panel, its QMI8658 IMU feeling the board turned in space, its battery and BOOT button,
//! its USB serial port; and the board drawn in 3D, the panel's picture on its face.

pub mod board;
pub mod imu;
pub mod motion;
pub mod panel;
pub mod render;
pub mod texture;
