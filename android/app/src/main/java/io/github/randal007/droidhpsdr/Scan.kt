// droidHPSDR - GPL v3 or later.
package io.github.randal007.droidhpsdr

import android.content.Context
import com.google.mlkit.vision.barcode.common.Barcode
import com.google.mlkit.vision.codescanner.GmsBarcodeScannerOptions
import com.google.mlkit.vision.codescanner.GmsBarcodeScanning

/**
 * Pairing by code (remote 2c2, picture B4): Google's code scanner (Play services; Randal agreed 2026-12-13)
 * reads the QR code `droidhpsdr-server --show-key` shows. Google draws the camera screen, so the app needs
 * no camera permission. Phones without Play services type the address and key instead.
 */
object Scan {
    fun start(ctx: Context) {
        val opts = GmsBarcodeScannerOptions.Builder().setBarcodeFormats(Barcode.FORMAT_QR_CODE).build()
        GmsBarcodeScanning.getClient(ctx, opts).startScan()
            .addOnSuccessListener { b ->
                Remote.msg.value = if (Remote.setFromCode(b.rawValue ?: "")) {
                    Remote.Msg(Remote.Tone.GREEN, "Paired with the shack PC", "tap Connect")
                } else {
                    Remote.Msg(Remote.Tone.RED, "That isn't a DroidHPSDR server's code", "on the PC: droidhpsdr-server --show-key")
                }
            }
            .addOnFailureListener {
                Remote.msg.value = Remote.Msg(Remote.Tone.RED, "Scanning didn't work",
                    (it.message ?: "") + ". The first time, Google may still be fetching the scanner: try again, or type the key.")
            }
    }
}
