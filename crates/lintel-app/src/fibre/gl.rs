//! Row C: OpenGL ES 3.0 / Desktop GL 3.3 renderer (blueprint 2.2).
//! Reads `GL_VERSION`, picks shader header, saves/restores GL state, steps
//! quality down on slow frames, and cleans up in `destroy()`.

use std::collections::HashMap;
use std::time::Instant;

use glow::HasContext;

use super::gl_state::GlState;
use super::shader::{self, BUNDLES, QUALITY_STEPS, SEGMENTS};
use super::state::Light;
use super::uniforms::Uniforms;

const SLOW_FRAME_MS: f32 = 12.0;
const SLOW_FRAME_LIMIT: u32 = 30;
/// The prototype's resting twist and calm-zone margin.
const ROT: f32 = 0.4;
const CALM_FADE: f32 = 110.0;
const STRIP_VERTS: i32 = ((SEGMENTS + 1) * 2) as i32;

struct UniformLocs(HashMap<&'static str, glow::UniformLocation>);

const UNIFORMS: [&str; 25] = [
    "res", "S", "E", "ph", "cut", "lit", "hot", "wave", "bad", "spread", "rot", "dpr",
    "pull", "strands", "calm", "fade", "rev", "gain", "flip",
    "free", "leave", "tau", "slack", "stage", "tag",
];

impl UniformLocs {
    unsafe fn load(gl: &glow::Context, p: glow::Program) -> Self {
        let find = |name| Some((name, unsafe { gl.get_uniform_location(p, name) }?));
        Self(UNIFORMS.into_iter().filter_map(find).collect())
    }

    /// `Uniforms` holds logical pixels; the shader works in physical ones.
    unsafe fn upload(&self, gl: &glow::Context, u: &Uniforms, size: [f32; 2], strands: i32, d: f32) {
        let at = |name| self.0.get(name);
        // The geometry is always the approved right-to-left one; English
        // mirrors it, so both languages get the same picture.
        let mirror = |[x, y]: [f32; 2]| [if u.ltr { size[0] - x * d } else { x * d }, y * d];
        let source = mirror(u.source);
        let pull = mirror([u.pull[0], u.pull[1]]);
        let ends = u.ends.map(mirror);
        let calm = u.calm.map(|v| v * d);
        let gain = (QUALITY_STEPS[0] as f32 / strands as f32).sqrt();
        unsafe {
            gl.uniform_2_f32(at("res"), size[0], size[1]);
            gl.uniform_2_f32(at("S"), source[0], source[1]);
            gl.uniform_2_f32(at("stage"), u.stage[0] * d, u.stage[1] * d);
            gl.uniform_2_f32_slice(at("E"), ends.as_flattened());
            gl.uniform_3_f32(at("pull"), pull[0], pull[1], u.pull[2]);
            gl.uniform_4_f32_slice(at("tag"), u.tags.map(|t| t.map(|v| v * d)).as_flattened());
            gl.uniform_4_f32(at("calm"), calm[0], calm[1], calm[2], calm[3]);
            for (name, value) in [
                ("spread", u.spread * d), ("rot", ROT), ("dpr", d), ("fade", CALM_FADE * d),
                ("rev", u.rev), ("gain", gain), ("tau", u.tau), ("slack", u.slack),
                ("flip", if u.ltr { -1.0 } else { 1.0 }),
            ] {
                gl.uniform_1_f32(at(name), value);
            }
            for (name, values) in [
                ("ph", &u.phase), ("cut", &u.cut), ("lit", &u.lit),
                ("hot", &u.hot), ("wave", &u.wave), ("bad", &u.bad), ("free", &u.free), ("leave", &u.leave),
            ] {
                gl.uniform_1_f32_slice(at(name), values);
            }
            gl.uniform_1_i32(at("strands"), strands);
        }
    }
}

pub struct Renderer {
    gl: glow::Context,
    program: glow::Program,
    vao: glow::VertexArray,
    locs: UniformLocs,
    quality_idx: usize,
    slow_streak: u32,
}

impl Renderer {
    /// `None` leaves the window without fibres; the app keeps working.
    pub fn new(api: &slint::GraphicsAPI<'_>) -> Option<Self> {
        let slint::GraphicsAPI::NativeOpenGL { get_proc_address } = api else {
            return None;
        };
        let gl = unsafe { glow::Context::from_loader_function_cstr(|s| get_proc_address(s)) };
        let header = pick_header(&gl)?;
        unsafe { Self::build(gl, header) }
    }

    unsafe fn build(gl: glow::Context, header: &str) -> Option<Self> {
        let program = unsafe { compile_program(&gl, header)? };
        let vao = unsafe { gl.create_vertex_array().ok()? };
        let locs = unsafe { UniformLocs::load(&gl, program) };
        Some(Self { gl, program, vao, locs, quality_idx: 0, slow_streak: 0 })
    }

    pub fn draw(&mut self, light: &Light, phys_w: i32, phys_h: i32, scale: f32) {
        if phys_w <= 0 || phys_h <= 0 {
            return;
        }
        let started = Instant::now();
        let strands = QUALITY_STEPS[self.quality_idx];
        let size = [phys_w as f32, phys_h as f32];

        unsafe {
            let state = GlState::save(&self.gl);
            self.gl.viewport(0, 0, phys_w, phys_h);
            self.gl.disable(glow::DEPTH_TEST);
            self.gl.disable(glow::CULL_FACE);
            self.gl.disable(glow::SCISSOR_TEST);
            self.gl.enable(glow::BLEND);
            self.gl.blend_equation_separate(glow::FUNC_ADD, glow::FUNC_ADD);
            self.gl.blend_func_separate(
                // Additive light; the window's own alpha stays as it is.
                glow::ONE,
                glow::ONE,
                glow::ZERO,
                glow::ONE,
            );
            self.gl.use_program(Some(self.program));
            self.gl.bind_vertex_array(Some(self.vao));
            self.locs.upload(&self.gl, light.uniforms(), size, strands, scale);
            self.gl.draw_arrays_instanced(
                glow::TRIANGLE_STRIP,
                0,
                STRIP_VERTS,
                BUNDLES as i32 * strands,
            );
            state.restore(&self.gl);
        }

        if started.elapsed().as_secs_f32() * 1000.0 > SLOW_FRAME_MS {
            self.slow_streak += 1;
            if self.slow_streak >= SLOW_FRAME_LIMIT && self.quality_idx + 1 < QUALITY_STEPS.len() {
                self.quality_idx += 1;
                self.slow_streak = 0;
            }
        } else {
            self.slow_streak = 0;
        }
    }

    /// Explicitly frees GL objects during `RenderingTeardown` while context is current.
    pub fn destroy(self) {
        unsafe {
            self.gl.delete_vertex_array(self.vao);
            self.gl.delete_program(self.program);
        }
    }
}

fn pick_header(gl: &glow::Context) -> Option<&'static str> {
    let v = gl.version();
    if v.is_embedded {
        (v.major >= 3).then_some(shader::HEADER_ES)
    } else {
        (v.major > 3 || (v.major == 3 && v.minor >= 3)).then_some(shader::HEADER_CORE)
    }
}

unsafe fn compile_program(gl: &glow::Context, header: &str) -> Option<glow::Program> {
    let vs = unsafe { compile_shader(gl, glow::VERTEX_SHADER, header, shader::VERTEX_SRC)? };
    let fs = match unsafe { compile_shader(gl, glow::FRAGMENT_SHADER, header, shader::FRAGMENT_SRC) }
    {
        Some(fs) => fs,
        None => {
            unsafe { gl.delete_shader(vs) };
            return None;
        }
    };
    let program = unsafe { gl.create_program().ok() }?;
    unsafe {
        gl.attach_shader(program, vs);
        gl.attach_shader(program, fs);
        gl.link_program(program);
        gl.detach_shader(program, vs);
        gl.detach_shader(program, fs);
        gl.delete_shader(vs);
        gl.delete_shader(fs);
        if !gl.get_program_link_status(program) {
            eprintln!("fibre program link: {}", gl.get_program_info_log(program));
            gl.delete_program(program);
            return None;
        }
    }
    Some(program)
}

unsafe fn compile_shader(
    gl: &glow::Context,
    kind: u32,
    header: &str,
    body: &str,
) -> Option<glow::Shader> {
    let shader = unsafe { gl.create_shader(kind).ok()? };
    let src = format!("{header}{body}");
    unsafe {
        gl.shader_source(shader, &src);
        gl.compile_shader(shader);
        if !gl.get_shader_compile_status(shader) {
            eprintln!("fibre shader compile: {}", gl.get_shader_info_log(shader));
            gl.delete_shader(shader);
            return None;
        }
    }
    Some(shader)
}
