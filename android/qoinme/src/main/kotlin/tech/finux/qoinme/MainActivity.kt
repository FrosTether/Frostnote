package tech.finux.qoinme

import android.app.Activity
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.widget.LinearLayout
import android.widget.TextView
import tech.finux.qoin.*
import java.io.File

/**
 * Qoin.me: the QTST v3 wallet. It keeps one encrypted ML-DSA-65 wallet (QoinLocker's
 * file format) in app storage, shows its address and balance from the node, looks up
 * name.qoin.me handles, and exports the wallet or hands it to QoinWeaver.
 */
class MainActivity : Activity() {
    private lateinit var store: Store
    private lateinit var root: LinearLayout
    private var balance: TextView? = null
    private var coins: TextView? = null
    private var handle: TextView? = null
    private var node: TextView? = null
    private var pendingExport: (Uri) -> Unit = {}

    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        store = Store(this)
        root = page()
        render()
    }

    private fun render() {
        root.removeAllViews()
        root.header("Qoin.me", "Wallet for the QTST v3 test network. QTST coins have no value.")
        if (!store.hasWallet) noWallet() else haveWallet()
        nodeCard()
    }

    private fun noWallet() {
        root.card("Get started") {
            label("There is no wallet on this phone yet. The wallet file is encrypted with your password. " +
                "Nobody can reset that password, so write it down.", Palette.text)
            button("Create a new wallet", primary = true) { create() }
            button("Import a wallet file") { pick(REQ_IMPORT) }
            button("Restore a name backup (.bundle)") { pick(REQ_BUNDLE) }
        }
    }

    private fun haveWallet() {
        val addr = store.address
        root.card("Your address") {
            if (addr == null) {
                label("Unlock once to show the address.", Palette.text)
                button("Unlock", primary = true) { unlock() }
            } else {
                mono(addr, 14f)
                handle = label("Name: …")
                row("Copy" to { copy("Qoin address", addr) }, "Share" to { share(addr) })
            }
        }
        if (addr != null) root.card("Balance") {
            balance = label("…", Palette.text, 18f)
            coins = mono("", 12f)
            button("Refresh") { refresh() }
        }
        root.card("Names") {
            val name = input("name.qoin.me")
            val out = mono("", 12f)
            button("Look up") {
                val n = name.text.toString().trim().lowercase().let { if (it.contains('.')) it else "$it.qoin.me" }
                work("Looking up $n", { store.request("resolve $n") }) { r ->
                    out.text = r.fold({ "$n\n$it" }, { "$n: ${it.text()}" })
                }
            }
            if (addr != null) button("Back up wallet under a name…") { backupNamed() }
        }
        root.card("Wallet file") {
            label("The exported file is still encrypted with your password.")
            button("Send to QoinWeaver") { sendToWeaver() }
            button("Export encrypted copy") {
                pendingExport = { uri -> store.copyOut(store.wallet, uri); toast("Exported") }
                save("my.wallet")
            }
            button("Remove from this phone…") { remove() }
        }
        if (addr != null) refresh()
    }

    private fun nodeCard() {
        root.card("Node") {
            node = label("${store.host}:${store.port}")
            val host = input("Host", store.host)
            val port = input("Port", store.port.toString(), number = true)
            button("Save and check") {
                store.host = host.text.toString().ifBlank { DEFAULT_HOST }
                store.port = port.text.toString().toIntOrNull()?.takeIf { it in 1..65535 } ?: DEFAULT_PORT
                checkNode()
            }
        }
        checkNode()
    }

    private fun checkNode() {
        val n = node ?: return
        n.text = "${store.host}:${store.port} …"
        Thread {
            val r = runCatching { store.request("status").split(" ") }
            runOnUiThread {
                n.text = r.fold({ f ->
                    if (f.size >= 7) "${f[0]} · next block ${f[2]} · ${f[6]} blocks stored\n${store.host}:${store.port}"
                    else f.joinToString(" ")
                }, { "Cannot reach ${store.host}:${store.port}\n${it.text()}" })
                n.setTextColor(if (r.isSuccess) Palette.good else Palette.bad)
            }
        }.start()
    }

    private fun refresh() {
        val addr = store.address ?: return
        balance?.text = "…"
        Thread {
            val bal = runCatching { store.request("balance $addr") }
            val utxo = runCatching { store.request("coins $addr") }
            val name = runCatching { store.request("handle $addr") }
            runOnUiThread {
                balance?.text = bal.fold({ it.replace("available=", "Available ").replace(" immature=", "\nMaturing ") }) { it.text() }
                coins?.text = utxo.getOrNull()?.lines()?.drop(1)?.joinToString("\n") { row ->
                    val c = row.split(" ")
                    if (c.size == 3) "${short(c[0])}  ${atoms(c[1])}  unlocks at ${c[2]}" else row
                }?.ifEmpty { "No coins yet" } ?: ""
                handle?.text = "Name: " + (name.getOrNull()?.takeIf { it != "-" } ?: "none")
            }
        }.start()
    }

    private fun atoms(a: String): String {
        val v = a.toLongOrNull() ?: return a
        return "%d.%08d".format(v / 100_000_000, v % 100_000_000)
    }

    private fun create() = askPassword("New wallet", "12 or more characters. Write it down: it cannot be reset.", true) { p ->
        work("Creating wallet (ML-DSA-65)…", { QoinNative.walletCreate(store.wallet.path, p) }) { r ->
            r.onSuccess { store.address = it; render() }.onFailure { toast(it.text()) }
        }
    }

    private fun unlock() = askPassword("Unlock wallet", null, false) { p ->
        work("Unlocking…", { QoinNative.walletAddress(store.wallet.path, p) }) { r ->
            r.onSuccess { store.address = it; render() }.onFailure { toast(it.text()) }
        }
    }

    private fun backupNamed() {
        val box = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL; setPadding(dp(20), dp(8), dp(20), 0) }
        val name = box.input("yourname.qoin.me")
        dialog().setTitle("Name backup")
            .setMessage("Seals this wallet with its registered name into a .bundle file. The name must already resolve to this wallet.")
            .setView(box).setNegativeButton("Cancel", null)
            .setPositiveButton("Next") { _, _ ->
                val n = name.text.toString().trim().lowercase().let { if (it.contains('.')) it else "$it.qoin.me" }
                askPassword("Wallet password", null, false) { p ->
                    val tmp = File(cacheDir, "name.bundle").also { it.delete() }
                    work("Sealing backup…", {
                        QoinNative.bundleBackup(store.host, store.port, store.wallet.path, tmp.path, p, n)
                    }) { r ->
                        r.onSuccess {
                            pendingExport = { uri -> store.copyOut(tmp, uri); tmp.delete(); toast("Backup saved") }
                            save(n.substringBefore('.') + ".bundle")
                        }.onFailure { tmp.delete(); toast(it.text()) }
                    }
                }
            }.show()
    }

    private fun sendToWeaver() {
        val uri = Uri.parse("content://tech.finux.qoinme.wallet/my.wallet")
        val i = Intent(Intent.ACTION_SEND).apply {
            setPackage("tech.finux.qoinweaver")
            type = "application/octet-stream"
            putExtra(Intent.EXTRA_STREAM, uri)
            clipData = android.content.ClipData.newRawUri("wallet", uri)
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
        try {
            startActivity(i)
        } catch (e: Exception) {
            toast("Install QoinWeaver first")
        }
    }

    private fun remove() = dialog().setTitle("Remove wallet?")
        .setMessage("Only do this after exporting it. Without the file and its password, the coins are gone.")
        .setNegativeButton("Cancel", null)
        .setPositiveButton("Remove") { _, _ ->
            askPassword("Confirm with the password", null, false) { p ->
                work("Checking…", { QoinNative.walletAddress(store.wallet.path, p) }) { r ->
                    r.onSuccess { store.wallet.delete(); store.address = null; render() }.onFailure { toast(it.text()) }
                }
            }
        }.show()

    private fun share(addr: String) = startActivity(Intent.createChooser(
        Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, addr), "Share address"))

    private fun pick(req: Int) = startActivityForResult(
        Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("*/*"), req)

    private fun save(name: String) = startActivityForResult(
        Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE)
            .setType("application/octet-stream").putExtra(Intent.EXTRA_TITLE, name), REQ_SAVE)

    @Deprecated("Platform API; no AndroidX here")
    override fun onActivityResult(req: Int, res: Int, data: Intent?) {
        super.onActivityResult(req, res, data)
        val uri = data?.data
        if (res != RESULT_OK || uri == null) return
        when (req) {
            REQ_SAVE -> runCatching { pendingExport(uri) }.onFailure { toast(it.text()) }
            REQ_IMPORT -> askPassword("Wallet password", "The password this wallet file was made with.", false) { p ->
                work("Checking wallet…", { store.importWallet(store.copyIn(uri, "import.wallet"), p) }) { r ->
                    r.onSuccess { render() }.onFailure { toast(it.text()) }
                }
            }
            REQ_BUNDLE -> askPassword("Bundle password", null, false) { p ->
                work("Restoring…", {
                    val src = store.copyIn(uri, "import.bundle")
                    try {
                        check(!store.hasWallet) { "This app already has a wallet" }
                        store.wallet.delete()
                        QoinNative.bundleRestore(src.path, store.wallet.path, p)
                    } finally { src.delete() }
                }) { r ->
                    r.onSuccess {
                        store.address = it.substringAfter(' ')
                        toast("Restored ${it.substringBefore(' ')}")
                        render()
                    }.onFailure { toast(it.text()) }
                }
            }
        }
    }

    companion object {
        const val REQ_IMPORT = 1
        const val REQ_BUNDLE = 2
        const val REQ_SAVE = 3
    }
}
