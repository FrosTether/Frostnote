package tech.finux.qoin

import android.content.Context
import android.net.Uri
import java.io.File

const val DEFAULT_HOST = "rpc.finux.tech"
const val DEFAULT_PORT = 18731

/** Node address and this app's wallet. The wallet is QoinLocker's encrypted 4096-byte file. */
class Store(private val ctx: Context) {
    private val prefs = ctx.getSharedPreferences("qoin", Context.MODE_PRIVATE)

    var host: String
        get() = prefs.getString("host", DEFAULT_HOST)!!
        set(v) = prefs.edit().putString("host", v.trim()).apply()
    var port: Int
        get() = prefs.getInt("port", DEFAULT_PORT)
        set(v) = prefs.edit().putInt("port", v).apply()

    val wallet: File get() = File(ctx.filesDir, "my.wallet")
    val hasWallet: Boolean get() = wallet.length() == 4096L

    /** Public address, cached so it can be shown without the password. */
    var address: String?
        get() = prefs.getString("address", null)?.takeIf { hasWallet }
        set(v) = prefs.edit().putString("address", v).apply()

    fun request(cmd: String): String = QoinNative.request(host, port, cmd)

    /** Copy a picked document into a private temp file (the Rust side needs a path). */
    fun copyIn(uri: Uri, name: String): File {
        val f = File(ctx.cacheDir, name)
        f.delete()
        ctx.contentResolver.openInputStream(uri).use { input ->
            requireNotNull(input) { "Cannot open that file" }
            f.outputStream().use { out -> input.copyTo(out, 4096); }
        }
        return f
    }

    fun copyOut(src: File, uri: Uri) {
        ctx.contentResolver.openOutputStream(uri, "wt").use { out ->
            requireNotNull(out) { "Cannot write there" }
            src.inputStream().use { it.copyTo(out) }
        }
    }

    /** Import a wallet file (verifies the password first). Returns the address. */
    fun importWallet(src: File, password: String): String {
        check(!hasWallet) { "This app already has a wallet" }
        wallet.delete()
        try {
            val a = QoinNative.walletImport(src.path, wallet.path, password)
            address = a
            return a
        } finally {
            src.delete()
        }
    }
}

/** "1a2b…9f0e" for tight spaces; the full address is shown elsewhere. */
fun short(addr: String) = if (addr.length > 16) addr.take(8) + "…" + addr.takeLast(8) else addr
