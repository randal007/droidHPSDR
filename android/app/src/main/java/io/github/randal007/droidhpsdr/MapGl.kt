// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import android.graphics.PorterDuff
import android.graphics.PorterDuffXfermode
import android.graphics.Typeface
import android.opengl.GLES30.*
import android.opengl.GLSurfaceView
import android.opengl.GLUtils
import android.util.Log
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.FloatBuffer
import javax.microedition.khronos.egl.EGLConfig
import javax.microedition.khronos.opengles.GL10
import kotlin.math.PI
import kotlin.math.atan
import kotlin.math.exp
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow
import kotlin.math.sin

/*
 * The world map, drawn by the GPU (Randal, 2026-12-21: picture WM1's look, the Earth as it is now with day, night and
 * city lights, laid back as far as two fingers push it). The ground and the borders go into a picture of their own,
 * drawn again only when the view, the sun or the heat map changes; paths, stations and names go over it every frame.
 * The camera is MapMath.kt's, here and in the shaders.
 */

/** Everything one frame shows; made on the main thread, only read by the GL thread. */
internal class MapFrame(
    val view: MapView, val scene: MapScene, val picked: String?, val pickedText: String,
    val layers: MapLayers, val heat: ByteArray?, val bottom: Int, val dp: Float, val small: Boolean,
)

/** What can be switched on and off on the map itself. */
data class MapLayers(val heat: Boolean = false, val columns: Boolean = false, val motion: Boolean = true)

/** How high a station's column of light stands, in map degrees, by its strength (0..1). */
internal fun columnTop(strength: Float, cam: MapCamera) = (6 + 26 * strength) * 0.6 * cam.lift

/** onFail: why it can't draw; null: it draws (again). */
internal class MapGlView(ctx: Context, onFail: (String?) -> Unit) : GLSurfaceView(ctx) {
    private val draw = MapRenderer(ctx.applicationContext, onFail) { requestRender() }

    init {
        setEGLContextClientVersion(3)
        setEGLConfigChooser(8, 8, 8, 0, 0, 0)
        setZOrderMediaOverlay(true)              // over the spectrum's surface, under the app's own drawing
        preserveEGLContextOnPause = true
        setRenderer(draw)
        renderMode = RENDERMODE_WHEN_DIRTY
    }

    fun show(f: MapFrame) { draw.frame = f; requestRender() }
}

/** The pictures and lines, read and made ready off the GL thread. */
private class MapAssets(val day: Bitmap, val night: Grey, val relief: Grey, val land: Grey, val lines: List<FloatArray>) {
    class Grey(val w: Int, val h: Int, val px: ByteBuffer)

    companion object {
        /** lines: borders far, borders near, states far, states near: lon, merc, lon, merc for each piece. */
        fun load(ctx: Context): MapAssets {
            fun open(n: String) = ctx.assets.open("map/$n")
            val vectors = ByteBuffer.wrap(open("js8_map.bin").use { it.readBytes() }).order(ByteOrder.LITTLE_ENDIAN)
            val day = open("earth_day.jpg").use { BitmapFactory.decodeStream(it) } ?: error("earth_day.jpg")
            return MapAssets(day, grey(open("earth_night.jpg")), grey(open("earth_relief.jpg")), land(vectors),
                listOf(2 to 0, 2 to 1, 3 to 0, 3 to 1).map { (k, d) -> pieces(vectors, k, d) })
        }

        /** A greyscale JPEG as one byte a pixel. */
        private fun grey(s: java.io.InputStream): Grey {
            val o = BitmapFactory.Options().apply { inPreferredConfig = Bitmap.Config.ALPHA_8 }
            val b = s.use { BitmapFactory.decodeStream(it, null, o) } ?: error("a map picture")
            val out = ByteBuffer.allocateDirect(b.width * b.height).order(ByteOrder.nativeOrder())
            if (b.config == Bitmap.Config.ALPHA_8 && b.rowBytes == b.width) b.copyPixelsToBuffer(out)
            else {
                val row = IntArray(b.width)
                for (y in 0 until b.height) { b.getPixels(row, 0, b.width, 0, y, b.width, 1); for (p in row) out.put((p shr 8).toByte()) }
            }
            out.rewind()
            return Grey(b.width, b.height, out).also { b.recycle() }
        }

        /** js8_map.bin's layer: what each ring's points are, longitude and merc. */
        private inline fun rings(b: ByteBuffer, kind: Int, detail: Int, ring: (FloatArray) -> Unit) {
            for (i in 0 until b.getInt(8)) {
                val a = 12 + i * 20
                if (b.get(a).toInt() != kind || b.get(a + 1).toInt() != detail) continue
                val at = b.getInt(a + 12)
                val points = b.getInt(a + 16)
                for (r in 0 until b.getInt(a + 4)) {
                    val first = b.getInt(at + r * 24)
                    ring(FloatArray(2 * b.getInt(at + r * 24 + 4)) { k ->
                        val v = b.getInt(points + (first + k / 2) * 8 + 4 * (k % 2)) * 360.0 / (1 shl 24)
                        (if (k % 2 == 0) v - 180 else 180 - v).toFloat()
                    })
                }
            }
        }

        private fun pieces(b: ByteBuffer, kind: Int, detail: Int): FloatArray {
            var out = FloatArray(1 shl 16)
            var n = 0
            rings(b, kind, detail) { p ->
                for (i in 0 until p.size / 2 - 1) {
                    if (n + 4 > out.size) out = out.copyOf(out.size * 2)
                    System.arraycopy(p, 2 * i, out, n, 4)
                    n += 4
                }
            }
            return out.copyOf(n)
        }

        /** Land white, sea and lakes black; longitude and latitude straight across and down. */
        private fun land(b: ByteBuffer): Grey {
            val w = 4096
            val h = 2048
            val bmp = Bitmap.createBitmap(w, h, Bitmap.Config.ALPHA_8)
            val c = Canvas(bmp)
            val paint = Paint(Paint.ANTI_ALIAS_FLAG)
            for (kind in 0..1) {
                val path = Path().apply { fillType = Path.FillType.EVEN_ODD }
                rings(b, kind, 1) { p ->
                    for (i in 0 until p.size / 2) {
                        val x = (p[2 * i] + 180) / 360 * w
                        val y = ((90 - (2 * atan(exp(p[2 * i + 1] * RAD)) / RAD - 90)) / 180 * h).toFloat()
                        if (i == 0) path.moveTo(x, y) else path.lineTo(x, y)
                    }
                    path.close()
                }
                if (kind == 1) paint.xfermode = PorterDuffXfermode(PorterDuff.Mode.CLEAR)
                c.drawPath(path, paint)
            }
            paint.xfermode = null
            c.drawRect(0f, h * 175f / 180, w.toFloat(), h.toFloat(), paint)   // the map's data ends there: Antarctica
            val out = ByteBuffer.allocateDirect(bmp.rowBytes * h).order(ByteOrder.nativeOrder())
            bmp.copyPixelsToBuffer(out)
            out.rewind()
            return Grey(bmp.rowBytes, h, out).also { bmp.recycle() }
        }
    }
}

private class MapRenderer(private val ctx: Context, private val onFail: (String?) -> Unit, private val again: () -> Unit) : GLSurfaceView.Renderer {
    @Volatile var frame: MapFrame? = null
    @Volatile private var ready: MapAssets? = null
    private var loading = false
    private var failed = false
    private var w = 1
    private var h = 1

    private var ground = 0; private var line = 0; private var over = 0; private var copy = 0     // programs
    private val tex = IntArray(6)                // day, night, relief, land, heat, names
    private var have = false                     // the pictures are on the GPU
    private var baseTex = 0; private var baseFbo = 0; private var baseW = 0; private var baseH = 0
    private var baseOf: Any? = null              // what the ground's picture was drawn for
    private var heatOf: ByteArray? = null
    private val lineBuf = IntArray(4); private val lineCount = IntArray(4)
    private val vao = IntArray(2); private var overBuf = 0
    private var names: Names? = null

    override fun onSurfaceCreated(gl: GL10?, config: EGLConfig?) {
        // a new context: nothing from an old one is left
        have = false; baseTex = 0; baseFbo = 0; baseOf = null; heatOf = null; names = null; failed = false
        try {
            ground = program(FULL, GROUND); line = program(LINE_V, LINE_F); over = program(OVER_V, OVER_F); copy = program(FULL, COPY)
        } catch (e: Exception) { fail(e); return }
        glGenTextures(tex.size, tex, 0)
        glGenVertexArrays(2, vao, 0)
        val b = IntArray(1); glGenBuffers(1, b, 0); overBuf = b[0]
        if (ready == null && !loading) {
            loading = true
            Thread({
                try { ready = MapAssets.load(ctx) } catch (e: Throwable) { fail(e) }
                loading = false
                again()
            }, "map").start()
        }
    }

    private fun fail(e: Throwable) { Log.e("droidHPSDR", "map: $e"); failed = true; onFail("$e") }

    override fun onSurfaceChanged(gl: GL10?, w: Int, h: Int) { this.w = w; this.h = h; baseOf = null }

    private fun program(vs: String, fs: String): Int {
        fun shader(type: Int, src: String): Int {
            val s = glCreateShader(type)
            glShaderSource(s, src); glCompileShader(s)
            val ok = IntArray(1); glGetShaderiv(s, GL_COMPILE_STATUS, ok, 0)
            if (ok[0] == 0) error("shader: ${glGetShaderInfoLog(s)}")
            return s
        }
        val p = glCreateProgram()
        val a = shader(GL_VERTEX_SHADER, vs); val b = shader(GL_FRAGMENT_SHADER, fs)
        glAttachShader(p, a); glAttachShader(p, b); glLinkProgram(p)
        val ok = IntArray(1); glGetProgramiv(p, GL_LINK_STATUS, ok, 0)
        if (ok[0] == 0) error("program: ${glGetProgramInfoLog(p)}")
        glDeleteShader(a); glDeleteShader(b)
        return p
    }

    private fun params(min: Int, wrapS: Int = GL_REPEAT) {
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, min)
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, if (min == GL_NEAREST) GL_NEAREST else GL_LINEAR)
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, wrapS)
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE)
    }

    private fun upload(a: MapAssets) {
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1)
        glBindTexture(GL_TEXTURE_2D, tex[0])
        GLUtils.texImage2D(GL_TEXTURE_2D, 0, a.day, 0)
        glGenerateMipmap(GL_TEXTURE_2D); params(GL_LINEAR_MIPMAP_LINEAR)
        for ((i, g) in listOf(a.night, a.relief, a.land).withIndex()) {
            glBindTexture(GL_TEXTURE_2D, tex[1 + i])
            glTexImage2D(GL_TEXTURE_2D, 0, GL_R8, g.w, g.h, 0, GL_RED, GL_UNSIGNED_BYTE, g.px)
            glGenerateMipmap(GL_TEXTURE_2D); params(GL_LINEAR_MIPMAP_LINEAR)
        }
        glGenBuffers(4, lineBuf, 0)
        for ((i, l) in a.lines.withIndex()) {
            glBindBuffer(GL_ARRAY_BUFFER, lineBuf[i])
            glBufferData(GL_ARRAY_BUFFER, l.size * 4, FloatBuffer.wrap(l), GL_STATIC_DRAW)
            lineCount[i] = l.size / 4
        }
        val e = glGetError()
        if (e != GL_NO_ERROR) error("GL error $e with the map's pictures")
        a.day.recycle()
        ready = null
        have = true
        onFail(null)
    }

    override fun onDrawFrame(gl: GL10?) {
        glBindFramebuffer(GL_FRAMEBUFFER, 0)
        glViewport(0, 0, w, h)
        glClearColor(0.012f, 0.02f, 0.045f, 1f)
        glClear(GL_COLOR_BUFFER_BIT)
        if (failed) return
        val f = frame ?: return
        try {
            ready?.let { upload(it) }
            if (!have) return
            val cam = MapCamera(f.view, w, h)
            base(f, cam)
            overlay(f, cam)
        } catch (e: Exception) { fail(e) }
    }

    private fun u(p: Int, n: String) = glGetUniformLocation(p, n)

    private fun camera(p: Int, cam: MapCamera) {
        glUniform2f(u(p, "res"), w.toFloat(), h.toFloat())
        glUniform4f(u(p, "cam"), cam.f.toFloat(), cam.dist.toFloat(), cam.c.toFloat(), cam.s.toFloat())
        glUniform2f(u(p, "mid"), cam.v.lon.toFloat(), cam.v.merc.toFloat())
    }

    // ---- the ground, in its own picture

    private fun base(f: MapFrame, cam: MapCamera) {
        val minute = System.currentTimeMillis() / 60_000
        val heat = f.heat?.takeIf { f.layers.heat }
        if (heat != null && heat !== heatOf) {
            glBindTexture(GL_TEXTURE_2D, tex[4])
            glPixelStorei(GL_UNPACK_ALIGNMENT, 1)
            glTexImage2D(GL_TEXTURE_2D, 0, GL_R8, HEAT_W, HEAT_H, 0, GL_RED, GL_UNSIGNED_BYTE, ByteBuffer.wrap(heat))
            params(GL_LINEAR)
            heatOf = heat
        }
        val key = listOf(f.view, minute, heat, w, h)
        if (key != baseOf) {
            if (baseTex == 0 || baseW != w || baseH != h) {
                if (baseTex != 0) { glDeleteTextures(1, intArrayOf(baseTex), 0); glDeleteFramebuffers(1, intArrayOf(baseFbo), 0) }
                val n = IntArray(1)
                glGenTextures(1, n, 0); baseTex = n[0]
                glBindTexture(GL_TEXTURE_2D, baseTex)
                glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA8, w, h, 0, GL_RGBA, GL_UNSIGNED_BYTE, null)
                params(GL_NEAREST, GL_CLAMP_TO_EDGE)
                glGenFramebuffers(1, n, 0); baseFbo = n[0]
                glBindFramebuffer(GL_FRAMEBUFFER, baseFbo)
                glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, baseTex, 0)
                if (glCheckFramebufferStatus(GL_FRAMEBUFFER) != GL_FRAMEBUFFER_COMPLETE) error("no picture to draw in")
                baseW = w; baseH = h
            }
            glBindFramebuffer(GL_FRAMEBUFFER, baseFbo)
            glViewport(0, 0, w, h)
            glDisable(GL_BLEND)
            glUseProgram(ground)
            camera(ground, cam)
            for (i in 0..4) {
                glActiveTexture(GL_TEXTURE0 + i)
                glBindTexture(GL_TEXTURE_2D, tex[i])
                glUniform1i(u(ground, SAMPLERS[i]), i)
            }
            glActiveTexture(GL_TEXTURE0)
            val (la, lo) = sunAt(System.currentTimeMillis())
            val s = ball(la, lo)
            glUniform3f(u(ground, "sun"), s[0].toFloat(), s[1].toFloat(), s[2].toFloat())
            glUniform2f(u(ground, "how"), smooth(80.0, 55.0, f.view.tilt).toFloat(), if (heat != null) 1f else 0f)
            glUniform1f(u(ground, "dp"), f.dp)
            glBindVertexArray(vao[0])
            glDrawArrays(GL_TRIANGLES, 0, 3)
            borders(f, cam)
            glBindFramebuffer(GL_FRAMEBUFFER, 0)
            glViewport(0, 0, w, h)
            baseOf = key
        }
        glDisable(GL_BLEND)
        glUseProgram(copy)
        glBindTexture(GL_TEXTURE_2D, baseTex)
        glUniform1i(u(copy, "t"), 0)
        glBindVertexArray(vao[0])
        glDrawArrays(GL_TRIANGLES, 0, 3)
    }

    private fun borders(f: MapFrame, cam: MapCamera) {
        glEnable(GL_BLEND)
        glBlendFunc(GL_ONE, GL_ONE_MINUS_SRC_ALPHA)
        glUseProgram(line)
        camera(line, cam)
        glBindVertexArray(vao[1])
        val near = if (f.view.px / f.dp > 2.6) 1 else 0
        // the worlds left and right that show: as far as the top edge reaches, or the map's far end
        val top = cam.ground(0.0, 0.0) ?: cam.ground(0.0, h * 0.35)
        val reach = if (top != null) kotlin.math.abs(top[0] - f.view.lon) else 540.0
        val k = min(kotlin.math.ceil((reach - 180) / 360).toInt().coerceAtLeast(0) + 1, 2)
        for ((set, alpha, wide) in listOf(Triple(2, 0.09f, 0.35f), Triple(0, 0.21f, 0.5f))) {
            val i = set + near
            glBindBuffer(GL_ARRAY_BUFFER, lineBuf[i])
            glEnableVertexAttribArray(0)
            glVertexAttribPointer(0, 4, GL_FLOAT, false, 16, 0)
            glVertexAttribDivisor(0, 1)
            glUniform2f(u(line, "how"), max(wide * f.dp, 1f) / 2, alpha)
            for (c in -k..k) {
                glUniform1f(u(line, "turn"), 360f * c)
                glDrawArraysInstanced(GL_TRIANGLE_STRIP, 0, 4, lineCount[i])
            }
        }
        glBindVertexArray(0)
    }

    // ---- paths, stations, names: triangles in screen pixels, all in one go

    private var v = FloatArray(1 shl 16)
    private var n = 0
    private var buf: FloatBuffer = ByteBuffer.allocateDirect(v.size * 4).order(ByteOrder.nativeOrder()).asFloatBuffer()

    /** One corner: where, its place in the shape, the colour (times its alpha), the shape and its size. */
    private fun corner(x: Float, y: Float, a: Float, b: Float, c: FloatArray, kind: Float, size: Float) {
        if (n + 10 > v.size) v = v.copyOf(v.size * 2)
        v[n] = x; v[n + 1] = y; v[n + 2] = a; v[n + 3] = b
        v[n + 4] = c[0]; v[n + 5] = c[1]; v[n + 6] = c[2]; v[n + 7] = c[3]
        v[n + 8] = kind; v[n + 9] = size
        n += 10
    }

    private fun box(x: Float, y: Float, rx: Float, ry: Float, c: FloatArray, kind: Float, size: Float, ax: Float = rx, ay: Float = ry) {
        for (i in CORNERS) {
            val sx = if (i and 1 == 0) -1f else 1f
            val sy = if (i and 2 == 0) -1f else 1f
            corner(x + sx * rx, y + sy * ry, sx * ax, sy * ay, c, kind, size)
        }
    }

    /** light: added to what's under it; else over it. */
    private fun ink(c: Color, a: Float, light: Boolean) = floatArrayOf(c.red * a, c.green * a, c.blue * a, if (light) 0f else a)
    private fun white(c: Color, k: Float) = Color(c.red + (1 - c.red) * k, c.green + (1 - c.green) * k, c.blue + (1 - c.blue) * k)

    private fun glow(x: Float, y: Float, r: Float, c: Color, a: Float, flat: Float = 1f) = box(x, y, r, r * flat, ink(c, a, true), GLOW, 0f, 1f, 1f)
    private fun disc(x: Float, y: Float, r: Float, c: Color, a: Float) = box(x, y, r + 1, r + 1, ink(c, a, false), DISC, r)
    private fun ring(x: Float, y: Float, r: Float, c: Color, a: Float) = (r + 2 * lineW).let { box(x, y, it, it, ink(c, a, false), RING, r) }
    private var lineW = 1f

    private fun straight(x0: Float, y0: Float, x1: Float, y1: Float, half: Float, c0: FloatArray, c1: FloatArray) {
        val l = hypot(x1 - x0, y1 - y0)
        if (l < 0.01f) return
        val e = half + 1
        val nx = -(y1 - y0) / l * e
        val ny = (x1 - x0) / l * e
        corner(x0 + nx, y0 + ny, e, 0f, c0, LINE, half); corner(x0 - nx, y0 - ny, -e, 0f, c0, LINE, half); corner(x1 + nx, y1 + ny, e, 0f, c1, LINE, half)
        corner(x1 + nx, y1 + ny, e, 0f, c1, LINE, half); corner(x0 - nx, y0 - ny, -e, 0f, c0, LINE, half); corner(x1 - nx, y1 - ny, -e, 0f, c1, LINE, half)
    }

    private val px = FloatArray(MapData.PATH + 1)
    private val py = FloatArray(MapData.PATH + 1)
    private val pOn = BooleanArray(MapData.PATH + 1)
    private val p3 = DoubleArray(3)

    /** A path along the ground (z = false) or over it, as pixels in px, py; world: a turn to the left or right. */
    private fun run(l: MapLink, cam: MapCamera, z: Boolean, world: Double) {
        val p = l.path
        val x0 = turn(p[0] - cam.v.lon) + world
        val high = if (z) (4 + 13 * l.angle) * cam.lift else 0.0
        for (i in 0..MapData.PATH) {
            pOn[i] = cam.projectX(x0 + p[2 * i] - p[0], p[2 * i + 1], high * sin(PI * i / MapData.PATH), p3)
            px[i] = p3[0].toFloat(); py[i] = p3[1].toFloat()
        }
    }

    /** px, py as one band, half wide each side, joined without gaps; colour by the point. */
    private inline fun band(half: Float, kind: Float, size: Float, color: (Int) -> FloatArray) {
        val last = MapData.PATH
        var ox = 0f; var oy = 0f; var oc: FloatArray? = null
        for (i in 0..last) {
            if (!pOn[i]) { oc = null; continue }
            val a = if (i > 0 && pOn[i - 1]) i - 1 else i
            val b = if (i < last && pOn[i + 1]) i + 1 else i
            val dx = px[b] - px[a]; val dy = py[b] - py[a]
            val l = max(hypot(dx, dy), 0.01f)
            val nx = -dy / l * half; val ny = dx / l * half
            val c = color(i)
            val was = oc
            if (was != null) {
                val x0 = px[i - 1]; val y0 = py[i - 1]; val x1 = px[i]; val y1 = py[i]
                if (max(x0, x1) > -half && min(x0, x1) < w + half && max(y0, y1) > -half && min(y0, y1) < h + half) {
                    corner(x0 + ox, y0 + oy, half, 0f, was, kind, size); corner(x0 - ox, y0 - oy, -half, 0f, was, kind, size); corner(x1 + nx, y1 + ny, half, 0f, c, kind, size)
                    corner(x1 + nx, y1 + ny, half, 0f, c, kind, size); corner(x0 - ox, y0 - oy, -half, 0f, was, kind, size); corner(x1 - nx, y1 - ny, -half, 0f, c, kind, size)
                }
            }
            ox = nx; oy = ny; oc = c
        }
    }

    /** Past the map's edge it comes in on the other side: drawn a second time there. */
    private fun path(l: MapLink, cam: MapCamera, dp: Float, time: Double, motion: Boolean, shadow: Boolean) {
        val x0 = turn(l.path[0] - cam.v.lon)
        var lo = 0.0; var hi = 0.0
        for (i in 0..MapData.PATH) { val x = x0 + l.path[2 * i] - l.path[0]; lo = min(lo, x); hi = max(hi, x) }
        path(l, cam, dp, time, motion, shadow, 0.0)
        if (lo < -180) path(l, cam, dp, time, motion, shadow, 360.0)
        if (hi > 180) path(l, cam, dp, time, motion, shadow, -360.0)
    }

    private fun path(l: MapLink, cam: MapCamera, dp: Float, time: Double, motion: Boolean, shadow: Boolean, world: Double) {
        val half = l.width * dp / 2
        if (shadow && cam.lift > 0.02) {                            // its shadow
            run(l, cam, false, world)
            val c = floatArrayOf(0f, 0f, 0f, 0.28f * l.color.alpha)
            band(half * 1.6f + 1, LINE, half * 1.6f) { c }
        }
        run(l, cam, true, world)
        val a = l.color.alpha
        val head = if (motion) ((time / 3.6 + l.phase) % 1.0) * 1.25 else -1.0      // a rest before the next one
        val still = ink(l.color, 0.5f * a, true)
        band(half * 7 + 1, PATH, half) { i ->
            val back = head - i / MapData.PATH.toDouble()            // how far behind the head
            if (back < 0 || back > TAIL) still
            else {
                val e = (1 - back / TAIL).pow(2).toFloat()
                ink(white(l.color, 0.6f * e), (0.5f + 0.7f * e) * a, true)
            }
        }
        if (head in 0.0..1.0) {
            val t = head * MapData.PATH
            val i = min(t.toInt(), MapData.PATH - 1)
            val k = (t - i).toFloat()
            if (pOn[i] && pOn[i + 1]) {
                val x = px[i] + (px[i + 1] - px[i]) * k; val y = py[i] + (py[i + 1] - py[i]) * k
                glow(x, y, half * 9, l.color, 0.55f * a); glow(x, y, half * 3.5f, Color.White, 0.9f * a)
            }
        }
    }

    private class Dot(val m: MapMark, val x: Float, val y: Float, val tx: Float, val ty: Float, val depth: Double)
    private class Rect(val l: Float, val t: Float, val r: Float, val b: Float) { fun hits(o: Rect) = l < o.r && o.l < r && t < o.b && o.t < b }

    private fun overlay(f: MapFrame, cam: MapCamera) {
        n = 0
        val dp = f.dp
        val time = System.nanoTime() / 1e9
        val motion = f.layers.motion
        lineW = max(1.2f * dp / 2, 0.6f)
        val s = f.scene
        for (l in s.links) path(l, cam, dp, time, motion, s.links.size < 60)

        val columns = f.layers.columns && cam.lift > 0.02
        val dots = s.marks.mapNotNull { m ->
            if (!cam.project(m.place.lon, m.place.merc, 0.0, p3)) return@mapNotNull null
            val x = p3[0].toFloat(); val y = p3[1].toFloat(); val depth = p3[2]
            var tx = x; var ty = y
            if (columns && cam.project(m.place.lon, m.place.merc, columnTop(m.strength, cam), p3)) { tx = p3[0].toFloat(); ty = p3[1].toFloat() }
            val e = 20 * dp
            if (max(x, tx) < -e || min(x, tx) > w + e || max(y, ty) < -e || min(y, ty) > h + e) null else Dot(m, x, y, tx, ty, depth)
        }.let { l -> if (columns) l.sortedByDescending { it.depth } else l.sortedWith(compareBy<Dot> { it.m.rank }.thenByDescending { it.depth }) }
        val taken = ArrayList<Rect>()
        val k = if (f.small) 0.85f else 1f
        // many: their light would add up to one blob
        val soft = min(1f, kotlin.math.sqrt(30f / max(dots.size, 1)))
        val rings = motion && dots.count { it.m.rank == 1 } <= 40
        for (d in dots) {
            val m = d.m
            val big = m.rank > 0
            val a = m.alpha
            val r = (if (big) 3.3f else 2.3f) * dp * k
            if (columns) {
                val half = (if (big) 3.4f else 2.4f) * dp * k / 2
                val none = ink(m.color, 0.02f, true)
                straight(d.x, d.y, d.tx, d.ty, half * 3.2f, ink(m.color, 0.16f * a, true), none)
                straight(d.x, d.y, d.tx, d.ty, half, ink(m.color, 0.95f * a, true), ink(m.color, 0.14f * a, true))
                glow(d.x, d.y, 13 * dp * k, m.color, 0.75f * a * soft, 0.5f)
                glow(d.tx, d.ty, 6 * dp * k, m.color, 0.8f * a * soft)
            } else {
                glow(d.x, d.y, (if (big) 17 else 10) * dp * k * (0.5f + 0.5f * soft), m.color, (if (big) 0.75f else 0.55f) * a * soft)
                if (big && (rings || m.rank > 1 && motion)) {
                    val t = ((time / 2.4 + m.id.hashCode().and(255) / 256.0) % 1.0).toFloat()
                    ring(d.x, d.y, (5 + 13 * t) * dp * k, m.color, 0.7f * (1 - t) * a)
                }
                val c = white(m.color, if (big) 0.35f else 0.15f)
                if (soft < 0.8f) disc(d.x, d.y, r + lineW, Color.Black, 0.55f * a)       // a dark rim tells them apart
                if (m.place.approx) { disc(d.x, d.y, r + lineW, Color.Black, 0.6f * a); ring(d.x, d.y, r, c, a) } else disc(d.x, d.y, r, c, 0.35f + 0.65f * a)
            }
            if (m.ring != null) ring(d.x, d.y, r + 3.2f * dp, m.ring, 0.95f)
            taken.add(Rect(d.x - r, d.y - r, d.x + r, d.y + r))
        }
        val sheet = names ?: Names(tex[5], again).also { names = it }
        sheet.begin()
        /** beside the station where it's free: right, left, under, over */
        fun name(x: Float, y: Float, t: String, c: Color, sp: Float, force: Boolean) {
            // its place first: a name with none isn't written on the sheet
            val (tw, th) = sheet.size(t, sp * dp)
            val gap = 7 * dp
            for (i in 0..3) {
                val l = when (i) { 0 -> x + gap; 1 -> x - gap - tw; else -> x - tw / 2 }
                val top = when (i) { 2 -> y + gap; 3 -> y - gap - th; else -> y - th / 2 }
                val r = Rect(l, top, l + tw, top + th)
                val free = r.l >= 0 && r.r <= w && r.t >= 0 && r.b <= h - f.bottom && taken.none { it.hits(r) }
                if (!free && !(force && i == 3)) continue
                val g = sheet.text(t, c.toArgb(), sp * dp) ?: return
                taken.add(r)
                put(g, if (free) l else x + gap, if (free) top else y - th / 2)
                return
            }
        }
        val home = s.home?.takeIf { cam.project(it.lon, it.merc, 0.0, p3) }
        val hx = p3[0].toFloat(); val hy = p3[1].toFloat()
        if (home != null) {
            glow(hx, hy, 26 * dp * k, YOU, 0.8f)
            if (motion) for (o in 0..1) { val t = ((time / 3.0 + o * 0.5) % 1.0).toFloat(); ring(hx, hy, (6 + 20 * t) * dp * k, YOU, 0.65f * (1 - t)) }
            disc(hx, hy, 5.6f * dp * k, Color.White, 1f); disc(hx, hy, 4.4f * dp * k, Color(0xFFFFB24A), 1f)
            taken.add(Rect(hx - 6 * dp, hy - 6 * dp, hx + 6 * dp, hy + 6 * dp))
        }
        val pick = dots.firstOrNull { it.m.id == f.picked }
        if (pick != null) {
            ring(pick.x, pick.y, 9.5f * dp, Color.White, 1f)
            sheet.text(f.pickedText, Color.White.toArgb(), 12 * dp, pick.m.color.toArgb())?.let { g ->
                val x = (pick.x - g.w / 2).coerceIn(0f, max(w - g.w, 0f))
                val under = pick.y + 13 * dp
                val y = if (under + g.h <= h - f.bottom) under else pick.y - 13 * dp - g.h
                put(g, x, y)
                taken.add(Rect(x, y, x + g.w, y + g.h))
            }
        }
        if (home != null) name(hx, hy, s.homeLabel, YOU, 13f, true)
        for (d in dots.sortedByDescending { it.m.rank }) if (d.m.label != null && d !== pick) name(d.tx, d.ty, d.m.id, d.m.label, 11f, false)
        sheet.end()

        if (n == 0) return
        if (buf.capacity() < n) buf = ByteBuffer.allocateDirect(v.size * 4).order(ByteOrder.nativeOrder()).asFloatBuffer()
        buf.clear(); buf.put(v, 0, n); buf.flip()
        glEnable(GL_BLEND)
        glBlendFunc(GL_ONE, GL_ONE_MINUS_SRC_ALPHA)
        glUseProgram(over)
        glUniform2f(u(over, "res"), w.toFloat(), h.toFloat())
        glUniform1f(u(over, "lineW"), lineW)
        glUniform1i(u(over, "t"), 0)
        glBindTexture(GL_TEXTURE_2D, tex[5])
        glBindVertexArray(vao[0])
        glBindBuffer(GL_ARRAY_BUFFER, overBuf)
        glBufferData(GL_ARRAY_BUFFER, n * 4, buf, GL_STREAM_DRAW)
        for ((i, at) in listOf(0 to 0, 1 to 4, 2 to 8)) {
            glEnableVertexAttribArray(i)
            glVertexAttribPointer(i, if (i == 2) 2 else 4, GL_FLOAT, false, 40, at * 4)
        }
        glDrawArrays(GL_TRIANGLES, 0, n / 10)
        for (i in 0..2) glDisableVertexAttribArray(i)
        glBindVertexArray(0)
    }

    private fun put(g: Names.Glyph, x: Float, y: Float) {
        val x0 = x - g.pad; val y0 = y - g.pad
        for (i in CORNERS) {
            val r = i and 1; val b = i shr 1 and 1
            corner(x0 + r * g.pw, y0 + b * g.ph, (g.x + r * g.pw) / Names.W.toFloat(), (g.y + b * g.ph) / Names.H.toFloat(), ONE, TEXT, 0f)
        }
    }

    /** Names and the picked station's line, written once each on a sheet the GPU draws from. */
    private class Names(private val tex: Int, private val again: () -> Unit) {
        /** x, y, pw, ph: its place on the sheet, with pad all round; w, h: the text (with its box). */
        class Glyph(val x: Int, val y: Int, val pw: Int, val ph: Int, val pad: Float, val w: Float, val h: Float)
        private val sheet = Bitmap.createBitmap(W, H, Bitmap.Config.ARGB_8888)
        private val c = Canvas(sheet)
        private val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply { typeface = Typeface.create("sans-serif", Typeface.BOLD) }
        private val box = Paint(Paint.ANTI_ALIAS_FLAG)
        private val all = HashMap<String, Glyph>()
        private var x = 0; private var y = 0; private var row = 0
        private var dirty = true
        private var full = false

        private var wiped = 0L
        private val wide = HashMap<String, Float>()

        /** A name's width and height without writing it. */
        fun size(t: String, size: Float): Pair<Float, Float> {
            paint.textSize = size
            if (wide.size > 3000) wide.clear()
            return wide.getOrPut("$t|$size") { paint.measureText(t) } to paint.fontMetrics.let { it.descent - it.ascent - size * 0.2f }
        }

        /** Full: wiped, but not at every frame, should even an empty sheet be too small. */
        fun begin() { if (full && System.nanoTime() - wiped > 500_000_000L) { wiped = System.nanoTime(); all.clear(); sheet.eraseColor(0); x = 0; y = 0; row = 0; full = false; dirty = true } }

        fun text(t: String, color: Int, size: Float, rim: Int? = null): Glyph? = all.getOrElse("$t|$color|$size|$rim") {
            paint.textSize = size
            val m = paint.fontMetrics
            val side = if (rim != null) size * 0.75f else 0f
            val high = m.descent - m.ascent + if (rim != null) size * 0.45f else -size * 0.2f
            val wide = paint.measureText(t) + 2 * side
            val pad = size * 0.4f
            val pw = (wide + 2 * pad).toInt() + 2
            val ph = (high + 2 * pad).toInt() + 2
            if (pw > W || ph > H) return null
            if (x + pw > W) { x = 0; y += row; row = 0 }
            if (y + ph > H) { full = true; return null }                  // room again from the next frame on
            val left = x + pad; val top = y + pad
            if (rim != null) {
                val r = high / 2
                box.style = Paint.Style.FILL; box.color = 0xDC080E1A.toInt()
                c.drawRoundRect(left, top, left + wide, top + high, r, r, box)
                box.style = Paint.Style.STROKE; box.strokeWidth = size * 0.09f; box.color = rim
                c.drawRoundRect(left, top, left + wide, top + high, r, r, box)
                paint.clearShadowLayer()
            } else paint.setShadowLayer(size * 0.3f, 0f, 0f, 0xFF000000.toInt())
            paint.color = color
            val base = top + high / 2 - (m.ascent + m.descent) / 2
            c.drawText(t, left + side, base, paint)
            if (rim == null) c.drawText(t, left + side, base, paint)      // twice: a darker shadow
            val g = Glyph(x, y, pw, ph, pad, wide, high)
            x += pw; row = max(row, ph)
            all["$t|$color|$size|$rim"] = g
            dirty = true
            g
        }

        fun end() {
            if (full) again()                                              // what didn't fit, on an empty sheet
            if (!dirty) return
            glBindTexture(GL_TEXTURE_2D, tex)
            GLUtils.texImage2D(GL_TEXTURE_2D, 0, sheet, 0)
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR)
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR)
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE)
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE)
            dirty = false
        }

        companion object { const val W = 2048; const val H = 1024 }
    }

    private companion object {
        val YOU = Color(0xFFFFA028)
        val ONE = floatArrayOf(1f, 1f, 1f, 1f)
        val CORNERS = intArrayOf(0, 1, 2, 2, 1, 3)
        val SAMPLERS = listOf("tDay", "tNight", "tRelief", "tLand", "tHeat")
        const val TAIL = 0.25
        const val LINE = 0f; const val GLOW = 1f; const val DISC = 2f; const val RING = 3f; const val TEXT = 4f; const val PATH = 5f

        const val HEAD = "#version 300 es\nprecision highp float;\nprecision highp int;\n"
        /** the camera: cam = focal pixels, distance, cos and sin of the tilt; mid = longitude and merc in the middle */
        const val CAM = "uniform vec2 res; uniform vec4 cam; uniform vec2 mid;\n"

        const val FULL = HEAD + "void main() { vec2 p = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2); gl_Position = vec4(p * 2. - 1., 0., 1.); }"
        const val COPY = HEAD + "uniform sampler2D t; out vec4 o; void main() { o = vec4(texelFetch(t, ivec2(gl_FragCoord.xy), 0).rgb, 1.); }"

        // the mock-up's shader (tools/mockups/layouts26.js, style 0, with style 5's heat); how = laid back 0..1, heat 0 or 1
        const val GROUND = HEAD + CAM + """
uniform sampler2D tDay, tNight, tRelief, tLand, tHeat; uniform vec3 sun; uniform vec2 how; uniform float dp;
out vec4 o;
const float D = 0.017453292519943295;
float hash(vec2 p) { return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453); }
vec3 heat(float x) { x = clamp(x, 0., 1.); return x < .33 ? mix(vec3(.02,.05,.25), vec3(.0,.55,.65), x * 3.) : x < .66 ? mix(vec3(.0,.55,.65), vec3(.95,.8,.15), (x - .33) * 3.) : mix(vec3(.95,.8,.15), vec3(1.,.22,.1), (x - .66) * 3.); }
void main() {
  float a = (gl_FragCoord.x - res.x * .5) / cam.x, b = (gl_FragCoord.y - res.y * .5) / cam.x;
  float down = cam.w - b * cam.z;
  bool hit = down > .0005;
  float t = cam.y * cam.w / max(down, .0005);
  float lon = mid.x + a * t, m = mid.y - cam.y * cam.z + t * (cam.z + b * cam.w);
  hit = hit && abs(m) < 178.;
  float lat = 2. * atan(exp(clamp(m, -180., 180.) * D)) / D - 90.;
  vec2 uv = vec2((lon + 180.) / 360., (90. - lat) / 180.);
  vec2 d = fwidth(uv);
  float px = max(max(d.x * 2., d.y), 1e-7);
  float lod = log2(px * float(textureSize(tNight, 0).y)), lodDay = log2(px * float(textureSize(tDay, 0).y)), lodRel = log2(px * float(textureSize(tRelief, 0).y));
  vec3 c = vec3(.002, .004, .010);
  if (hit) {
    vec3 day = pow(textureLod(tDay, uv, lodDay - .5).rgb, vec3(2.2));
    float lights = pow(textureLod(tNight, uv, lod).r, 2.2), rel = textureLod(tRelief, uv, lodRel).r, land = textureLod(tLand, uv, lodRel).r;
    float la = lat * D, lo = lon * D;
    float up = dot(vec3(cos(la) * cos(lo), cos(la) * sin(lo), sin(la)), sun), dayK = smoothstep(-.16, .10, up);
    float depth = clamp(dot(day, vec3(.2, .4, .9)) * 3.2, 0., 1.), hill = rel - .70;
    vec3 dd = pow(day, vec3(.92)) * 1.25 * (.55 + .45 * smoothstep(0., .5, up)); dd += land * hill * .10;
    vec3 nn = mix(vec3(.004, .010, .026) + depth * vec3(.0, .010, .03), vec3(.012, .017, .032) + hill * .02, land) + lights * vec3(1.5, 1.02, .52) * 3.4;
    c = mix(nn, dd, dayK); c += exp(-pow((up + .03) * 16., 2.)) * vec3(.030, .012, .006);
    if (how.y > 0.) { float s = texture(tHeat, uv).r; vec3 h = pow(heat(s), vec3(2.0)); c = mix(c, h * (.55 + .5 * land + hill), smoothstep(.05, .45, s) * .62); }
  }
  // laid back: air over the far edge, and the stars
  vec3 air = vec3(.10, .36, .95);
  vec3 dir = normalize(vec3(a, cam.z + b * cam.w, -down));
  if (hit) { float edge = smoothstep(95., 178., m); c = mix(c, air * .50, how.x * edge * edge * smoothstep(1., .6, -dir.z)); }
  else if (how.x > 0.) {
    float te = (178. - (mid.y - cam.y * cam.z)) / max(dir.y, 1e-4), hh = max(cam.y * cam.w + dir.z * te, 0.);
    vec2 q = floor(gl_FragCoord.xy / dp * 1.6);
    c += how.x * (step(.9965, hash(q)) * vec3(.55, .6, .7) * hash(q + 7.) * smoothstep(6., 30., hh) + air * (.34 * exp(-hh / 5.) + .16 * exp(-hh / 22.)));
  }
  c = pow(max(c, 0.), vec3(1. / 2.2)); c += (hash(gl_FragCoord.xy) - .5) / 255.;
  o = vec4(c, 1.);
}"""

        // a border's piece: two places, made a thin band on the screen; how = half its width, its alpha
        const val LINE_V = HEAD + CAM + """
layout(location = 0) in vec4 ab; uniform float turn; uniform vec2 how; out float across;
vec3 at(vec2 g) { vec2 q = vec2(g.x + turn - mid.x, g.y - mid.y); float dep = cam.y + q.y * cam.z; return vec3(cam.x * q.x, cam.x * q.y * cam.w, dep); }
void main() {
  vec3 a = at(ab.xy), b = at(ab.zw); float near = cam.y * .06;
  if (a.z < near && b.z < near) { gl_Position = vec4(2., 2., 2., 1.); across = 0.; return; }
  if (a.z < near) a = mix(b, a, (b.z - near) / (b.z - a.z)); else if (b.z < near) b = mix(a, b, (a.z - near) / (a.z - b.z));
  vec2 p = a.xy / a.z, q = b.xy / b.z, e = q - p; float l = max(length(e), 1e-4); e /= l;
  float side = (gl_VertexID & 1) == 0 ? -1. : 1.; across = side * (how.x + 1.);
  vec2 s = ((gl_VertexID & 2) == 0 ? p : q) + vec2(-e.y, e.x) * across;
  gl_Position = vec4(s / (res * .5), 0., 1.);
}"""
        const val LINE_F = HEAD + "in float across; uniform vec2 how; out vec4 o; void main() { o = vec4(clamp(how.x + .5 - abs(across), 0., 1.) * how.y); }"

        const val OVER_V = HEAD + """
layout(location = 0) in vec4 p; layout(location = 1) in vec4 col; layout(location = 2) in vec2 how;
uniform vec2 res; out vec2 q; out vec4 c; flat out vec2 k;
void main() { q = p.zw; c = col; k = how; gl_Position = vec4(p.x / res.x * 2. - 1., 1. - p.y / res.y * 2., 0., 1.); }"""
        const val OVER_F = HEAD + """
in vec2 q; in vec4 c; flat in vec2 k; uniform sampler2D t; uniform float lineW; out vec4 o;
void main() {
  int kind = int(k.x + .5); float r = length(q), f;
  vec4 tx = texture(t, q);
  if (kind == 4) { o = tx * c; return; }
  if (kind == 0) f = clamp(k.y + .5 - abs(q.x), 0., 1.);
  else if (kind == 1) { f = max(1. - r, 0.); f = f * f * (.6 + .4 * f); }
  else if (kind == 2) f = clamp(k.y + .5 - r, 0., 1.);
  else if (kind == 3) f = clamp(lineW + .5 - abs(r - k.y), 0., 1.);
  else { float x = abs(q.x) / k.y; f = clamp(k.y + .5 - abs(q.x), 0., 1.) + .30 * exp(-x * x / 6.) * (1. - smoothstep(5.5, 7., x)); }
  o = c * f;
}"""
    }
}
