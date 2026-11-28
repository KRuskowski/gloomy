//! Color glyphs: bitmap emoji drawn from an atlas.
//!
//! The glyph brush only draws outlines, so glyphs that exist only as
//! color bitmaps (the CBDT and sbix tables of Noto Color Emoji and Apple
//! Color Emoji) would come out empty. The text renderer finds such glyphs
//! in the laid-out text and hands them to [`ColorGlyphs`], which decodes
//! each bitmap once into a cell of an atlas texture and draws it as a
//! textured quad in the same render pass as the text around it.

use bytemuck::{Pod, Zeroable};
use std::collections::HashMap;
use std::ops::Range;
use wgpu::util::DeviceExt;
use wgpu_text::glyph_brush::ab_glyph::{
  Font, FontArc, Glyph, GlyphImageFormat,
};

/// Atlas size in pixels (square).
const ATLAS: u32 = 1024;
/// Cell size; bitmaps are scaled to fit inside, with a 1 px border.
const CELL: u32 = 64;
const CELLS_PER_ROW: u32 = ATLAS / CELL;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Instance {
  rect: [f32; 4],
  uv: [f32; 4],
  alpha: f32,
  pad: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
  screen: [f32; 2],
  pad: [f32; 2],
}

/// A glyph's place in the atlas and how to place its image relative to
/// the glyph origin, in units of the font's em.
#[derive(Clone, Copy)]
struct Cell {
  uv: [f32; 4],
  /// Left, top (above the baseline, positive up), width and height of
  /// the image, as fractions of an em.
  em_box: [f32; 4],
}

/// Decodes a PNG glyph bitmap to RGBA. Uses the `png` crate directly:
/// going through `image`'s format dispatch would link every image
/// decoder into the binary.
fn decode_png(data: &[u8]) -> Option<image::RgbaImage> {
  let mut decoder = png::Decoder::new(std::io::Cursor::new(data));
  decoder.set_transformations(png::Transformations::normalize_to_color8());
  let mut reader = decoder.read_info().ok()?;
  let mut buf = vec![0; reader.output_buffer_size()?];
  let info = reader.next_frame(&mut buf).ok()?;
  let (w, h) = (info.width, info.height);
  let px = (w * h) as usize;
  let rgba: Vec<u8> = match info.color_type {
    png::ColorType::Rgba => buf[..px * 4].to_vec(),
    png::ColorType::Rgb => buf[..px * 3]
      .chunks_exact(3)
      .flat_map(|p| [p[0], p[1], p[2], 255])
      .collect(),
    png::ColorType::GrayscaleAlpha => buf[..px * 2]
      .chunks_exact(2)
      .flat_map(|p| [p[0], p[0], p[0], p[1]])
      .collect(),
    png::ColorType::Grayscale => {
      buf[..px].iter().flat_map(|&g| [g, g, g, 255]).collect()
    }
    // Palettes are expanded by `normalize_to_color8`.
    png::ColorType::Indexed => return None,
  };
  image::RgbaImage::from_raw(w, h, rgba)
}

/// Draws color bitmap glyphs for one text renderer.
pub(crate) struct ColorGlyphs {
  pipeline: wgpu::RenderPipeline,
  globals: wgpu::Buffer,
  bind_group: wgpu::BindGroup,
  atlas: wgpu::Texture,
  instances: Vec<Instance>,
  buffer: wgpu::Buffer,
  capacity: usize,
  /// Decoded glyphs by (font index in the brush, glyph id); `None` for
  /// glyphs without a usable bitmap.
  cells: HashMap<(usize, u16), Option<Cell>>,
  next_cell: u32,
}

impl ColorGlyphs {
  pub(crate) fn new(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
  ) -> Self {
    let atlas = device.create_texture(&wgpu::TextureDescriptor {
      label: Some("GloomyColorGlyphAtlas"),
      size: wgpu::Extent3d {
        width: ATLAS,
        height: ATLAS,
        depth_or_array_layers: 1,
      },
      mip_level_count: 1,
      sample_count: 1,
      dimension: wgpu::TextureDimension::D2,
      format: wgpu::TextureFormat::Rgba8UnormSrgb,
      usage: wgpu::TextureUsages::TEXTURE_BINDING
        | wgpu::TextureUsages::COPY_DST,
      view_formats: &[],
    });
    let view = atlas.create_view(&wgpu::TextureViewDescriptor::default());
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
      label: Some("GloomyColorGlyphSampler"),
      mag_filter: wgpu::FilterMode::Linear,
      min_filter: wgpu::FilterMode::Linear,
      ..Default::default()
    });
    let globals =
      device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("GloomyColorGlyphGlobals"),
        contents: bytemuck::cast_slice(&[Globals {
          screen: [1.0, 1.0],
          pad: [0.0; 2],
        }]),
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
      });
    let layout =
      device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("GloomyColorGlyphLayout"),
        entries: &[
          wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX,
            ty: wgpu::BindingType::Buffer {
              ty: wgpu::BufferBindingType::Uniform,
              has_dynamic_offset: false,
              min_binding_size: None,
            },
            count: None,
          },
          wgpu::BindGroupLayoutEntry {
            binding: 1,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
              multisampled: false,
              view_dimension: wgpu::TextureViewDimension::D2,
              sample_type: wgpu::TextureSampleType::Float { filterable: true },
            },
            count: None,
          },
          wgpu::BindGroupLayoutEntry {
            binding: 2,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(
              wgpu::SamplerBindingType::Filtering,
            ),
            count: None,
          },
        ],
      });
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
      label: Some("GloomyColorGlyphBindGroup"),
      layout: &layout,
      entries: &[
        wgpu::BindGroupEntry {
          binding: 0,
          resource: globals.as_entire_binding(),
        },
        wgpu::BindGroupEntry {
          binding: 1,
          resource: wgpu::BindingResource::TextureView(&view),
        },
        wgpu::BindGroupEntry {
          binding: 2,
          resource: wgpu::BindingResource::Sampler(&sampler),
        },
      ],
    });
    let pipeline_layout =
      device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("GloomyColorGlyphPipelineLayout"),
        bind_group_layouts: &[&layout],
        push_constant_ranges: &[],
      });
    let shader = device
      .create_shader_module(wgpu::include_wgsl!("shaders/color_glyph.wgsl"));
    let pipeline =
      device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("GloomyColorGlyphPipeline"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
          module: &shader,
          entry_point: "vs_main",
          buffers: &[wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Instance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![
              0 => Float32x4,
              1 => Float32x4,
              2 => Float32,
            ],
          }],
          compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        fragment: Some(wgpu::FragmentState {
          module: &shader,
          entry_point: "fs_main",
          compilation_options: wgpu::PipelineCompilationOptions::default(),
          targets: &[Some(wgpu::ColorTargetState {
            format,
            blend: Some(wgpu::BlendState::ALPHA_BLENDING),
            write_mask: wgpu::ColorWrites::ALL,
          })],
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
      });
    let capacity = 64;
    let buffer = Self::make_buffer(device, capacity);
    Self {
      pipeline,
      globals,
      bind_group,
      atlas,
      instances: Vec::new(),
      buffer,
      capacity,
      cells: HashMap::new(),
      next_cell: 0,
    }
  }

  fn make_buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
      label: Some("GloomyColorGlyphInstances"),
      size: (capacity * std::mem::size_of::<Instance>()) as u64,
      usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
      mapped_at_creation: false,
    })
  }

  /// Forgets the quads of the previous frame.
  pub(crate) fn begin_frame(&mut self) {
    self.instances.clear();
  }

  /// Number of quads queued so far this frame.
  pub(crate) fn len(&self) -> u32 {
    self.instances.len() as u32
  }

  /// Queues glyph `glyph` of `font` (index `font_index` in the brush),
  /// positioned by the glyph brush layout in physical pixels. Returns
  /// whether the glyph has a color bitmap (and was queued).
  pub(crate) fn push(
    &mut self,
    queue: &wgpu::Queue,
    font_index: usize,
    font: &FontArc,
    glyph: &Glyph,
    alpha: f32,
  ) -> bool {
    let key = (font_index, glyph.id.0);
    let cell = match self.cells.get(&key) {
      Some(c) => *c,
      None => {
        let c = self.upload(queue, font, glyph);
        self.cells.insert(key, c);
        c
      }
    };
    let Some(cell) = cell else { return false };
    // Pixels per em at this glyph's scale (`PxScale` is the height from
    // descent to ascent, not the em).
    let upem = font.units_per_em().unwrap_or(1000.0);
    let em = glyph.scale.y * upem / font.height_unscaled().max(1.0);
    let [left, top, w, h] = cell.em_box;
    self.instances.push(Instance {
      rect: [
        glyph.position.x + left * em,
        glyph.position.y - top * em,
        w * em,
        h * em,
      ],
      uv: cell.uv,
      alpha,
      pad: [0.0; 3],
    });
    true
  }

  /// Decodes the bitmap of `glyph` and copies it into a free cell.
  fn upload(
    &mut self,
    queue: &wgpu::Queue,
    font: &FontArc,
    glyph: &Glyph,
  ) -> Option<Cell> {
    if font.outline(glyph.id).is_some() {
      return None;
    }
    let img = font.glyph_raster_image2(glyph.id, u16::MAX)?;
    let rgba = match img.format {
      GlyphImageFormat::Png => decode_png(img.data)?,
      GlyphImageFormat::BitmapPremulBgra32 => {
        let (w, h) = (img.width as u32, img.height as u32);
        let mut out = image::RgbaImage::new(w, h);
        for (i, px) in
          img.data.chunks_exact(4).enumerate().take((w * h) as usize)
        {
          let a = px[3] as f32 / 255.0;
          let un = |v: u8| {
            if a > 0.0 {
              (v as f32 / a).min(255.0) as u8
            } else {
              0
            }
          };
          out.put_pixel(
            i as u32 % w,
            i as u32 / w,
            image::Rgba([un(px[2]), un(px[1]), un(px[0]), px[3]]),
          );
        }
        out
      }
      _ => return None,
    };
    let (iw, ih) = rgba.dimensions();
    if iw == 0 || ih == 0 || img.pixels_per_em == 0 {
      return None;
    }
    // Scale to fit the cell, keeping the aspect ratio.
    let inner = (CELL - 2) as f32;
    let k = (inner / iw as f32).min(inner / ih as f32).min(1.0);
    let (w, h) = (
      ((iw as f32 * k).round() as u32).max(1),
      ((ih as f32 * k).round() as u32).max(1),
    );
    let scaled = if (w, h) == (iw, ih) {
      rgba
    } else {
      image::imageops::resize(
        &rgba,
        w,
        h,
        image::imageops::FilterType::Triangle,
      )
    };
    if self.next_cell >= CELLS_PER_ROW * CELLS_PER_ROW {
      // Full: start over. Glyphs still in use are uploaded again.
      self.cells.clear();
      self.next_cell = 0;
    }
    let n = self.next_cell;
    self.next_cell += 1;
    let x = (n % CELLS_PER_ROW) * CELL + 1;
    let y = (n / CELLS_PER_ROW) * CELL + 1;
    queue.write_texture(
      wgpu::ImageCopyTexture {
        texture: &self.atlas,
        mip_level: 0,
        origin: wgpu::Origin3d { x, y, z: 0 },
        aspect: wgpu::TextureAspect::All,
      },
      scaled.as_raw(),
      wgpu::ImageDataLayout {
        offset: 0,
        bytes_per_row: Some(4 * w),
        rows_per_image: Some(h),
      },
      wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
    );
    let s = ATLAS as f32;
    let ppem = img.pixels_per_em as f32;
    // The bitmap's bottom sits `origin.y` above the baseline.
    Some(Cell {
      uv: [x as f32 / s, y as f32 / s, (x + w) as f32 / s, (y + h) as f32 / s],
      em_box: [
        img.origin.x / ppem,
        (img.origin.y + img.height as f32) / ppem,
        img.width as f32 / ppem,
        img.height as f32 / ppem,
      ],
    })
  }

  /// Uploads this frame's quads. Call before the render passes.
  pub(crate) fn prepare(
    &mut self,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    width: u32,
    height: u32,
  ) {
    queue.write_buffer(
      &self.globals,
      0,
      bytemuck::cast_slice(&[Globals {
        screen: [width as f32, height as f32],
        pad: [0.0; 2],
      }]),
    );
    if self.instances.is_empty() {
      return;
    }
    if self.instances.len() > self.capacity {
      self.capacity = self.instances.len().next_power_of_two();
      self.buffer = Self::make_buffer(device, self.capacity);
    }
    queue.write_buffer(&self.buffer, 0, bytemuck::cast_slice(&self.instances));
  }

  /// Draws quads `range` of this frame into `pass`.
  pub(crate) fn draw<'a>(
    &'a self,
    pass: &mut wgpu::RenderPass<'a>,
    range: Range<u32>,
  ) {
    if range.is_empty() {
      return;
    }
    pass.set_pipeline(&self.pipeline);
    pass.set_bind_group(0, &self.bind_group, &[]);
    pass.set_vertex_buffer(0, self.buffer.slice(..));
    pass.draw(0..6, range);
  }
}
