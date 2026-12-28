// SPDX-License-Identifier: GPL-3.0-or-later
//! Renders an output without a window, on the GPU, and reads the pixels back
//! (for NDI and web pages). Uses egui's own wgpu renderer, so textures (images, cameras, the
//! font atlas) are shared with the windows and look identical.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use eframe::egui_wgpu::{RenderState, ScreenDescriptor, wgpu};
use egui::ClippedPrimitive;

use crate::ndi::{Frame, PixelFormat};

const FREE: u8 = 0;
const PENDING: u8 = 1;
const MAPPED: u8 = 2;

struct Readback {
    buffer: wgpu::Buffer,
    state: Arc<AtomicU8>,
    premultiplied: bool,
}

pub struct Offscreen {
    size: [u32; 2],
    view: wgpu::TextureView,
    texture: wgpu::Texture,
    padded_row: u32,
    format: PixelFormat,
    readbacks: Vec<Readback>,
}

impl Offscreen {
    pub fn new(rs: &RenderState, size: [u32; 2]) -> Result<Offscreen, String> {
        let format = match rs.target_format {
            wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb => {
                PixelFormat::Bgra
            }
            wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Rgba8UnormSrgb => {
                PixelFormat::Rgba
            }
            other => {
                return Err(format!(
                    "Grafikformat {other:?} wird für diese Ausgabe nicht unterstützt"
                ));
            }
        };
        let size = [size[0].clamp(64, 7680), size[1].clamp(64, 4320)];
        let texture = rs.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("songstreamer-offscreen"),
            size: wgpu::Extent3d {
                width: size[0],
                height: size[1],
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: rs.target_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_row = (size[0] * 4).div_ceil(align) * align;
        let readbacks = (0..3)
            .map(|_| Readback {
                buffer: rs.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("songstreamer-readback"),
                    size: padded_row as u64 * size[1] as u64,
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                }),
                state: Arc::new(AtomicU8::new(FREE)),
                premultiplied: false,
            })
            .collect();
        Ok(Offscreen {
            size,
            view,
            texture,
            padded_row,
            format,
            readbacks,
        })
    }

    pub fn size(&self) -> [u32; 2] {
        self.size
    }

    /// Render tessellated shapes and start reading the pixels back. Skipped if all
    /// read-back buffers are busy (the receiver is slower than the app).
    pub fn render(
        &mut self,
        rs: &RenderState,
        primitives: &[ClippedPrimitive],
        pixels_per_point: f32,
        transparent: bool,
    ) {
        let Some(rb) = self
            .readbacks
            .iter_mut()
            .find(|r| r.state.load(Ordering::Acquire) == FREE)
        else {
            return;
        };
        let screen = ScreenDescriptor {
            size_in_pixels: self.size,
            pixels_per_point,
        };
        let mut encoder = rs
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("songstreamer-offscreen"),
            });
        let mut renderer = rs.renderer.write();
        let user_cmds =
            renderer.update_buffers(&rs.device, &rs.queue, &mut encoder, primitives, &screen);
        {
            let clear = if transparent {
                wgpu::Color::TRANSPARENT
            } else {
                wgpu::Color::BLACK
            };
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("songstreamer-offscreen"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(clear),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            renderer.render(&mut pass.forget_lifetime(), primitives, &screen);
        }
        drop(renderer);
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &rb.buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.padded_row),
                    rows_per_image: Some(self.size[1]),
                },
            },
            wgpu::Extent3d {
                width: self.size[0],
                height: self.size[1],
                depth_or_array_layers: 1,
            },
        );
        rs.queue.submit(
            user_cmds
                .into_iter()
                .chain(std::iter::once(encoder.finish())),
        );
        rb.state.store(PENDING, Ordering::Release);
        rb.premultiplied = transparent;
        let state = rb.state.clone();
        rb.buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                state.store(
                    if result.is_ok() { MAPPED } else { FREE },
                    Ordering::Release,
                );
            });
    }

    /// Collect a finished frame, if any.
    pub fn poll(&mut self, rs: &RenderState) -> Option<Frame> {
        let _ = rs.device.poll(wgpu::PollType::Poll);
        let rb = self
            .readbacks
            .iter()
            .find(|r| r.state.load(Ordering::Acquire) == MAPPED)?;
        let row = self.size[0] as usize * 4;
        let mut data = Vec::with_capacity(row * self.size[1] as usize);
        if let Ok(mapped) = rb.buffer.slice(..).get_mapped_range() {
            for line in mapped.chunks_exact(self.padded_row as usize) {
                data.extend_from_slice(&line[..row]);
            }
        }
        rb.buffer.unmap();
        rb.state.store(FREE, Ordering::Release);
        if data.is_empty() {
            return None;
        }
        Some(Frame {
            width: self.size[0],
            height: self.size[1],
            format: self.format,
            data,
            premultiplied: rb.premultiplied,
        })
    }
}
