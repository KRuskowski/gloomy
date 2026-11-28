// Color glyphs (bitmap emoji) drawn as textured quads from an atlas.

struct Globals {
  screen: vec2<f32>,
  pad: vec2<f32>,
};

@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var atlas_sampler: sampler;

struct Instance {
  // Left, top, width, height in physical pixels.
  @location(0) rect: vec4<f32>,
  // Atlas coordinates: left, top, right, bottom.
  @location(1) uv: vec4<f32>,
  @location(2) alpha: f32,
};

struct VertexOut {
  @builtin(position) pos: vec4<f32>,
  @location(0) uv: vec2<f32>,
  @location(1) alpha: f32,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, inst: Instance) -> VertexOut {
  var corners = array<vec2<f32>, 6>(
    vec2<f32>(0.0, 0.0),
    vec2<f32>(1.0, 0.0),
    vec2<f32>(0.0, 1.0),
    vec2<f32>(0.0, 1.0),
    vec2<f32>(1.0, 0.0),
    vec2<f32>(1.0, 1.0),
  );
  let c = corners[vi];
  let p = inst.rect.xy + c * inst.rect.zw;
  var out: VertexOut;
  out.pos = vec4<f32>(
    p.x / globals.screen.x * 2.0 - 1.0,
    1.0 - p.y / globals.screen.y * 2.0,
    0.0,
    1.0,
  );
  out.uv = inst.uv.xy + c * (inst.uv.zw - inst.uv.xy);
  out.alpha = inst.alpha;
  return out;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
  let c = textureSample(atlas, atlas_sampler, in.uv);
  return vec4<f32>(c.rgb, c.a * in.alpha);
}
