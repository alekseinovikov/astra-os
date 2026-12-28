//! PNG import and export of the simulated screen.

use std::{
    fs::File,
    io::{self, BufReader, BufWriter},
    path::Path,
};

use astra_hal::display::{HEIGHT, WIDTH};
use astra_ui::{
    embedded_graphics::{pixelcolor::Rgb888, prelude::*},
    framebuffer::FrameBuffer,
};

/// Converts the frame to 8-bit RGB, repeating each pixel `scale` times.
pub fn to_rgb(frame: &FrameBuffer, scale: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(WIDTH * HEIGHT * 3 * scale * scale);
    for row in frame.pixels().as_chunks::<WIDTH>().0 {
        let line: Vec<u8> = row
            .iter()
            .flat_map(|pixel| {
                let c = Rgb888::from(*pixel);
                std::iter::repeat_n([c.r(), c.g(), c.b()], scale).flatten()
            })
            .collect();
        for _ in 0..scale {
            out.extend_from_slice(&line);
        }
    }
    out
}

/// Writes the frame as a PNG file, creating missing directories.
pub fn save(frame: &FrameBuffer, scale: usize, path: &Path) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file = BufWriter::new(File::create(path)?);
    let mut encoder = png::Encoder::new(file, (WIDTH * scale) as u32, (HEIGHT * scale) as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(io::Error::other)?;
    writer
        .write_image_data(&to_rgb(frame, scale))
        .map_err(io::Error::other)
}

/// Reads the RGB bytes of a PNG file written by [`save`].
pub fn load(path: &Path) -> io::Result<Vec<u8>> {
    let decoder = png::Decoder::new(BufReader::new(File::open(path)?));
    let mut reader = decoder.read_info().map_err(io::Error::other)?;
    let size = reader
        .output_buffer_size()
        .ok_or_else(|| io::Error::other("image too large"))?;
    let mut buffer = vec![0; size];
    let info = reader.next_frame(&mut buffer).map_err(io::Error::other)?;
    buffer.truncate(info.buffer_size());
    Ok(buffer)
}
