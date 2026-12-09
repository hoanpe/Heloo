//! Windowed game: wgpu renderer + winit event loop.
//!
//! Rendering pipeline per frame:
//!   1. stream chunks around the player (generation + meshing in parallel
//!      with rayon, a few per frame so the frame never stalls),
//!   2. update the player (AABB physics),
//!   3. draw every chunk mesh whose AABB passes frustum culling.

use crate::block::{Block, HOTBAR};
use crate::chunk::{Chunk, SX, SY, SZ};
use crate::mesher::{mesh_chunk, Vertex};
use crate::player::Player;
use crate::texture;
use crate::world::World;
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3, Vec4};
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;
use wgpu::util::DeviceExt;
use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CursorGrabMode, Window, WindowId};

const RENDER_RADIUS: i32 = 6;
const CHUNKS_PER_FRAME: usize = 4;
const WORLD_SEED: u64 = 1337;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct CameraUniform {
    view_proj: [[f32; 4]; 4],
    cam_pos: [f32; 3],
    _pad: f32,
}

const SHADER: &str = r#"
struct Camera {
    view_proj: mat4x4<f32>,
    cam_pos: vec3<f32>,
};
@group(0) @binding(0) var<uniform> camera: Camera;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var atlas_sampler: sampler;

struct VsIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) tile: vec2<f32>,
    @location(4) shade: f32,
};
struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) tile: vec2<f32>,
    @location(2) shade: f32,
    @location(3) dist: f32,
};

@vertex
fn vs_main(in: VsIn) -> VsOut {
    var out: VsOut;
    out.clip = camera.view_proj * vec4<f32>(in.pos, 1.0);
    out.uv = in.uv;
    out.tile = in.tile;
    out.shade = in.shade;
    out.dist = distance(camera.cam_pos, in.pos);
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    // uv is in tile units; fract() makes greedy-merged quads repeat the
    // tile, and the 1.0- flip keeps tiles upright (v=0 is the image top).
    let f = vec2<f32>(fract(in.uv.x), 1.0 - fract(in.uv.y));
    let tuv = in.tile + f * 0.25;
    let tex = textureSample(atlas, atlas_sampler, tuv);
    if (tex.a < 0.05) { discard; }
    var col = tex.rgb * in.shade;
    let fog = smoothstep(90.0, 170.0, in.dist);
    col = mix(col, vec3<f32>(0.62, 0.76, 0.92), fog);
    return vec4<f32>(col, tex.a);
}
"#;

struct GpuChunk {
    vbuf: wgpu::Buffer,
    ibuf: wgpu::Buffer,
    index_count: u32,
}

struct State {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    pipeline: wgpu::RenderPipeline,
    bind_group: wgpu::BindGroup,
    camera_buffer: wgpu::Buffer,
    depth_view: wgpu::TextureView,
    world: World,
    gpu_chunks: HashMap<(i32, i32), GpuChunk>,
    player: Player,
    keys: HashSet<KeyCode>,
    selected: usize,
    grabbed: bool,
    last_frame: Instant,
}

impl State {
    async fn new(window: Arc<Window>) -> State {
        let size = window.inner_size();
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            ..Default::default()
        });
        let surface = instance.create_surface(window).expect("create surface");
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
            })
            .await
            .expect("no GPU adapter found");
        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("voxelcraft device"),
                    required_features: wgpu::Features::empty(),
                    required_limits: wgpu::Limits::downlevel_defaults(),
                },
                None,
            )
            .await
            .expect("request device");

        let config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .expect("surface config");
        surface.configure(&device, &config);

        // --- procedural texture atlas -----------------------------------
        let (atlas_px, aw, ah) = texture::generate_atlas();
        let atlas_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("atlas"),
            size: wgpu::Extent3d {
                width: aw,
                height: ah,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::ImageCopyTexture {
                texture: &atlas_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &atlas_px,
            wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(4 * aw),
                rows_per_image: Some(ah),
            },
            wgpu::Extent3d {
                width: aw,
                height: ah,
                depth_or_array_layers: 1,
            },
        );
        let atlas_view = atlas_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("atlas sampler"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });

        // --- camera uniform + bind group --------------------------------
        let camera_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("camera"),
            size: std::mem::size_of::<CameraUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bind group layout"),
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
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("bind group"),
            layout: &bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: camera_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&atlas_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });

        // --- pipeline -----------------------------------------------------
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("voxel shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("pipeline layout"),
            bind_group_layouts: &[&bgl],
            push_constant_ranges: &[],
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("voxel pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs_main",
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Float32x2, 4 => Float32
                    ],
                }],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_main",
                targets: &[Some(wgpu::ColorTargetState {
                    format: config.format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: Some(wgpu::Face::Back),
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
        });

        let depth_view = create_depth(&device, &config);

        let spawn_h = crate::chunk::terrain_height(8, 8, WORLD_SEED);
        let player = Player::new(Vec3::new(8.5, (spawn_h + 2) as f32, 8.5));

        State {
            surface,
            device,
            queue,
            config,
            pipeline,
            bind_group,
            camera_buffer,
            depth_view,
            world: World::new(WORLD_SEED),
            gpu_chunks: HashMap::new(),
            player,
            keys: HashSet::new(),
            selected: 0,
            grabbed: false,
            last_frame: Instant::now(),
        }
    }

    fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
        self.depth_view = create_depth(&self.device, &self.config);
    }

    /// Generate + mesh the nearest missing chunks (parallel with rayon).
    fn stream_chunks(&mut self) {
        let pcx = (self.player.pos.x.floor() as i32).div_euclid(SX as i32);
        let pcz = (self.player.pos.z.floor() as i32).div_euclid(SZ as i32);

        // Unload far chunks.
        let unload = RENDER_RADIUS + 3;
        self.world
            .chunks
            .retain(|&(cx, cz), _| (cx - pcx).abs() <= unload && (cz - pcz).abs() <= unload);
        self.gpu_chunks
            .retain(|&(cx, cz), _| (cx - pcx).abs() <= unload && (cz - pcz).abs() <= unload);

        let mut missing: Vec<(i32, i32)> = Vec::new();
        for cz in pcz - RENDER_RADIUS..=pcz + RENDER_RADIUS {
            for cx in pcx - RENDER_RADIUS..=pcx + RENDER_RADIUS {
                if !self.world.chunks.contains_key(&(cx, cz)) {
                    missing.push((cx, cz));
                }
            }
        }
        missing.sort_by_key(|&(cx, cz)| (cx - pcx) * (cx - pcx) + (cz - pcz) * (cz - pcz));
        missing.truncate(CHUNKS_PER_FRAME);
        if missing.is_empty() {
            return;
        }
        let seed = self.world.seed;
        let generated: Vec<Chunk> = missing
            .par_iter()
            .map(|&(cx, cz)| Chunk::generate(cx, cz, seed))
            .collect();
        for c in generated {
            self.world.chunks.insert((c.cx, c.cz), c);
        }
        // Mesh the new chunks and any already-loaded neighbours (their
        // border faces may have been exposed by the new chunk).
        let mut to_mesh: Vec<(i32, i32)> = Vec::new();
        for &(cx, cz) in &missing {
            for (nx, nz) in [(cx, cz), (cx + 1, cz), (cx - 1, cz), (cx, cz + 1), (cx, cz - 1)] {
                if self.world.chunks.contains_key(&(nx, nz)) && !to_mesh.contains(&(nx, nz)) {
                    to_mesh.push((nx, nz));
                }
            }
        }
        let meshes: Vec<((i32, i32), crate::mesher::MeshData)> = to_mesh
            .par_iter()
            .map(|&c| (c, mesh_chunk(&self.world, c.0, c.1)))
            .collect();
        for (c, mesh) in meshes {
            self.upload_chunk(c, &mesh);
        }
    }

    fn upload_chunk(&mut self, c: (i32, i32), mesh: &crate::mesher::MeshData) {
        if mesh.indices.is_empty() {
            self.gpu_chunks.remove(&c);
            return;
        }
        let vbuf = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("chunk vertices"),
            contents: bytemuck::cast_slice(&mesh.vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let ibuf = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("chunk indices"),
            contents: bytemuck::cast_slice(&mesh.indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        self.gpu_chunks.insert(
            c,
            GpuChunk {
                vbuf,
                ibuf,
                index_count: mesh.indices.len() as u32,
            },
        );
    }

    fn remesh_around(&mut self, wx: i32, wz: i32) {
        let cx = wx.div_euclid(SX as i32);
        let cz = wz.div_euclid(SZ as i32);
        let lx = wx.rem_euclid(SX as i32);
        let lz = wz.rem_euclid(SZ as i32);
        let mut targets = vec![(cx, cz)];
        if lx == 0 {
            targets.push((cx - 1, cz));
        }
        if lx == SX as i32 - 1 {
            targets.push((cx + 1, cz));
        }
        if lz == 0 {
            targets.push((cx, cz - 1));
        }
        if lz == SZ as i32 - 1 {
            targets.push((cx, cz + 1));
        }
        for t in targets {
            if self.world.chunks.contains_key(&t) {
                let mesh = mesh_chunk(&self.world, t.0, t.1);
                self.upload_chunk(t, &mesh);
            }
        }
    }

    fn break_block(&mut self) {
        if let Some((hit, _)) = self
            .world
            .raycast(self.player.eye_pos(), self.player.look_dir(), 6.0)
        {
            self.world.set_block(hit.x, hit.y, hit.z, Block::Air);
            self.remesh_around(hit.x, hit.z);
        }
    }

    fn place_block(&mut self) {
        if let Some((hit, normal)) = self
            .world
            .raycast(self.player.eye_pos(), self.player.look_dir(), 6.0)
        {
            let target = hit + normal;
            // Don't place a block inside the player's own body.
            let (pmin, pmax) = self.player.aabb();
            let bmin = Vec3::new(target.x as f32, target.y as f32, target.z as f32);
            let bmax = bmin + Vec3::ONE;
            let overlaps = pmax.x > bmin.x && pmin.x < bmax.x && pmax.y > bmin.y
                && pmin.y < bmax.y && pmax.z > bmin.z && pmin.z < bmax.z;
            if !overlaps && self.world.get_block(target.x, target.y, target.z) == Block::Air {
                self.world
                    .set_block(target.x, target.y, target.z, HOTBAR[self.selected]);
                self.remesh_around(target.x, target.z);
            }
        }
    }

    fn update(&mut self, dt: f32) {
        self.stream_chunks();
        let (sy, cy) = self.player.yaw.sin_cos();
        let forward = Vec3::new(-sy, 0.0, -cy);
        let right = Vec3::new(-forward.z, 0.0, forward.x);
        let mut wish = Vec3::ZERO;
        if self.keys.contains(&KeyCode::KeyW) {
            wish += forward;
        }
        if self.keys.contains(&KeyCode::KeyS) {
            wish -= forward;
        }
        if self.keys.contains(&KeyCode::KeyD) {
            wish += right;
        }
        if self.keys.contains(&KeyCode::KeyA) {
            wish -= right;
        }
        if wish.length_squared() > 1.0 {
            wish = wish.normalize();
        }
        let jump = self.keys.contains(&KeyCode::Space);
        self.player.step(&self.world, wish, jump, dt);
    }

    fn render(&mut self) {
        let aspect = self.config.width as f32 / self.config.height.max(1) as f32;
        let view = Mat4::look_to_rh(self.player.eye_pos(), self.player.look_dir(), Vec3::Y);
        let proj = Mat4::perspective_rh(75f32.to_radians(), aspect, 0.1, 500.0);
        let vp = proj * view;
        self.queue.write_buffer(
            &self.camera_buffer,
            0,
            bytemuck::cast_slice(&[CameraUniform {
                view_proj: vp.to_cols_array_2d(),
                cam_pos: self.player.eye_pos().to_array(),
                _pad: 0.0,
            }]),
        );
        let planes = frustum_planes(&vp);

        let frame = match self.surface.get_current_texture() {
            Ok(f) => f,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                self.surface.configure(&self.device, &self.config);
                return;
            }
            Err(_) => return,
        };
        let view_tex = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("frame"),
            });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("main pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view_tex,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.62,
                            g: 0.76,
                            b: 0.92,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind_group, &[]);
            for (&(cx, cz), gpu) in &self.gpu_chunks {
                let min = Vec3::new((cx * SX as i32) as f32, 0.0, (cz * SZ as i32) as f32);
                let max = min + Vec3::new(SX as f32, SY as f32, SZ as f32);
                if !aabb_visible(&planes, min, max) {
                    continue; // frustum culling
                }
                pass.set_vertex_buffer(0, gpu.vbuf.slice(..));
                pass.set_index_buffer(gpu.ibuf.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..gpu.index_count, 0, 0..1);
            }
        }
        self.queue.submit(Some(encoder.finish()));
        frame.present();
    }
}

fn create_depth(device: &wgpu::Device, config: &wgpu::SurfaceConfiguration) -> wgpu::TextureView {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("depth"),
        size: wgpu::Extent3d {
            width: config.width.max(1),
            height: config.height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    tex.create_view(&wgpu::TextureViewDescriptor::default())
}

/// Extract the 6 frustum planes from a view-projection matrix
/// (Gribb–Hartmann), normalised.
fn frustum_planes(m: &Mat4) -> [Vec4; 6] {
    let c = [m.x_axis, m.y_axis, m.z_axis, m.w_axis];
    let row = |i: usize| Vec4::new(c[0][i], c[1][i], c[2][i], c[3][i]);
    let (r0, r1, r2, r3) = (row(0), row(1), row(2), row(3));
    let planes = [
        r3 + r0, // left
        r3 - r0, // right
        r3 + r1, // bottom
        r3 - r1, // top
        r2,      // near (depth range 0..1)
        r3 - r2, // far
    ];
    planes.map(|p| {
        let len = Vec3::new(p.x, p.y, p.z).length();
        if len > 0.0 {
            p / len
        } else {
            p
        }
    })
}

/// Positive-vertex AABB vs frustum test.
fn aabb_visible(planes: &[Vec4; 6], min: Vec3, max: Vec3) -> bool {
    for p in planes {
        let px = if p.x > 0.0 { max.x } else { min.x };
        let py = if p.y > 0.0 { max.y } else { min.y };
        let pz = if p.z > 0.0 { max.z } else { min.z };
        if p.x * px + p.y * py + p.z * pz + p.w < 0.0 {
            return false;
        }
    }
    true
}

// ---------------------------------------------------------------------------
// winit application shell
// ---------------------------------------------------------------------------

struct App {
    window: Option<Arc<Window>>,
    state: Option<State>,
}

pub fn run() {
    let event_loop = EventLoop::new().expect("event loop");
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = App {
        window: None,
        state: None,
    };
    let _ = event_loop.run_app(&mut app);
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("VoxelCraft RS")
            .with_inner_size(winit::dpi::LogicalSize::new(1280.0, 720.0));
        let window = Arc::new(event_loop.create_window(attrs).expect("create window"));
        self.state = Some(pollster::block_on(State::new(window.clone())));
        self.window = Some(window);
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _id: WindowId,
        event: WindowEvent,
    ) {
        let (window, state) = match (self.window.as_ref(), self.state.as_mut()) {
            (Some(w), Some(s)) => (w, s),
            _ => return,
        };
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => state.resize(size.width, size.height),
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    match event.state {
                        ElementState::Pressed => {
                            state.keys.insert(code);
                            match code {
                                KeyCode::Digit1 => state.selected = 0,
                                KeyCode::Digit2 => state.selected = 1,
                                KeyCode::Digit3 => state.selected = 2,
                                KeyCode::Digit4 => state.selected = 3,
                                KeyCode::Digit5 => state.selected = 4,
                                KeyCode::Digit6 => state.selected = 5,
                                KeyCode::Digit7 => state.selected = 6,
                                KeyCode::Digit8 => state.selected = 7,
                                KeyCode::Digit9 => state.selected = 8,
                                KeyCode::Digit0 => state.selected = 9,
                                KeyCode::Escape => {
                                    let _ = window.set_cursor_grab(CursorGrabMode::None);
                                    window.set_cursor_visible(true);
                                    state.grabbed = false;
                                }
                                _ => {}
                            }
                        }
                        ElementState::Released => {
                            state.keys.remove(&code);
                        }
                    }
                }
            }
            WindowEvent::MouseInput { state: btn_state, button, .. } => {
                if btn_state == ElementState::Pressed {
                    if !state.grabbed {
                        if window
                            .set_cursor_grab(CursorGrabMode::Confined)
                            .or_else(|_| window.set_cursor_grab(CursorGrabMode::Locked))
                            .is_ok()
                        {
                            window.set_cursor_visible(false);
                            state.grabbed = true;
                        }
                    } else {
                        match button {
                            MouseButton::Left => state.break_block(),
                            MouseButton::Right => state.place_block(),
                            _ => {}
                        }
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                let now = Instant::now();
                let dt = (now - state.last_frame).as_secs_f32().min(0.05);
                state.last_frame = now;
                state.update(dt);
                state.render();
            }
            _ => {}
        }
    }

    fn device_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        _device_id: winit::event::DeviceId,
        event: DeviceEvent,
    ) {
        if let (Some(state), DeviceEvent::MouseMotion { delta }) = (self.state.as_mut(), event) {
            if state.grabbed {
                state.player.yaw -= delta.0 as f32 * 0.0025;
                state.player.pitch = (state.player.pitch - delta.1 as f32 * 0.0025)
                    .clamp(-1.55, 1.55);
            }
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }
}
