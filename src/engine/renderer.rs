//! The wgpu renderer.
//!
//! Frame graph: shadow map -> 4x MSAA HDR scene (sky, tower, parts, ghosts,
//! ribbons, sprites) -> bloom pyramid -> composite -> UI overlay.
//!
//! It draws either to a window surface or to an offscreen texture; the latter
//! powers `--headless` smoke tests and screenshots through identical code.

use crate::engine::frame::{
    Actor, CylInstance, FrameData, LocalInstance, MAX_LIGHTS, RibbonVertex, Sprite,
};
use crate::engine::mesh::{CylBox, MeshBuilder, PRIM_COUNT, Prim, Vertex, build_prim};
use crate::engine::pixel::Canvas;
use crate::engine::ui::{ATLAS_SIZE, UiBatch, UiQuad};
use crate::math::cylindrical::{radial, tangent};
use bytemuck::{Pod, Zeroable};
use glam::Vec3;
use glam::camera::rh::{proj, view};
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
use wgpu::util::DeviceExt;
use winit::window::Window;

const HDR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const SAMPLES: u32 = 4;
const SHADOW_SIZE: u32 = 2048;
const BLOOM_LEVELS: usize = 6;
/// Vertical half-extent around the camera that can be visible.
const VIEW_SPAN: f32 = 30.0;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    view_proj: [[f32; 4]; 4],
    inv_view_proj: [[f32; 4]; 4],
    light_vp: [[f32; 4]; 4],
    cam_pos: [f32; 4],
    cam_cyl: [f32; 4],
    key_dir: [f32; 4],
    key_color: [f32; 4],
    amb_up: [f32; 4],
    amb_down: [f32; 4],
    fog: [f32; 4],
    abyss: [f32; 4],
    sky_top: [f32; 4],
    sky_low: [f32; 4],
    stone_a: [f32; 4],
    stone_b: [f32; 4],
    metal: [f32; 4],
    accent: [f32; 4],
    accent2: [f32; 4],
    player: [f32; 4],
    skin: [f32; 4],
    cloud_y: [f32; 4],
    cloud_d: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct LightRaw {
    pos: [f32; 4],
    color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct PostRaw {
    vignette: f32,
    aberration: f32,
    damage: f32,
    fade: f32,
    bloom: f32,
    time: f32,
    desaturate: f32,
    encode_srgb: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ScreenRaw {
    size: [f32; 2],
    time: f32,
    encode_srgb: f32,
}

/// Side of the square texture that character canvases are packed into.
const SHEET_SIZE: u32 = 1024;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ActorRaw {
    pos: [f32; 4],
    cell: [f32; 4],
    origin: [f32; 4],
    ghost: [f32; 4],
}

/// Shelf-pack canvases, uploading each distinct one once. Returns solid
/// instances followed by ghosts, and the number of solid ones.
fn pack_actors(
    actors: &[Actor],
    mut upload: impl FnMut(u32, u32, &Canvas),
) -> (Vec<ActorRaw>, u32) {
    let mut placed: Vec<(*const Canvas, (u32, u32))> = Vec::new();
    let (mut x, mut y, mut row) = (0, 0, 0);
    let (mut solid, mut ghosts) = (Vec::new(), Vec::new());
    for a in actors {
        let key = Arc::as_ptr(&a.canvas);
        let (w, h) = (a.canvas.w as u32, a.canvas.h as u32);
        let known = placed.iter().find(|p| p.0 == key).map(|p| p.1);
        let at = match known {
            Some(at) => at,
            None => {
                if x + w > SHEET_SIZE {
                    (x, y, row) = (0, y + row, 0);
                }
                if y + h > SHEET_SIZE || w > SHEET_SIZE {
                    // Far more characters than ever share a screen.
                    continue;
                }
                let at = (x, y);
                upload(x, y, &a.canvas);
                x += w;
                row = row.max(h);
                placed.push((key, at));
                at
            }
        };
        let raw = ActorRaw {
            pos: a.pos.extend(a.pixel).to_array(),
            cell: [at.0 as f32, at.1 as f32, w as f32, h as f32],
            origin: [a.canvas.ox as f32, a.canvas.oy as f32, a.flash, a.lift],
            ghost: a.ghost.map_or([0.0; 4], |g| g.to_array()),
        };
        if a.ghost.is_some() {
            ghosts.push(raw);
        } else {
            solid.push(raw);
        }
    }
    let n = solid.len() as u32;
    solid.extend(ghosts);
    (solid, n)
}

/// CPU-side stage meshes, built on the loading thread.
#[derive(Default)]
pub struct StageGeometry {
    /// Static cylindrical geometry with its altitude span, for culling.
    pub chunks: Vec<(MeshBuilder, f32, f32)>,
    /// Meshes for moving platforms, referenced by `CylDraw::mesh`.
    pub dynamic: Vec<MeshBuilder>,
    /// Static props.
    pub props: Vec<(Prim, LocalInstance)>,
    /// Every box in `chunks`, so that nothing shares a plane with them.
    pub placed: Vec<CylBox>,
}

impl StageGeometry {
    /// Begin a chunk that keeps clear of all those before it.
    pub fn start(&mut self) -> MeshBuilder {
        let mut m = MeshBuilder::cylindrical();
        m.around = std::mem::take(&mut self.placed);
        m
    }

    /// Finish a chunk from [`Self::start`] that lies between `y0` and `y1`.
    pub fn add(&mut self, mut m: MeshBuilder, y0: f32, y1: f32) {
        self.placed = std::mem::take(&mut m.around);
        self.placed.append(&mut m.placed);
        if !m.indices.is_empty() {
            self.chunks.push((m, y0, y1));
        }
    }
}

struct GpuMesh {
    vb: wgpu::Buffer,
    ib: wgpu::Buffer,
}

struct StageGpu {
    mesh: GpuMesh,
    chunks: Vec<(Range<u32>, f32, f32)>,
    dynamic: Vec<Range<u32>>,
    props: wgpu::Buffer,
    prop_ranges: [Range<u32>; PRIM_COUNT],
}

/// Vertex buffer that grows to fit whatever is written each frame.
struct DynBuffer {
    buf: wgpu::Buffer,
    label: &'static str,
}

impl DynBuffer {
    fn new(device: &wgpu::Device, label: &'static str, size: u64) -> Self {
        Self {
            buf: Self::make(device, label, size),
            label,
        }
    }

    fn make(device: &wgpu::Device, label: &str, size: u64) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    fn write<T: Pod>(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, data: &[T]) {
        if data.is_empty() {
            return;
        }
        let bytes: &[u8] = bytemuck::cast_slice(data);
        if bytes.len() as u64 > self.buf.size() {
            self.buf = Self::make(device, self.label, (bytes.len() as u64).next_power_of_two());
        }
        queue.write_buffer(&self.buf, 0, bytes);
    }
}

struct Targets {
    msaa: wgpu::TextureView,
    depth: wgpu::TextureView,
    hdr: wgpu::TextureView,
    bloom: Vec<wgpu::TextureView>,
    /// down[i] reads level i-1 (or hdr); up[i] reads level i+1.
    down_bg: Vec<wgpu::BindGroup>,
    up_bg: Vec<wgpu::BindGroup>,
    composite_bg: wgpu::BindGroup,
}

struct Pipelines {
    sky: wgpu::RenderPipeline,
    cyl: wgpu::RenderPipeline,
    local: wgpu::RenderPipeline,
    actor: wgpu::RenderPipeline,
    actor_ghost: wgpu::RenderPipeline,
    actor_shadow: wgpu::RenderPipeline,
    shadow_cyl: wgpu::RenderPipeline,
    shadow_local: wgpu::RenderPipeline,
    sprite: wgpu::RenderPipeline,
    ribbon: wgpu::RenderPipeline,
    prefilter: wgpu::RenderPipeline,
    down: wgpu::RenderPipeline,
    up: wgpu::RenderPipeline,
    composite: wgpu::RenderPipeline,
    ui: wgpu::RenderPipeline,
}

enum Output {
    Window {
        window: Arc<Window>,
        surface: wgpu::Surface<'static>,
        config: Box<wgpu::SurfaceConfiguration>,
    },
    Offscreen(wgpu::Texture),
}

pub struct Renderer {
    instance: wgpu::Instance,
    device: wgpu::Device,
    queue: wgpu::Queue,
    output: Output,
    size: (u32, u32),
    encode_srgb: bool,
    pipes: Pipelines,
    targets: Targets,
    post_bgl: wgpu::BindGroupLayout,
    linear: wgpu::Sampler,
    globals: wgpu::Buffer,
    lights: wgpu::Buffer,
    post: wgpu::Buffer,
    screen: wgpu::Buffer,
    scene_bg: wgpu::BindGroup,
    shadow_bg: wgpu::BindGroup,
    ui_bg: wgpu::BindGroup,
    shadow_view: wgpu::TextureView,
    sheet: wgpu::Texture,
    sheet_bg: wgpu::BindGroup,
    actors: DynBuffer,
    atlas: wgpu::Texture,
    prim_mesh: GpuMesh,
    prim_ranges: Vec<Range<u32>>,
    stage: Option<StageGpu>,
    cyl_inst: DynBuffer,
    local_inst: DynBuffer,
    sprites: DynBuffer,
    ribbons: DynBuffer,
    ui_inst: DynBuffer,
    /// Where to save a picture of the next frame.
    wanted: Option<PathBuf>,
    /// A picture is still on its way back from the GPU.
    copying: bool,
    pub adapter_name: String,
}

const COMMON: &str = include_str!("../../assets/shaders/common.wgsl");
const LIGHTING: &str = include_str!("../../assets/shaders/lighting.wgsl");

/// `(name, wgsl)` for every shader module, exactly as handed to wgpu.
pub fn shader_sources() -> [(&'static str, String); 6] {
    let with_common = |s: &str| format!("{COMMON}\n{s}");
    let lit = |s: &str| format!("{COMMON}\n{LIGHTING}\n{s}");
    [
        (
            "world",
            lit(include_str!("../../assets/shaders/world.wgsl")),
        ),
        (
            "actor",
            lit(include_str!("../../assets/shaders/actor.wgsl")),
        ),
        (
            "sky",
            with_common(include_str!("../../assets/shaders/sky.wgsl")),
        ),
        (
            "sprite",
            with_common(include_str!("../../assets/shaders/sprite.wgsl")),
        ),
        (
            "post",
            include_str!("../../assets/shaders/post.wgsl").to_string(),
        ),
        (
            "ui",
            include_str!("../../assets/shaders/ui.wgsl").to_string(),
        ),
    ]
}

const PREMULTIPLIED: wgpu::BlendState = wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING;

const ADDITIVE: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    },
};

fn upload_mesh(device: &wgpu::Device, label: &str, verts: &[Vertex], indices: &[u32]) -> GpuMesh {
    GpuMesh {
        vb: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents: bytemuck::cast_slice(verts),
            usage: wgpu::BufferUsages::VERTEX,
        }),
        ib: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents: bytemuck::cast_slice(indices),
            usage: wgpu::BufferUsages::INDEX,
        }),
    }
}

/// Append a mesh to shared buffers, returning its index range.
fn append(verts: &mut Vec<Vertex>, indices: &mut Vec<u32>, m: &MeshBuilder) -> Range<u32> {
    let base = verts.len() as u32;
    let start = indices.len() as u32;
    verts.extend_from_slice(&m.verts);
    indices.extend(m.indices.iter().map(|i| i + base));
    start..indices.len() as u32
}

fn uniform_buffer(device: &wgpu::Device, label: &str, size: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: size as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn texture(
    device: &wgpu::Device,
    label: &str,
    (width, height): (u32, u32),
    format: wgpu::TextureFormat,
    sample_count: u32,
    usage: wgpu::TextureUsages,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        texture_binding_view_dimension: None,
        view_formats: &[],
    })
}

struct PipeDesc<'a> {
    label: &'a str,
    layout: &'a wgpu::PipelineLayout,
    module: &'a wgpu::ShaderModule,
    vs: &'a str,
    fs: Option<&'a str>,
    buffers: &'a [Option<wgpu::VertexBufferLayout<'a>>],
    format: wgpu::TextureFormat,
    blend: Option<wgpu::BlendState>,
    /// (depth writes, compare, bias)
    depth: Option<(bool, wgpu::CompareFunction, i32)>,
    samples: u32,
    strip: bool,
    cull: bool,
}

fn pipeline(device: &wgpu::Device, d: PipeDesc) -> wgpu::RenderPipeline {
    let targets = [Some(wgpu::ColorTargetState {
        format: d.format,
        blend: d.blend,
        write_mask: wgpu::ColorWrites::ALL,
    })];
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(d.label),
        layout: Some(d.layout),
        vertex: wgpu::VertexState {
            module: d.module,
            entry_point: Some(d.vs),
            compilation_options: Default::default(),
            buffers: d.buffers,
        },
        primitive: wgpu::PrimitiveState {
            topology: if d.strip {
                wgpu::PrimitiveTopology::TriangleStrip
            } else {
                wgpu::PrimitiveTopology::TriangleList
            },
            cull_mode: d.cull.then_some(wgpu::Face::Back),
            ..Default::default()
        },
        depth_stencil: d
            .depth
            .map(|(write, compare, bias)| wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(write),
                depth_compare: Some(compare),
                stencil: Default::default(),
                bias: wgpu::DepthBiasState {
                    constant: bias,
                    slope_scale: if bias != 0 { 2.0 } else { 0.0 },
                    clamp: 0.0,
                },
            }),
        multisample: wgpu::MultisampleState {
            count: d.samples,
            ..Default::default()
        },
        fragment: d.fs.map(|fs| wgpu::FragmentState {
            module: d.module,
            entry_point: Some(fs),
            compilation_options: Default::default(),
            // Shadow passes may still need a fragment stage to cut out sprites.
            targets: if d.samples == 1 && d.depth.is_some() {
                &[]
            } else {
                &targets
            },
        }),
        multiview_mask: None,
        cache: None,
    })
}

fn bgl_uniform(binding: u32, vis: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: vis,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn bgl_texture(binding: u32, sample: wgpu::TextureSampleType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: sample,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn bgl_sampler(binding: u32, ty: wgpu::SamplerBindingType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(ty),
        count: None,
    }
}

const FILTERABLE: wgpu::TextureSampleType = wgpu::TextureSampleType::Float { filterable: true };

fn present_mode(vsync: bool, caps: &wgpu::SurfaceCapabilities) -> wgpu::PresentMode {
    if vsync {
        return wgpu::PresentMode::Fifo;
    }
    [wgpu::PresentMode::Mailbox, wgpu::PresentMode::Immediate]
        .into_iter()
        .find(|m| caps.present_modes.contains(m))
        .unwrap_or(wgpu::PresentMode::Fifo)
}

impl Renderer {
    /// `watched` allows [`Self::snapshot`], where the system can do it.
    pub fn for_window(window: Arc<Window>, vsync: bool, watched: bool) -> Result<Self, String> {
        let size = window.inner_size();
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let surface = instance
            .create_surface(window.clone())
            .map_err(|e| format!("could not create a window surface: {e}"))?;
        let adapter = Self::adapter(&instance, Some(&surface))?;
        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| f.has_srgb_suffix())
            .or(caps.formats.first().copied())
            .ok_or("the window surface supports no texture formats")?;
        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .ok_or("the GPU cannot present to this window")?;
        config.format = format;
        config.present_mode = present_mode(vsync, &caps);
        config.desired_maximum_frame_latency = 1;
        if watched {
            config.usage |= caps.usages & wgpu::TextureUsages::COPY_SRC;
        }
        let (device, queue) = Self::device(&adapter)?;
        surface.configure(&device, &config);
        let output = Output::Window {
            window,
            surface,
            config: Box::new(config),
        };
        Self::build(
            instance,
            &adapter,
            device,
            queue,
            output,
            (size.width.max(1), size.height.max(1)),
            format,
        )
    }

    pub fn offscreen(width: u32, height: u32) -> Result<Self, String> {
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let adapter = Self::adapter(&instance, None)?;
        let (device, queue) = Self::device(&adapter)?;
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let tex = texture(
            &device,
            "offscreen",
            (width, height),
            format,
            1,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        );
        Self::build(
            instance,
            &adapter,
            device,
            queue,
            Output::Offscreen(tex),
            (width, height),
            format,
        )
    }

    fn adapter(
        instance: &wgpu::Instance,
        surface: Option<&wgpu::Surface<'static>>,
    ) -> Result<wgpu::Adapter, String> {
        let request = |fallback| {
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                force_fallback_adapter: fallback,
                compatible_surface: surface,
                ..Default::default()
            }))
        };
        request(false)
            .or_else(|_| request(true))
            .map_err(|e| format!("no compatible GPU found: {e}"))
    }

    fn device(adapter: &wgpu::Adapter) -> Result<(wgpu::Device, wgpu::Queue), String> {
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("revolve"),
            required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
            ..Default::default()
        }))
        .map_err(|e| format!("could not open the GPU: {e}"))
    }

    fn build(
        instance: wgpu::Instance,
        adapter: &wgpu::Adapter,
        device: wgpu::Device,
        queue: wgpu::Queue,
        output: Output,
        size: (u32, u32),
        format: wgpu::TextureFormat,
    ) -> Result<Self, String> {
        let info = adapter.get_info();
        let adapter_name = format!("{} ({:?})", info.name, info.backend);
        log::info!("rendering on {adapter_name}");

        let both = wgpu::ShaderStages::VERTEX_FRAGMENT;
        let frag = wgpu::ShaderStages::FRAGMENT;
        let bgl = |label: &str, entries: &[wgpu::BindGroupLayoutEntry]| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some(label),
                entries,
            })
        };
        let scene_bgl = bgl(
            "scene",
            &[
                bgl_uniform(0, both),
                bgl_uniform(1, frag),
                bgl_texture(2, wgpu::TextureSampleType::Depth),
                bgl_sampler(3, wgpu::SamplerBindingType::Comparison),
            ],
        );
        let shadow_bgl = bgl("shadow", &[bgl_uniform(0, both)]);
        let post_bgl = bgl(
            "post",
            &[
                bgl_texture(0, FILTERABLE),
                bgl_sampler(1, wgpu::SamplerBindingType::Filtering),
                bgl_texture(2, FILTERABLE),
                bgl_uniform(3, frag),
            ],
        );
        let ui_bgl = bgl(
            "ui",
            &[
                bgl_uniform(0, both),
                bgl_texture(1, FILTERABLE),
                bgl_sampler(2, wgpu::SamplerBindingType::Filtering),
            ],
        );

        let sheet_bgl = bgl("character sheet", &[bgl_texture(0, FILTERABLE)]);

        let globals = uniform_buffer(&device, "globals", size_of::<Globals>());
        let lights = uniform_buffer(&device, "lights", size_of::<LightRaw>() * MAX_LIGHTS);
        let post = uniform_buffer(&device, "post", size_of::<PostRaw>());
        let screen = uniform_buffer(&device, "screen", size_of::<ScreenRaw>());

        let linear = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("linear"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let compare = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shadow compare"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        let sampled = wgpu::TextureUsages::TEXTURE_BINDING;
        let attach = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let shadow_view = texture(
            &device,
            "shadow map",
            (SHADOW_SIZE, SHADOW_SIZE),
            DEPTH,
            1,
            attach | sampled,
        )
        .create_view(&Default::default());
        let atlas = texture(
            &device,
            "glyph atlas",
            (ATLAS_SIZE, ATLAS_SIZE),
            wgpu::TextureFormat::R8Unorm,
            1,
            sampled | wgpu::TextureUsages::COPY_DST,
        );
        let atlas_view = atlas.create_view(&Default::default());

        let bind =
            |label: &str, layout: &wgpu::BindGroupLayout, resources: &[wgpu::BindingResource]| {
                let entries: Vec<_> = resources
                    .iter()
                    .enumerate()
                    .map(|(i, r)| wgpu::BindGroupEntry {
                        binding: i as u32,
                        resource: r.clone(),
                    })
                    .collect();
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some(label),
                    layout,
                    entries: &entries,
                })
            };
        let scene_bg = bind(
            "scene",
            &scene_bgl,
            &[
                globals.as_entire_binding(),
                lights.as_entire_binding(),
                wgpu::BindingResource::TextureView(&shadow_view),
                wgpu::BindingResource::Sampler(&compare),
            ],
        );
        let shadow_bg = bind("shadow", &shadow_bgl, &[globals.as_entire_binding()]);
        let ui_bg = bind(
            "ui",
            &ui_bgl,
            &[
                screen.as_entire_binding(),
                wgpu::BindingResource::TextureView(&atlas_view),
                wgpu::BindingResource::Sampler(&linear),
            ],
        );

        let sheet = texture(
            &device,
            "character sheet",
            (SHEET_SIZE, SHEET_SIZE),
            wgpu::TextureFormat::Rgba8UnormSrgb,
            1,
            sampled | wgpu::TextureUsages::COPY_DST,
        );
        let sheet_view = sheet.create_view(&Default::default());
        let sheet_bg = bind(
            "character sheet",
            &sheet_bgl,
            &[wgpu::BindingResource::TextureView(&sheet_view)],
        );

        let layouts = [&scene_bgl, &shadow_bgl, &post_bgl, &ui_bgl, &sheet_bgl];
        let pipes = Self::pipelines(&device, layouts, format);

        let (mut verts, mut indices, mut prim_ranges) = (Vec::new(), Vec::new(), Vec::new());
        for p in 0..PRIM_COUNT {
            prim_ranges.push(append(&mut verts, &mut indices, &build_prim(p)));
        }
        let prim_mesh = upload_mesh(&device, "primitives", &verts, &indices);

        let targets = Self::targets(&device, &post_bgl, &linear, &post, size);
        Ok(Self {
            wanted: None,
            copying: false,
            cyl_inst: DynBuffer::new(&device, "cyl instances", 16 << 10),
            local_inst: DynBuffer::new(&device, "local instances", 128 << 10),
            sprites: DynBuffer::new(&device, "sprites", 64 << 10),
            ribbons: DynBuffer::new(&device, "ribbons", 64 << 10),
            ui_inst: DynBuffer::new(&device, "ui", 128 << 10),
            actors: DynBuffer::new(&device, "actors", 4 << 10),
            instance,
            device,
            queue,
            output,
            size,
            encode_srgb: !format.has_srgb_suffix(),
            pipes,
            targets,
            post_bgl,
            linear,
            globals,
            lights,
            post,
            screen,
            scene_bg,
            shadow_bg,
            ui_bg,
            shadow_view,
            sheet,
            sheet_bg,
            atlas,
            prim_mesh,
            prim_ranges,
            stage: None,
            adapter_name,
        })
    }

    fn pipelines(
        device: &wgpu::Device,
        [scene, shadow, post, ui, sheet]: [&wgpu::BindGroupLayout; 5],
        format: wgpu::TextureFormat,
    ) -> Pipelines {
        let modules = shader_sources().map(|(name, src)| {
            device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(name),
                source: wgpu::ShaderSource::Wgsl(src.into()),
            })
        });
        let [world_m, actor_m, sky_m, sprite_m, post_m, ui_m] = &modules;
        let layout_of = |b: &[Option<&wgpu::BindGroupLayout>]| {
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: None,
                bind_group_layouts: b,
                immediate_size: 0,
            })
        };
        let layout = |b| layout_of(&[Some(b)]);
        let actor_l = layout_of(&[Some(scene), Some(sheet)]);
        let actor_shadow_l = layout_of(&[Some(shadow), Some(sheet)]);
        let (scene_l, shadow_l, post_l, ui_l) =
            (layout(scene), layout(shadow), layout(post), layout(ui));

        let vertex_attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Float32x4, 4 => Uint32];
        let cyl_attrs = wgpu::vertex_attr_array![5 => Float32x4, 6 => Float32x4, 7 => Float32x4];
        let local_attrs = wgpu::vertex_attr_array![5 => Float32x4, 6 => Float32x4, 7 => Float32x4, 8 => Float32x4, 9 => Float32x4];
        let sprite_attrs = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4];
        let ribbon_attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x4];
        let ui_attrs = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4, 5 => Float32x4, 6 => Uint32];
        fn vbl<T>(
            attributes: &[wgpu::VertexAttribute],
            instanced: bool,
        ) -> Option<wgpu::VertexBufferLayout<'_>> {
            Some(wgpu::VertexBufferLayout {
                array_stride: size_of::<T>() as u64,
                step_mode: if instanced {
                    wgpu::VertexStepMode::Instance
                } else {
                    wgpu::VertexStepMode::Vertex
                },
                attributes,
            })
        }
        let cyl_buffers = [
            vbl::<Vertex>(&vertex_attrs, false),
            vbl::<CylInstance>(&cyl_attrs, true),
        ];
        let local_buffers = [
            vbl::<Vertex>(&vertex_attrs, false),
            vbl::<LocalInstance>(&local_attrs, true),
        ];
        let actor_attrs = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4];
        let actor_buffers = [vbl::<ActorRaw>(&actor_attrs, true)];
        let sprite_buffers = [vbl::<Sprite>(&sprite_attrs, true)];
        let ribbon_buffers = [vbl::<RibbonVertex>(&ribbon_attrs, false)];
        let ui_buffers = [vbl::<UiQuad>(&ui_attrs, true)];

        use wgpu::CompareFunction::{Less, LessEqual};
        let world = |label, vs, fs, buffers| PipeDesc {
            label,
            layout: &scene_l,
            module: world_m,
            vs,
            fs: Some(fs),
            buffers,
            format: HDR,
            blend: None,
            depth: Some((true, Less, 0)),
            samples: SAMPLES,
            strip: false,
            cull: true,
        };
        let shadow_pipe = |label, vs, fs, buffers| PipeDesc {
            layout: &shadow_l,
            fs,
            samples: 1,
            depth: Some((true, Less, 2)),
            ..world(label, vs, "", buffers)
        };
        let post_pipe = |label, fs, format, blend| PipeDesc {
            label,
            layout: &post_l,
            module: post_m,
            vs: "vs_full",
            fs: Some(fs),
            buffers: &[],
            format,
            blend,
            depth: None,
            samples: 1,
            strip: false,
            cull: false,
        };
        let make = |d| pipeline(device, d);
        Pipelines {
            sky: make(PipeDesc {
                module: sky_m,
                depth: Some((false, LessEqual, 0)),
                cull: false,
                ..world("sky", "vs_sky", "fs_sky", &[])
            }),
            cyl: make(world("cyl", "vs_cyl", "fs_world", &cyl_buffers)),
            local: make(world("local", "vs_local", "fs_world", &local_buffers)),
            actor: make(PipeDesc {
                module: actor_m,
                layout: &actor_l,
                strip: true,
                cull: false,
                ..world("actor", "vs_actor", "fs_actor", &actor_buffers)
            }),
            actor_ghost: make(PipeDesc {
                module: actor_m,
                layout: &actor_l,
                strip: true,
                cull: false,
                blend: Some(ADDITIVE),
                depth: Some((false, LessEqual, 0)),
                ..world("actor ghost", "vs_actor", "fs_actor_ghost", &actor_buffers)
            }),
            actor_shadow: make(PipeDesc {
                module: actor_m,
                layout: &actor_shadow_l,
                fs: Some("fs_actor_shadow"),
                samples: 1,
                strip: true,
                cull: false,
                ..world("actor shadow", "vs_actor_shadow", "", &actor_buffers)
            }),
            shadow_cyl: make(shadow_pipe(
                "shadow cyl",
                "vs_shadow_cyl",
                Some("fs_shadow_cyl"),
                &cyl_buffers,
            )),
            shadow_local: make(shadow_pipe(
                "shadow local",
                "vs_shadow_local",
                None,
                &local_buffers,
            )),
            sprite: make(PipeDesc {
                module: sprite_m,
                blend: Some(PREMULTIPLIED),
                depth: Some((false, LessEqual, 0)),
                strip: true,
                cull: false,
                ..world("sprite", "vs_sprite", "fs_sprite", &sprite_buffers)
            }),
            ribbon: make(PipeDesc {
                module: sprite_m,
                blend: Some(PREMULTIPLIED),
                depth: Some((false, LessEqual, 0)),
                cull: false,
                ..world("ribbon", "vs_ribbon", "fs_ribbon", &ribbon_buffers)
            }),
            prefilter: make(post_pipe("bloom prefilter", "fs_prefilter", HDR, None)),
            down: make(post_pipe("bloom down", "fs_down", HDR, None)),
            up: make(post_pipe("bloom up", "fs_up", HDR, Some(ADDITIVE))),
            composite: make(post_pipe("composite", "fs_composite", format, None)),
            ui: make(PipeDesc {
                label: "ui",
                layout: &ui_l,
                module: ui_m,
                vs: "vs_ui",
                fs: Some("fs_ui"),
                buffers: &ui_buffers,
                format,
                blend: Some(PREMULTIPLIED),
                depth: None,
                samples: 1,
                strip: true,
                cull: false,
            }),
        }
    }

    fn targets(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        post: &wgpu::Buffer,
        size: (u32, u32),
    ) -> Targets {
        let attach = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let sampled = attach | wgpu::TextureUsages::TEXTURE_BINDING;
        let view = |label: &str, size, format, samples, usage| {
            texture(device, label, size, format, samples, usage).create_view(&Default::default())
        };
        let msaa = view("scene msaa", size, HDR, SAMPLES, attach);
        let depth = view("scene depth", size, DEPTH, SAMPLES, attach);
        let hdr = view("scene hdr", size, HDR, 1, sampled);
        let bloom: Vec<_> = (0..BLOOM_LEVELS)
            .map(|i| {
                let s = ((size.0 >> (i + 1)).max(1), (size.1 >> (i + 1)).max(1));
                view("bloom", s, HDR, 1, sampled)
            })
            .collect();
        let bind = |src: &wgpu::TextureView, second: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("post"),
                layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(src),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(second),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: post.as_entire_binding(),
                    },
                ],
            })
        };
        let down_bg = (0..BLOOM_LEVELS)
            .map(|i| {
                let src = if i == 0 { &hdr } else { &bloom[i - 1] };
                bind(src, src)
            })
            .collect();
        let up_bg = (0..BLOOM_LEVELS - 1)
            .map(|i| bind(&bloom[i + 1], &bloom[i + 1]))
            .collect();
        let composite_bg = bind(&hdr, &bloom[0]);
        Targets {
            msaa,
            depth,
            hdr,
            bloom,
            down_bg,
            up_bg,
            composite_bg,
        }
    }

    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 || (width, height) == self.size {
            return;
        }
        self.size = (width, height);
        if let Output::Window {
            surface, config, ..
        } = &mut self.output
        {
            config.width = width;
            config.height = height;
            surface.configure(&self.device, config);
        }
        self.targets = Self::targets(
            &self.device,
            &self.post_bgl,
            &self.linear,
            &self.post,
            self.size,
        );
    }

    pub fn set_vsync(&mut self, vsync: bool) {
        if let Output::Window {
            surface, config, ..
        } = &mut self.output
        {
            let mode = if vsync {
                wgpu::PresentMode::Fifo
            } else {
                wgpu::PresentMode::AutoNoVsync
            };
            if config.present_mode != mode {
                config.present_mode = mode;
                surface.configure(&self.device, config);
            }
        }
    }

    pub fn upload_stage(&mut self, geo: &StageGeometry) {
        let (mut verts, mut indices) = (Vec::new(), Vec::new());
        let chunks = geo
            .chunks
            .iter()
            .map(|(m, y0, y1)| (append(&mut verts, &mut indices, m), *y0, *y1))
            .collect();
        let dynamic = geo
            .dynamic
            .iter()
            .map(|m| append(&mut verts, &mut indices, m))
            .collect();
        let mut props: Vec<LocalInstance> = Vec::with_capacity(geo.props.len().max(1));
        let prop_ranges = std::array::from_fn(|p| {
            let start = props.len() as u32;
            props.extend(
                geo.props
                    .iter()
                    .filter(|(k, _)| *k as usize == p)
                    .map(|(_, i)| *i),
            );
            start..props.len() as u32
        });
        if props.is_empty() {
            props.push(LocalInstance::zeroed());
        }
        self.stage = Some(StageGpu {
            mesh: upload_mesh(&self.device, "stage", &verts, &indices),
            chunks,
            dynamic,
            props: self
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("props"),
                    contents: bytemuck::cast_slice(&props),
                    usage: wgpu::BufferUsages::VERTEX,
                }),
            prop_ranges,
        });
    }

    fn write_uniforms(&mut self, f: &FrameData, ui: &UiBatch) {
        let p = &f.palette;
        let v4 = |v: Vec3, w: f32| [v.x, v.y, v.z, w];
        // Key light rides over the camera's left shoulder so ledge tops and
        // silhouettes read the same all the way around the tower.
        let to_light =
            (radial(f.cam_theta) * 0.78 - tangent(f.cam_theta) * 0.52 + Vec3::Y * 0.80).normalize();
        let centre = radial(f.cam_theta) * (f.tower_radius - 2.0) + Vec3::Y * f.cam_y;
        let light_view = view::look_at_mat4(centre + to_light * 45.0, centre, Vec3::Y);
        let light_vp =
            proj::directx::orthographic(-19.0, 19.0, -16.0, 16.0, 1.0, 90.0) * light_view;
        let g = Globals {
            view_proj: f.view_proj.to_cols_array_2d(),
            inv_view_proj: f.view_proj.inverse().to_cols_array_2d(),
            light_vp: light_vp.to_cols_array_2d(),
            cam_pos: v4(f.cam_pos, f.time),
            cam_cyl: [f.cam_theta, f.cam_y, f.tower_radius, f.cam_axis_dist],
            key_dir: v4(to_light, p.key_strength),
            key_color: v4(p.key, f.lights.len() as f32),
            amb_up: v4(p.ambient_up, f.post.lightning),
            amb_down: v4(p.ambient_down, 0.0),
            fog: v4(p.fog, p.fog_density),
            abyss: v4(p.abyss, f.abyss_y),
            sky_top: v4(p.sky_top, p.stars),
            sky_low: v4(p.sky_low, p.storm),
            stone_a: v4(p.stone_a, p.block_columns),
            stone_b: v4(p.stone_b, p.wetness),
            metal: v4(p.metal, p.rust),
            accent: v4(p.accent, p.moon),
            accent2: v4(p.accent2, f.turn),
            player: f.player.to_array(),
            skin: p.skin.to_array(),
            cloud_y: p.cloud_y.to_array(),
            cloud_d: p.cloud_d.to_array(),
        };
        self.queue
            .write_buffer(&self.globals, 0, bytemuck::bytes_of(&g));
        let mut raw = [LightRaw::zeroed(); MAX_LIGHTS];
        for (r, l) in raw.iter_mut().zip(&f.lights) {
            r.pos = v4(l.pos, l.radius);
            r.color = v4(l.color, 0.0);
        }
        self.queue
            .write_buffer(&self.lights, 0, bytemuck::bytes_of(&raw));
        let encode = if self.encode_srgb { 1.0 } else { 0.0 };
        self.queue.write_buffer(
            &self.post,
            0,
            bytemuck::bytes_of(&PostRaw {
                vignette: 0.62,
                aberration: 0.004 + f.post.aberration,
                damage: f.post.damage,
                fade: f.post.fade,
                bloom: 0.42,
                time: f.time.fract(),
                desaturate: f.post.desaturate,
                encode_srgb: encode,
            }),
        );
        self.queue.write_buffer(
            &self.screen,
            0,
            bytemuck::bytes_of(&ScreenRaw {
                size: [self.size.0 as f32, self.size.1 as f32],
                time: f.time,
                encode_srgb: encode,
            }),
        );
        if ui.atlas.dirty {
            self.queue.write_texture(
                self.atlas.as_image_copy(),
                &ui.atlas.pixels,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(ATLAS_SIZE),
                    rows_per_image: None,
                },
                wgpu::Extent3d {
                    width: ATLAS_SIZE,
                    height: ATLAS_SIZE,
                    depth_or_array_layers: 1,
                },
            );
        }
    }

    /// Draw one frame. Returns `false` when the surface was unavailable and
    /// the frame was skipped (minimised, resized mid-frame, ...).
    pub fn render(&mut self, frame: &mut FrameData, ui: &mut UiBatch) -> bool {
        frame.cull_lights();
        let surface_tex = match &self.output {
            Output::Offscreen(_) => None,
            Output::Window {
                surface,
                config,
                window,
            } => {
                use wgpu::CurrentSurfaceTexture as C;
                match surface.get_current_texture() {
                    C::Success(t) | C::Suboptimal(t) => Some(t),
                    C::Outdated => {
                        surface.configure(&self.device, config);
                        return false;
                    }
                    C::Lost => {
                        log::warn!("surface lost; recreating it");
                        if let Ok(s) = self.instance.create_surface(window.clone()) {
                            s.configure(&self.device, config);
                            if let Output::Window { surface, .. } = &mut self.output {
                                *surface = s;
                            }
                        }
                        return false;
                    }
                    C::Timeout | C::Occluded | C::Validation => return false,
                }
            }
        };
        let view = match (&surface_tex, &self.output) {
            (Some(t), _) => t.texture.create_view(&Default::default()),
            (None, Output::Offscreen(t)) => t.create_view(&Default::default()),
            _ => return false,
        };

        self.write_uniforms(frame, ui);
        ui.atlas.dirty = false;

        // Instance data: slot 0 is the identity used by static geometry.
        let span = VIEW_SPAN + frame.reach;
        let visible = |y0: f32, y1: f32| y1 > frame.cam_y - span && y0 < frame.cam_y + span;
        let mut cyl = vec![CylInstance::IDENTITY];
        cyl.extend(frame.cyl.iter().map(|c| c.inst));
        self.cyl_inst.write(&self.device, &self.queue, &cyl);
        let mut locals: Vec<LocalInstance> = Vec::new();
        let mut gather = |sets: &[Vec<LocalInstance>; PRIM_COUNT]| -> Vec<Range<u32>> {
            sets.iter()
                .map(|v| {
                    let s = locals.len() as u32;
                    locals.extend_from_slice(v);
                    s..locals.len() as u32
                })
                .collect()
        };
        let parts = gather(&frame.parts);
        let (queue, sheet) = (&self.queue, &self.sheet);
        let (actors, solid) = pack_actors(&frame.actors, |x, y, c| {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    origin: wgpu::Origin3d { x, y, z: 0 },
                    ..sheet.as_image_copy()
                },
                bytemuck::cast_slice(&c.px),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(c.w as u32 * 4),
                    rows_per_image: None,
                },
                wgpu::Extent3d {
                    width: c.w as u32,
                    height: c.h as u32,
                    depth_or_array_layers: 1,
                },
            );
        });
        let total = actors.len() as u32;
        self.actors.write(&self.device, &self.queue, &actors);
        self.local_inst.write(&self.device, &self.queue, &locals);
        self.sprites
            .write(&self.device, &self.queue, &frame.sprites);
        self.ribbons
            .write(&self.device, &self.queue, &frame.ribbons);
        self.ui_inst.write(&self.device, &self.queue, &ui.quads);

        let mut enc = self.device.create_command_encoder(&Default::default());
        let draw_stage = |pass: &mut wgpu::RenderPass,
                          cyl_pipe: &wgpu::RenderPipeline,
                          local_pipe: &wgpu::RenderPipeline| {
            if let Some(stage) = &self.stage {
                pass.set_pipeline(cyl_pipe);
                pass.set_vertex_buffer(0, stage.mesh.vb.slice(..));
                pass.set_vertex_buffer(1, self.cyl_inst.buf.slice(..));
                pass.set_index_buffer(stage.mesh.ib.slice(..), wgpu::IndexFormat::Uint32);
                for (range, y0, y1) in &stage.chunks {
                    if visible(*y0, *y1) {
                        pass.draw_indexed(range.clone(), 0, 0..1);
                    }
                }
                for (i, c) in frame.cyl.iter().enumerate() {
                    if let Some(range) = stage.dynamic.get(c.mesh) {
                        let i = i as u32 + 1;
                        pass.draw_indexed(range.clone(), 0, i..i + 1);
                    }
                }
            }
            pass.set_pipeline(local_pipe);
            pass.set_vertex_buffer(0, self.prim_mesh.vb.slice(..));
            pass.set_index_buffer(self.prim_mesh.ib.slice(..), wgpu::IndexFormat::Uint32);
            if let Some(stage) = &self.stage {
                pass.set_vertex_buffer(1, stage.props.slice(..));
                for (mesh, inst) in self.prim_ranges.iter().zip(&stage.prop_ranges) {
                    if !inst.is_empty() {
                        pass.draw_indexed(mesh.clone(), 0, inst.clone());
                    }
                }
            }
            pass.set_vertex_buffer(1, self.local_inst.buf.slice(..));
            for (mesh, inst) in self.prim_ranges.iter().zip(&parts) {
                if !inst.is_empty() {
                    pass.draw_indexed(mesh.clone(), 0, inst.clone());
                }
            }
        };

        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("shadow"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.shadow_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_bind_group(0, &self.shadow_bg, &[]);
            draw_stage(&mut pass, &self.pipes.shadow_cyl, &self.pipes.shadow_local);
            if solid > 0 {
                pass.set_pipeline(&self.pipes.actor_shadow);
                pass.set_bind_group(1, &self.sheet_bg, &[]);
                pass.set_vertex_buffer(0, self.actors.buf.slice(..));
                pass.draw(0..4, 0..solid);
            }
        }
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scene"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.targets.msaa,
                    depth_slice: None,
                    resolve_target: Some(&self.targets.hdr),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.004,
                            g: 0.005,
                            b: 0.010,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.targets.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_bind_group(0, &self.scene_bg, &[]);
            draw_stage(&mut pass, &self.pipes.cyl, &self.pipes.local);
            if solid > 0 {
                pass.set_pipeline(&self.pipes.actor);
                pass.set_bind_group(1, &self.sheet_bg, &[]);
                pass.set_vertex_buffer(0, self.actors.buf.slice(..));
                pass.draw(0..4, 0..solid);
            }
            // Sky last: only pixels nothing else covered pay for its clouds.
            pass.set_pipeline(&self.pipes.sky);
            pass.draw(0..3, 0..1);
            if !frame.ribbons.is_empty() {
                pass.set_pipeline(&self.pipes.ribbon);
                pass.set_vertex_buffer(0, self.ribbons.buf.slice(..));
                pass.draw(0..frame.ribbons.len() as u32, 0..1);
            }
            if total > solid {
                pass.set_pipeline(&self.pipes.actor_ghost);
                pass.set_bind_group(1, &self.sheet_bg, &[]);
                pass.set_vertex_buffer(0, self.actors.buf.slice(..));
                pass.draw(0..4, solid..total);
            }
            if !frame.sprites.is_empty() {
                pass.set_pipeline(&self.pipes.sprite);
                pass.set_vertex_buffer(0, self.sprites.buf.slice(..));
                pass.draw(0..4, 0..frame.sprites.len() as u32);
            }
        }

        let mut post = |label: &str,
                        view: &wgpu::TextureView,
                        load: wgpu::LoadOp<wgpu::Color>,
                        pipe: &wgpu::RenderPipeline,
                        bg: &wgpu::BindGroup| {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(label),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(pipe);
            pass.set_bind_group(0, bg, &[]);
            pass.draw(0..3, 0..1);
        };
        let clear = wgpu::LoadOp::Clear(wgpu::Color::BLACK);
        let t = &self.targets;
        for i in 0..BLOOM_LEVELS {
            let pipe = if i == 0 {
                &self.pipes.prefilter
            } else {
                &self.pipes.down
            };
            post("bloom down", &t.bloom[i], clear, pipe, &t.down_bg[i]);
        }
        for i in (0..BLOOM_LEVELS - 1).rev() {
            post(
                "bloom up",
                &t.bloom[i],
                wgpu::LoadOp::Load,
                &self.pipes.up,
                &t.up_bg[i],
            );
        }
        post(
            "composite",
            &view,
            clear,
            &self.pipes.composite,
            &t.composite_bg,
        );

        if !ui.quads.is_empty() {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ui"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipes.ui);
            pass.set_bind_group(0, &self.ui_bg, &[]);
            pass.set_vertex_buffer(0, self.ui_inst.buf.slice(..));
            pass.draw(0..4, 0..ui.quads.len() as u32);
        }

        let shot = surface_tex
            .as_ref()
            .and_then(|t| self.copy_out(&mut enc, &t.texture));
        self.queue.submit([enc.finish()]);
        if let Some(s) = shot {
            s.save_when_ready();
            self.copying = true;
        }
        if self.copying {
            // Moves the copy along without waiting for it.
            self.copying = !matches!(
                self.device.poll(wgpu::PollType::Poll),
                Ok(wgpu::PollStatus::QueueEmpty)
            );
        }
        if let Some(t) = surface_tex {
            if let Output::Window { window, .. } = &self.output {
                window.pre_present_notify();
            }
            self.queue.present(t);
        }
        true
    }

    /// Save the next frame shown in the window to `path`, at a modest size,
    /// without holding anything up.
    pub fn snapshot(&mut self, path: PathBuf) {
        self.wanted = Some(path);
    }

    /// Copy the finished frame somewhere the CPU can read it.
    fn copy_out(&mut self, enc: &mut wgpu::CommandEncoder, tex: &wgpu::Texture) -> Option<Shot> {
        let path = self.wanted.take()?;
        if !tex.usage().contains(wgpu::TextureUsages::COPY_SRC) {
            log::warn!("this system does not allow pictures of the window");
            return None;
        }
        let (w, h) = (tex.width(), tex.height());
        let stride = (w * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("snapshot"),
            size: (stride * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        enc.copy_texture_to_buffer(
            tex.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: None,
                },
            },
            tex.size(),
        );
        let format = tex.format().remove_srgb_suffix();
        Some(Shot {
            buf,
            size: (w, h),
            stride,
            swap: format == wgpu::TextureFormat::Bgra8Unorm,
            path,
        })
    }

    /// Read back the offscreen target as tightly packed RGBA8.
    pub fn read_pixels(&self) -> Result<Vec<u8>, String> {
        let Output::Offscreen(tex) = &self.output else {
            return Err("only offscreen renderers can be read back".into());
        };
        let (w, h) = self.size;
        let stride = (w * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: (stride * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = self.device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            tex.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: None,
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit([enc.finish()]);
        buf.map_async(wgpu::MapMode::Read, .., |_| {});
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| e.to_string())?;
        let data = buf.get_mapped_range(..).map_err(|e| e.to_string())?;
        Ok(data
            .chunks(stride as usize)
            .flat_map(|row| row[..(w * 4) as usize].iter().copied())
            .collect())
    }
}

/// A frame on its way from the GPU to a file.
struct Shot {
    buf: wgpu::Buffer,
    size: (u32, u32),
    stride: u32,
    /// Blue comes first.
    swap: bool,
    path: PathBuf,
}

impl Shot {
    fn save_when_ready(self) {
        let buf = self.buf.clone();
        buf.map_async(wgpu::MapMode::Read, .., move |ok| {
            // Shrinking and packing take far longer than a frame.
            if ok.is_ok() {
                std::thread::spawn(move || {
                    if let Err(e) = self.save() {
                        log::warn!("picture not saved: {e}");
                    }
                });
            }
        });
    }

    fn save(&self) -> Result<(), String> {
        let data = self.buf.get_mapped_range(..).map_err(|e| e.to_string())?;
        let (w, h) = self.size;
        // Average whole blocks, down to somewhere about 1280 across.
        let k = ((w as f32 / 1280.0).round() as u32).max(1);
        let (sw, sh) = (w / k, h / k);
        let mut out = Vec::with_capacity((sw * sh * 4) as usize);
        for y in 0..sh {
            for x in 0..sw {
                let mut sum = [0u32; 3];
                for j in 0..k {
                    for i in 0..k {
                        let at = ((y * k + j) * self.stride + (x * k + i) * 4) as usize;
                        for (c, s) in sum.iter_mut().enumerate() {
                            *s += data[at + c] as u32;
                        }
                    }
                }
                let mut px = sum.map(|s| (s / (k * k)) as u8);
                if self.swap {
                    px.swap(0, 2);
                }
                out.extend([px[0], px[1], px[2], 255]);
            }
        }
        save_png(&self.path, sw, sh, &out)
    }
}

/// Write RGBA8 pixels to a PNG file.
pub fn save_png(path: &std::path::Path, w: u32, h: u32, rgba: &[u8]) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()
        .and_then(|mut wr| wr.write_image_data(rgba))
        .map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_shaders_validate() {
        for (name, src) in shader_sources() {
            let module = naga::front::wgsl::parse_str(&src)
                .unwrap_or_else(|e| panic!("{name}: {}", e.emit_to_string(&src)));
            naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::default(),
            )
            .validate(&module)
            .unwrap_or_else(|e| panic!("{name}: {}", e.emit_to_string(&src)));
        }
    }

    #[test]
    fn uniform_structs_match_wgsl_layout() {
        for (name, rust, wgsl) in [
            ("world", size_of::<Globals>(), "Globals"),
            ("post", size_of::<PostRaw>(), "Post"),
            ("ui", size_of::<ScreenRaw>(), "Screen"),
        ] {
            let (_, src) = shader_sources().into_iter().find(|s| s.0 == name).unwrap();
            let module = naga::front::wgsl::parse_str(&src).unwrap();
            let size = module
                .types
                .iter()
                .find(|(_, t)| t.name.as_deref() == Some(wgsl))
                .map(|(_, t)| match &t.inner {
                    naga::TypeInner::Struct { span, .. } => *span as usize,
                    _ => 0,
                });
            assert_eq!(size, Some(rust), "{wgsl} layout drifted");
        }
    }
}
