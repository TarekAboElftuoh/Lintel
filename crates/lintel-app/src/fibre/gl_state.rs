//! Saved OpenGL state restored after drawing the fibre layer (blueprint 2.2.3).

use std::num::NonZeroU32;

use glow::HasContext;

pub(super) struct GlState {
    program: i32,
    vao: i32,
    vbo: i32,
    active_tex: i32,
    viewport: [i32; 4],
    blend: bool,
    depth: bool,
    cull: bool,
    scissor: bool,
    src_rgb: i32,
    dst_rgb: i32,
    src_alpha: i32,
    dst_alpha: i32,
    eq_rgb: i32,
    eq_alpha: i32,
}

impl GlState {
    pub(super) unsafe fn save(gl: &glow::Context) -> Self {
        let mut viewport = [0i32; 4];
        unsafe {
            gl.get_parameter_i32_slice(glow::VIEWPORT, &mut viewport);
            Self {
                program: gl.get_parameter_i32(glow::CURRENT_PROGRAM),
                vao: gl.get_parameter_i32(glow::VERTEX_ARRAY_BINDING),
                vbo: gl.get_parameter_i32(glow::ARRAY_BUFFER_BINDING),
                active_tex: gl.get_parameter_i32(glow::ACTIVE_TEXTURE),
                viewport,
                blend: gl.is_enabled(glow::BLEND),
                depth: gl.is_enabled(glow::DEPTH_TEST),
                cull: gl.is_enabled(glow::CULL_FACE),
                scissor: gl.is_enabled(glow::SCISSOR_TEST),
                src_rgb: gl.get_parameter_i32(glow::BLEND_SRC_RGB),
                dst_rgb: gl.get_parameter_i32(glow::BLEND_DST_RGB),
                src_alpha: gl.get_parameter_i32(glow::BLEND_SRC_ALPHA),
                dst_alpha: gl.get_parameter_i32(glow::BLEND_DST_ALPHA),
                eq_rgb: gl.get_parameter_i32(glow::BLEND_EQUATION_RGB),
                eq_alpha: gl.get_parameter_i32(glow::BLEND_EQUATION_ALPHA),
            }
        }
    }

    pub(super) unsafe fn restore(self, gl: &glow::Context) {
        unsafe {
            gl.use_program(NonZeroU32::new(self.program as u32).map(glow::NativeProgram));
            gl.bind_vertex_array(NonZeroU32::new(self.vao as u32).map(glow::NativeVertexArray));
            gl.bind_buffer(
                glow::ARRAY_BUFFER,
                NonZeroU32::new(self.vbo as u32).map(glow::NativeBuffer),
            );
            gl.active_texture(self.active_tex as u32);
            gl.viewport(
                self.viewport[0],
                self.viewport[1],
                self.viewport[2],
                self.viewport[3],
            );
            set_cap(gl, glow::BLEND, self.blend);
            set_cap(gl, glow::DEPTH_TEST, self.depth);
            set_cap(gl, glow::CULL_FACE, self.cull);
            set_cap(gl, glow::SCISSOR_TEST, self.scissor);
            gl.blend_func_separate(
                self.src_rgb as u32,
                self.dst_rgb as u32,
                self.src_alpha as u32,
                self.dst_alpha as u32,
            );
            gl.blend_equation_separate(self.eq_rgb as u32, self.eq_alpha as u32);
        }
    }
}

unsafe fn set_cap(gl: &glow::Context, cap: u32, enabled: bool) {
    if enabled {
        unsafe { gl.enable(cap) };
    } else {
        unsafe { gl.disable(cap) };
    }
}
