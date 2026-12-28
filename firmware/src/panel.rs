//! The virtual panel of Espressif's QEMU.

use astra_hal::display::{Display, HEIGHT, WIDTH};
use astra_ui::embedded_graphics::pixelcolor::{IntoStorage, Rgb565};
use esp_idf_svc::sys::{self, EspError, esp, qemu_lcd};

/// Draws into the QEMU window.
pub struct QemuPanel {
    handle: sys::esp_lcd_panel_handle_t,
    /// Video memory provided by QEMU, at least one full frame.
    memory: *mut u16,
}

impl QemuPanel {
    /// Opens the window. Fails on a real chip, which has no such panel.
    pub fn new() -> Result<Self, EspError> {
        let config = qemu_lcd::esp_lcd_rgb_qemu_config_t {
            width: WIDTH as u32,
            height: HEIGHT as u32,
            bpp: qemu_lcd::esp_lcd_rgb_qemu_bpp_t_RGB_QEMU_BPP_16,
        };
        let mut handle = core::ptr::null_mut();
        let mut memory = core::ptr::null_mut();
        // SAFETY: All pointers are valid for the duration of the calls, and the
        // second one gets the handle that the first one returned.
        unsafe {
            esp!(qemu_lcd::esp_lcd_new_rgb_qemu(&config, &mut handle))?;
            esp!(qemu_lcd::esp_lcd_rgb_qemu_get_frame_buffer(
                handle,
                &mut memory
            ))?;
        }
        log::info!("QEMU panel, {WIDTH}x{HEIGHT}. It has no backlight to dim.");
        Ok(Self {
            handle: handle.cast(),
            memory: memory.cast(),
        })
    }
}

impl Display for QemuPanel {
    type Error = EspError;

    /// Waits until QEMU has taken the rows, which it does once per frame of its
    /// window. All rows therefore go into a single transfer.
    fn write_rows(&mut self, first_row: usize, pixels: &[Rgb565]) -> Result<(), EspError> {
        let end = first_row + pixels.len() / WIDTH;
        debug_assert!(end <= HEIGHT);
        // SAFETY: The video memory holds 800x600 pixels of 32 bits, so a frame
        // of WIDTH x HEIGHT pixels of 16 bits fits. Nothing else uses it.
        let target = unsafe {
            let first = self.memory.add(first_row * WIDTH);
            for (i, pixel) in pixels.iter().enumerate() {
                first.add(i).write_volatile(pixel.into_storage());
            }
            first
        };
        // SAFETY: The handle comes from `esp_lcd_new_rgb_qemu`, and `target`
        // holds all pixels of the area.
        esp!(unsafe {
            sys::esp_lcd_panel_draw_bitmap(
                self.handle,
                0,
                first_row as i32,
                WIDTH as i32,
                end as i32,
                target.cast(),
            )
        })
    }

    /// Does nothing: the panel has no backlight.
    fn set_brightness(&mut self, _percent: u8) -> Result<(), EspError> {
        Ok(())
    }
}
