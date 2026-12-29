# orbiterm-gpu

3D for Orbiterm on wgpu 30: a three.js-r186-like scene kit, and its pictures inside GPUI windows (no CPU copy).
Status of each part is in the last section. Signatures here are the contract; bodies are filled in step by step.

## How a scene uses it

```rust
use orbiterm_gpu::{Gpu, Screen, picture, Vec3, camera::Camera, scene::*};

struct MapView {
    gpu: std::sync::Arc<Gpu>,      // dropping the last Arc gives all GPU memory back
    screen: Screen,
    renderer: Renderer,
    composer: Composer,            // scene -> HDR -> bloom -> tone mapping + sRGB -> frame
    scene: Scene,
    camera: Camera,
    clock: Option<orbiterm_gpu::clock::FrameClock>,
}

impl MapView {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> anyhow::Result<Self> {
        let gpu = Gpu::get()?;                                  // Err when not even the processor can draw: show it
        let screen = Screen::new(&gpu, 1200, 800)?;             // device pixels
        screen.notify_view(cx);                                 // new frame => this view re-renders
        let mut renderer = Renderer::new(&gpu)?;
        let settings = Settings { tone_mapping: ToneMapping::Neutral, exposure: 1.05, ..Default::default() };
        let composer = Composer::new(&renderer, settings, Some(Bloom { strength: 0.62, radius: 0.45, threshold: 0.6 }));
        let mut scene = Scene::new();
        scene.add(Node::light(Light::ambient(Color::hex(0xffffff), 0.75)));
        let knot = Material::standard(Color::hex(0xff8800), 0.35, 0.9);
        scene.add(Node::mesh(torus(1.0, 0.3, 32, 96), knot));
        let mut camera = Camera::perspective(50.0, 1.5, 0.1, 100.0);
        camera.look_at(Vec3::new(0.0, 0.0, 4.0), Vec3::ZERO, Vec3::Y);
        Ok(Self { gpu, screen, renderer, composer, scene, camera, clock: None })
    }

    fn draw(&mut self, time: f32) {
        let Some(frame) = self.screen.begin() else { return };  // None: the 3 frames are busy, skip this tick
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        self.composer.render(&mut self.renderer, &mut enc, &mut self.scene, &self.camera,
                             &frame.view, (frame.width, frame.height));
        self.screen.finish(frame, enc);                         // submit; when the GPU is done it is the newest frame
    }
}

impl Render for MapView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(picture(&self.screen).size_full())   // .opaque() when nothing shows through
            .child(div().absolute().top_2().left_2().child("text over the 3D"))
    }
}
```

- Resize: `screen.resize(w, h)` when the element's size changes (device pixels), and `camera.set_aspect(..)`.
- Frames: `clock::FrameClock::start(window, cx, 60.0, |v| v.animating, |v, _w, dt, _cx| v.draw(dt))`. It ticks in the
  window's own frames (every one, every second one, ...), and not at all while `active` is false or the window is hidden/covered/minimized.
- Hidden for long: `screen.release()` and `composer.release()` give the memory back; the last picture is painted until the next one is there.
- Pictures: `screen.read()` gives the newest frame's pixels (RGBA8) for looking at it.
- Resources (`Geometry`, `Material`, `Texture`, `Environment`) are handles; they upload on first draw. Change a material's numbers through
  `material.write()`; call `material.touch()` after swapping a map or the shader.
- Custom WGSL: `Material::custom(CustomShader { wgsl, attributes, topology })`, uniforms as bytes via `set_uniforms(&pod)`.
- Colours are linear inside: use `Color::hex(0xrrggbb)` for what three's `new Color(0x...)` means.
- A lost device: `gpu.is_lost()` is true; drop everything and build again from `Gpu::get()`.

## Custom WGSL materials (the contract)

The kit prepends `src/scene/prelude.wgsl` (read it; it is the source of truth) to your source. You get:
- Group 0 `G: Globals`: `view`, `proj`, `view_proj`, `inv_view` (mat4x4), `camera_pos` (vec4, xyz), `viewport` (vec2, device px of the target),
  `time` (f32 s), `exposure`, `fog_color` (a=1 when on), `fog_range` (x near, y far), `tone`, `srgb_out`, `ortho`.
- Group 2 `O: Object` (dynamic offset): `model` mat4x4, `normal_mat` mat4x4 (upper 3x3), `color` vec4, `inst_base`, `joint_base`, `skinned`; and the
  storage array `M: array<mat4x4<f32>>` holding the joint matrices (`skin_matrix(idx: vec4<u32>, w: vec4<f32>)`) and the instance matrices
  (`instance_matrix(i)`, use `@builtin(instance_index)`). Positions are NOT pre-skinned; morph targets ARE already applied to `position`/`normal`.
- Group 1 is yours: binding 0 `var<uniform> U: <your struct>` (the bytes of `Material::set_uniforms`, WGSL layout rules: align vec3/vec4 to 16, pad
  explicitly; size a multiple of 16), then for texture i (0..8): binding `1+2i` `texture_2d<f32>`, `2+2i` `sampler`. Skip the block entirely
  with no uniforms: binding 0 is then still declared by you only if you use it.
- Entry points `vs_main`, `fs_main`. Vertex inputs are `@location(i)` for attribute i of `CustomShader.attributes` (f32 data, 1-4 components).
- Final colour: `finish_color(rgb)` applies three's tone mapping and sRGB when the target is the frame (and is the identity in a composer's HDR
  target). three's `<tonemapping_fragment>` + `<colorspace_fragment>` = call it. Bloom/output of a `Composer` covers every material alike.
- `Topology::Points`: the kit draws 6 vertices per point, attributes step per point (instance). `point_corner(vertex_index)` is -1..1 (y up),
  `point_coord(corner)` = gl_PointCoord, `point_clip(clip, corner, size_px)` expands in device pixels (multiply by your pixel ratio yourself).
  View-space depth is yours to compute from `G.view * O.model * pos`. `Geometry::set_draw_range(Some((0, n)))` counts points.
- Blending: `Blending::Custom(src_rgb, dst_rgb, src_a, dst_a)` with `depth_write=false`; `transparent` is just sorting (see below).
- `fwidth`, `dpdx`, `discard` work as in WGSL. Sprite materials support `rotation`, `center`, `alpha_test`, `size_attenuation`.

Sorting is three's: opaque front to back, transparent back to front, by `render_order` first.

## Notes beyond the API above

- Skinned meshes ignore the node's own matrix: joint matrix = joint world x inverse bind x bind matrix, in world space. Morph targets are glTF deltas, applied on the CPU per node.
- `Settings.pixel_ratio`, `Composer.time`, `render_to_view(enc, scene, camera, view, size, format, settings, time)`.
- RenderTarget textures have the top row at t=0; canvas textures use `flip_y`.
- Custom materials: group 1 binding 0 is the uniform block (at least 256 bytes), textures at `1+2i` / `2+2i` (up to 8), the environment at 22 and its sampler at 21 (black when none), read with `env_light(t_env, s_env, dir, roughness)` (`scene/env.wgsl`). `Rgba32F` textures are unfilterable: read them with `textureLoad`.
- Environment from a scene: `Renderer::environment_from_scene`, three's PMREM (`scene/pmrem.wgsl`).
- Not done, and main's map and attack scene use none of them: transmission, sheen, iridescence, shadows, array textures (they use Physical only for clearcoat).
- `FrameClock` sleeps while the window is hidden or the animation is inactive.

## Nothing blocks the UI thread

On DX12 compiling a shader takes seconds, so the kit never does it on the calling thread (except where noted):
- `Gpu::get_async().await` makes the device on another thread (use it, not `Gpu::get()`, from the UI thread). `orbiterm_gpu::background(|| ..).await` runs any closure on another thread: make the `Renderer` and call `environment_from_scene` there (`Renderer`, `Composer`, `Scene` and `Environment` are `Send`).
- Scene pipelines and the post pipelines compile on their own threads. `renderer.render(..)` and `composer.render(..)` return `false` while the picture is not whole (draws are left out, a new material/state combination only costs a few frames of that draw). Then call `screen.cancel(frame)` instead of `finish` and show the placeholder; keep drawing on each tick (or on `gpu.on_compiled(|| ..)`) until it returns `true`. `renderer.is_ready()`, `gpu.pending_compiles()` and `renderer.pipeline_count()` tell where it stands.
- `renderer.set_blocking(true)` compiles on the calling thread (tools, one-shot pictures). `environment_from_scene` always does.
- Debug builds: `ORBITERM_GPU_SLOW_COMPILE_MS=2000` delays every background job, to see that the window keeps answering.
- Textures drop their CPU pixels right after the upload (`TextureOptions.keep_cpu` keeps them). Dropped GPU resources are freed when wgpu is polled: `gpu.cleanup_soon()` (also done for you when a `Screen` is dropped) does that. Metal memory falls back at once (20 textures of 2048x2048 + scene: 518 MB -> 10 MB). macOS keeps freed big CPU blocks in malloc's cache and counts them in the footprint (a plain Rust program shows the same), so load and upload textures one at a time.
- `geometry.release_cpu()` (after the first whole render) drops the CPU vertex data and indices; the bounding sphere stays, `triangles()` finds nothing afterwards. With morph targets the base position/normal and the targets stay.
- wgpu 30 has no pipeline cache on DX12 (Vulkan only), so compiles repeat at every start.

## Status

- Mac: zero-copy IOSurface path, seen in a hidden window via `render_to_image`. `ORBITERM_GPU_COPY=1` (CPU copy, logged once) gives the same picture.
- Compared with three.js r186 in headless Chrome (same scene, 1600x1000): materials mean diff 0.29/255, bloom alone 0.97, tone map alone 0.33, all together 1.05; instanced boxes, points, lines, sprites and sorted transparent planes 0.03.
- Memory (Mac): 200 create/draw/drop cycles of an 800x500 Screen: process 80 -> 80 MB, Metal 9.3 -> 9.3 MB. 120 resizes (including 0, which is kept as 1x1) the same. When the last user of the Gpu goes the device is freed.
- One Screen in two windows and two Screens in one window paint right. `WGPU_BACKEND` (as wgpu reads it) limits the backends; with none usable `Gpu::get()` returns an error.
- Without a graphics card (`gpu.software`: WARP on Windows) the processor draws, and its frames are copied: draw fewer of them.
- Windows: shared D3D12 NT-handle texture painted by the patched D3D11 renderer, and a CPU image fallback. Only compiled, never run. The adapter is the one GPUI's D3D11 device uses (`gpui::RENDERER_ADAPTER_LUID`, else DXGI adapter 0 like GPUI). Four frames are kept (one more than on Mac) and a frame is only shown after the GPU finished it, so no fence is needed. A picture GPUI cannot open is skipped with one warning; on GPUI's device loss its opened pictures are dropped. wgpu compiles with FXC (no DXC dll shipped); all 17 shaders of the four crates pass naga's WGSL to HLSL output with no gradient sampling in loops (`examples/hlsl_check.rs`). FXC itself was not run.
- Throwaway example: `cargo build -p orbiterm-gpu --example lit`, then `target/debug/examples/lit out.png` (`ORBITERM_PART=mat|bloom|tone|all`, `ORBITERM_SCENE=parts`, `ORBITERM_NOTEXT=1`).
