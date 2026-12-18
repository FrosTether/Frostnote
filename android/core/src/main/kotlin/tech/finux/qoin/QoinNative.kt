package tech.finux.qoin

/**
 * Rust core (apps/qoin-android). Every call blocks: run it off the main thread.
 * Failures throw IllegalStateException with a readable message.
 */
object QoinNative {
    init {
        System.loadLibrary("qoin_android")
    }

    /** One QDEV request, e.g. "status", "balance <addr>". */
    @JvmStatic external fun request(host: String, port: Int, cmd: String): String

    /** New ML-DSA-65 wallet at [path] (must not exist). Returns the 64-hex address. */
    @JvmStatic external fun walletCreate(path: String, password: String): String
    @JvmStatic external fun walletAddress(path: String, password: String): String
    /** Check [src] opens with [password], copy it to new file [dst]. Returns the address. */
    @JvmStatic external fun walletImport(src: String, dst: String, password: String): String
    /** Name bundle -> new wallet file. Returns "name.qoin.me ADDRESS". */
    @JvmStatic external fun bundleRestore(src: String, dst: String, password: String): String
    @JvmStatic external fun bundleBackup(host: String, port: Int, wallet: String, dst: String, password: String, name: String): String

    /** Weave signed QTST rounds until [stop]. Calls [listener] on the calling thread. */
    @JvmStatic external fun weave(host: String, port: Int, wallet: String, password: String, restMs: Long, listener: WeaveListener): String
    @JvmStatic external fun stop(): String
}

interface WeaveListener {
    fun onTick(partB: Boolean, sec: Int, solved: Boolean, hashes: Long, shares: Long)
    fun onLog(msg: String)
    fun onRound(height: Long, won: Boolean, msg: String)
}
