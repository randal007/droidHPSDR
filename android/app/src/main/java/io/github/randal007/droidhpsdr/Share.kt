// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.Context
import android.content.Intent
import androidx.core.content.FileProvider
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.IOException
import java.io.InputStream

/** Hands a copy of a file to the app you pick (email, messages, ...). mime: "image/png", "audio/mp4". false: it couldn't be copied. */
internal fun shareFile(ctx: Context, f: File, mime: String, name: String = f.name): Boolean = try {
    val dir = File(ctx.cacheDir, "shared").apply { mkdirs() }
    dir.listFiles()?.filter { System.currentTimeMillis() - it.lastModified() > 86_400_000 }?.forEach { it.delete() }      // yesterday's
    val to = f.copyTo(File(dir, name), overwrite = true)
    val uri = FileProvider.getUriForFile(ctx, "${ctx.packageName}.files", to)
    ctx.startActivity(Intent.createChooser(Intent(Intent.ACTION_SEND).setType(mime).putExtra(Intent.EXTRA_STREAM, uri).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION).also { it.clipData = ClipData.newRawUri(name, uri) }, null))
    true
} catch (_: IOException) { false } catch (_: ActivityNotFoundException) { false }

/** At most [max] bytes. InputStream.readNBytes(int) only came with Android 13. */
internal fun InputStream.readUpTo(max: Int): ByteArray {
    val out = ByteArrayOutputStream()
    val b = ByteArray(65536)
    while (out.size() < max) {
        val n = read(b, 0, minOf(b.size, max - out.size()))
        if (n < 0) break
        out.write(b, 0, n)
    }
    return out.toByteArray()
}
