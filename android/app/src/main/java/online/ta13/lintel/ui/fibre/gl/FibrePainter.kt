package online.ta13.lintel.ui.fibre.gl

import android.content.res.Resources
import android.opengl.GLES30
import android.util.Log
import online.ta13.lintel.R
import online.ta13.lintel.ui.fibre.FibreInput
import online.ta13.lintel.ui.fibre.FibreState

/** The instanced strand shader of Windows on OpenGL ES 3. One context, one thread. */
internal class FibrePainter private constructor(private val program: Int) {
    private val res = GLES30.glGetUniformLocation(program, "res")
    private val all = GLES30.glGetUniformLocation(program, "U")
    private val vao = IntArray(1).also { GLES30.glGenVertexArrays(1, it, 0) }[0]

    /** All that stays the same from frame to frame. Nobody else draws in this context. */
    fun prepare(width: Int, height: Int) {
        GLES30.glViewport(0, 0, width, height)
        // `LintelColors.Canvas`, which the surface stands in for.
        GLES30.glClearColor(0f, 0f, 0f, 1f)
        GLES30.glEnable(GLES30.GL_BLEND)
        // Light adds up where strands cross; the surface stays opaque.
        GLES30.glBlendFuncSeparate(GLES30.GL_ONE, GLES30.GL_ONE, GLES30.GL_ZERO, GLES30.GL_ONE)
        GLES30.glUseProgram(program)
        GLES30.glBindVertexArray(vao)
        GLES30.glUniform2f(res, width.toFloat(), height.toFloat())
    }

    fun draw(input: FibreInput) {
        GLES30.glClear(GLES30.GL_COLOR_BUFFER_BIT)
        // Nothing has a place yet: only the background.
        if (input.strands == 0) return
        GLES30.glUniform4fv(all, FibreInput.VECTORS, input.data, 0)
        GLES30.glDrawArraysInstanced(
            GLES30.GL_TRIANGLE_STRIP, 0, (SEGMENTS + 1) * 2, FibreState.BUNDLES * input.strands,
        )
    }

    companion object {
        /** The same number is in `fibre_vertex.glsl`. */
        private const val SEGMENTS = 64
        private const val TAG = "LintelFibre"

        /** Null when this GPU does not take the shaders. Needs a current context. */
        fun create(resources: Resources): FibrePainter? {
            val vertex = compile(resources, GLES30.GL_VERTEX_SHADER, R.raw.fibre_vertex)
            val light = compile(resources, GLES30.GL_FRAGMENT_SHADER, R.raw.fibre_light)
            if (vertex == 0 || light == 0) return null
            val program = GLES30.glCreateProgram()
            GLES30.glAttachShader(program, vertex)
            GLES30.glAttachShader(program, light)
            GLES30.glLinkProgram(program)
            GLES30.glDeleteShader(vertex)
            GLES30.glDeleteShader(light)
            val linked = IntArray(1)
            GLES30.glGetProgramiv(program, GLES30.GL_LINK_STATUS, linked, 0)
            if (linked[0] != 0) return FibrePainter(program)
            Log.w(TAG, "link: ${GLES30.glGetProgramInfoLog(program)}")
            GLES30.glDeleteProgram(program)
            return null
        }

        private fun compile(resources: Resources, kind: Int, source: Int): Int {
            val shader = GLES30.glCreateShader(kind)
            GLES30.glShaderSource(shader, resources.openRawResource(source).bufferedReader().use { it.readText() })
            GLES30.glCompileShader(shader)
            val compiled = IntArray(1)
            GLES30.glGetShaderiv(shader, GLES30.GL_COMPILE_STATUS, compiled, 0)
            if (compiled[0] != 0) return shader
            Log.w(TAG, "shader: ${GLES30.glGetShaderInfoLog(shader)}")
            GLES30.glDeleteShader(shader)
            return 0
        }
    }
}
