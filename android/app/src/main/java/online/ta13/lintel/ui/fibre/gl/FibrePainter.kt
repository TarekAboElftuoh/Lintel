package online.ta13.lintel.ui.fibre.gl

import android.content.res.Resources
import android.opengl.GLES30
import android.util.Log
import kotlin.math.pow
import online.ta13.lintel.R
import online.ta13.lintel.ui.fibre.FibreInput
import online.ta13.lintel.ui.fibre.FibreState

/** The instanced strand shader of Windows on OpenGL ES 3. One context, one thread. */
internal class FibrePainter private constructor(private val program: Int) {
    private val places = HashMap<String, Int>()
    private val vao = IntArray(1).also { GLES30.glGenVertexArrays(1, it, 0) }[0]

    private fun at(name: String): Int = places.getOrPut(name) { GLES30.glGetUniformLocation(program, name) }

    fun draw(input: FibreInput?, width: Int, height: Int) {
        GLES30.glViewport(0, 0, width, height)
        // `LintelColors.Canvas`, which the surface stands in for.
        GLES30.glClearColor(0f, 0f, 0f, 1f)
        GLES30.glClear(GLES30.GL_COLOR_BUFFER_BIT)
        if (input == null || input.empty) return
        GLES30.glEnable(GLES30.GL_BLEND)
        // Light adds up where strands cross; the surface stays opaque.
        GLES30.glBlendFuncSeparate(GLES30.GL_ONE, GLES30.GL_ONE, GLES30.GL_ZERO, GLES30.GL_ONE)
        GLES30.glUseProgram(program)
        GLES30.glBindVertexArray(vao)
        upload(input, width.toFloat(), height.toFloat())
        GLES30.glDrawArraysInstanced(
            GLES30.GL_TRIANGLE_STRIP, 0, (SEGMENTS + 1) * 2, FibreState.BUNDLES * input.strands,
        )
    }

    private fun upload(u: FibreInput, width: Float, height: Float) {
        GLES30.glUniform2f(at("res"), width, height)
        GLES30.glUniform2f(at("stage"), u.stage[0], u.stage[1])
        GLES30.glUniform1f(at("dpr"), u.density)
        GLES30.glUniform1f(at("tau"), u.tau)
        GLES30.glUniform1f(at("rev"), u.rev)
        GLES30.glUniform1f(at("flip"), u.flip)
        // Fewer strands than the prototype's 64, each a little brighter.
        GLES30.glUniform1f(at("gain"), (64f / u.strands).pow(0.4f))
        GLES30.glUniform1i(at("strands"), u.strands)
        GLES30.glUniform2fv(at("E"), FibreState.BUNDLES, u.ends, 0)
        GLES30.glUniform3fv(at("ink"), FibreState.BUNDLES, u.ink, 0)
        GLES30.glUniform3fv(at("loose"), 1, u.loose, 0)
        GLES30.glUniform4fv(at("zone"), u.margins.size, u.zones, 0)
        GLES30.glUniform1fv(at("margin"), u.margins.size, u.margins, 0)
        bundles("ph", u.phase)
        bundles("cut", u.cut)
        bundles("lit", u.lit)
        bundles("hot", u.hot)
        bundles("wave", u.wave)
        bundles("rush", u.rush)
        bundles("slack", u.slack)
        bundles("free", u.free)
        bundles("leave", u.leave)
    }

    private fun bundles(name: String, values: FloatArray) = GLES30.glUniform1fv(at(name), values.size, values, 0)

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
