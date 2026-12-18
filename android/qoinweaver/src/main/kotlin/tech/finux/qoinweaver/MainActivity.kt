package tech.finux.qoinweaver

import android.Manifest
import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.RadioButton
import android.widget.RadioGroup
import android.widget.TextView
import tech.finux.qoin.*

/**
 * QoinWeaver: weave QTST blocks on a remote node (rpc.finux.tech by default) with
 * this phone's CPU. Signs in with the wallet from Qoin.me, so rewards go to it.
 */
class MainActivity : Activity() {
    private lateinit var store: Store
    private lateinit var root: LinearLayout
    private var phase: TextView? = null
    private var bar: ProgressBar? = null
    private var stats = mutableMapOf<String, TextView>()
    private var go: android.widget.Button? = null
    private var logView: TextView? = null
    private var node: TextView? = null
    private val update: () -> Unit = { refreshLive() }

    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        store = Store(this)
        root = page()
        render()
        handleShare(intent)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handleShare(intent)
    }

    override fun onStart() {
        super.onStart()
        Weave.listen(update)
        refreshLive()
    }

    override fun onStop() {
        Weave.unlisten(update)
        super.onStop()
    }

    private fun render() {
        root.removeAllViews()
        stats.clear()
        root.header("QoinWeaver", "Weave QTST v3 blocks with this phone. Test network: coins have no value.")
        walletCard()
        if (store.hasWallet) weaveCard()
        nodeCard()
        root.card("Log") { logView = mono("", 11f) }
        root.card("Good to know") {
            label("• A round is 150 s of Part A (writing the wave), then 150 s of Part B (RandomX proof). " +
                "Whoever solves first gets the block.\n" +
                "• Shares are counted by the node, not paid: the whole reward goes to the solver.\n" +
                "• Part B keeps one CPU core busy. Weave while charging.")
        }
        refreshLive()
    }

    private fun walletCard() = root.card("Wallet") {
        val addr = store.address
        if (!store.hasWallet) {
            label("Rewards go to a Qoin.me wallet. Open Qoin.me and tap \"Send to QoinWeaver\", or import the file here.", Palette.text)
            button("Open Qoin.me", primary = true) {
                val i = packageManager.getLaunchIntentForPackage("tech.finux.qoinme")
                if (i != null) startActivity(i) else toast("Qoin.me is not installed")
            }
            button("Import wallet file") {
                startActivityForResult(Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("*/*"), REQ_IMPORT)
            }
            button("Create a separate weaving wallet") {
                askPassword("New wallet", "12 or more characters. It cannot be reset.", true) { p ->
                    work("Creating wallet…", { QoinNative.walletCreate(store.wallet.path, p) }) { r ->
                        r.onSuccess { store.address = it; render() }.onFailure { toast(it.text()) }
                    }
                }
            }
        } else {
            mono(addr ?: "(unlock on first start)", 13f)
            if (addr != null) row("Copy" to { copy("Qoin address", addr) }, "Replace…" to { replace() })
        }
    }

    private fun weaveCard() = root.card("Weave") {
        phase = label("Idle", Palette.text, 17f)
        bar = ProgressBar(context, null, android.R.attr.progressBarStyleHorizontal).apply {
            max = 300
            progressTintList = android.content.res.ColorStateList.valueOf(Palette.ice)
        }
        addView(bar)
        for (k in listOf("Block", "Hashes", "Hash rate", "Shares", "Blocks woven", "Rounds lost")) stats[k] = stat(k)
        val speeds = listOf("Full speed" to 0L, "Balanced" to 25L, "Cool" to 120L)
        val group = RadioGroup(context).apply { orientation = RadioGroup.HORIZONTAL }
        val prefs = getSharedPreferences("weaver", MODE_PRIVATE)
        speeds.forEachIndexed { i, (name, rest) ->
            group.addView(RadioButton(context).apply {
                id = 100 + i
                text = name
                setTextColor(Palette.text)
                isChecked = prefs.getLong("rest", 25L) == rest
                setOnClickListener { prefs.edit().putLong("rest", rest).apply() }
            })
        }
        addView(group)
        go = button("Start weaving", primary = true) { toggle() }
    }

    private fun nodeCard() = root.card("Node") {
        node = label("${store.host}:${store.port}")
        val host = input("Host", store.host)
        val port = input("Port", store.port.toString(), number = true)
        button("Save and check") {
            if (Weave.running) { toast("Stop weaving first"); return@button }
            store.host = host.text.toString().ifBlank { DEFAULT_HOST }
            store.port = port.text.toString().toIntOrNull()?.takeIf { it in 1..65535 } ?: DEFAULT_PORT
            checkNode()
        }
        checkNode()
    }

    private fun checkNode() {
        val n = node ?: return
        n.text = "${store.host}:${store.port} …"
        n.setTextColor(Palette.muted)
        Thread {
            val st = runCatching { store.request("status").split(" ") }
            val wv = runCatching { store.request("weavers").lineSequence().first() }
            runOnUiThread {
                n.text = st.fold({ f ->
                    val w = wv.getOrNull()?.removePrefix("WEAVERS ")?.let { " · $it weaving now" } ?: ""
                    "${f.getOrNull(0)} · next block ${f.getOrNull(2)}$w\n${store.host}:${store.port}"
                }, { "Cannot reach ${store.host}:${store.port}\n${it.text()}" })
                n.setTextColor(if (st.isSuccess) Palette.good else Palette.bad)
            }
        }.start()
    }

    private fun toggle() {
        if (Weave.running) {
            startService(Intent(this, WeaveService::class.java).setAction(WeaveService.STOP))
            return
        }
        if (Build.VERSION.SDK_INT >= 33 && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), REQ_NOTIFY)
            return
        }
        askPassword("Wallet password", "Unlocks the wallet to sign in to the node. It stays in memory only while weaving.", false) { p ->
            // Check the password here so a typo doesn't start a dead service.
            work("Unlocking…", { QoinNative.walletAddress(store.wallet.path, p) }) { r ->
                r.onSuccess { addr ->
                    if (store.address != addr) { store.address = addr; render() }
                    Weave.password = p
                    Weave.height = -1; Weave.hashes = 0; Weave.shares = 0; Weave.rate = 0.0
                    val rest = getSharedPreferences("weaver", MODE_PRIVATE).getLong("rest", 25L)
                    startForegroundService(Intent(this, WeaveService::class.java).putExtra(WeaveService.REST, rest))
                }.onFailure { toast(it.text()) }
            }
        }
    }

    override fun onRequestPermissionsResult(req: Int, perms: Array<out String>, res: IntArray) {
        super.onRequestPermissionsResult(req, perms, res)
        if (req == REQ_NOTIFY) toggle() // notifications are optional; the service runs either way
    }

    private fun refreshLive() {
        go?.text = if (Weave.running) "Stop" else "Start weaving"
        phase?.text = when {
            !Weave.running -> "Idle"
            Weave.height < 0 -> "Signing in…"
            !Weave.partB -> "Part A · writing the wave · ${Weave.sec} s"
            Weave.solved -> "Part B · solved, finishing the wave · ${Weave.sec} s"
            else -> "Part B · solving · ${Weave.sec} s"
        }
        bar?.progress = if (Weave.running && Weave.height >= 0) (if (Weave.partB) 150 else 0) + Weave.sec + 1 else 0
        stats["Block"]?.text = if (Weave.height >= 0) Weave.height.toString() else "–"
        stats["Hashes"]?.text = Weave.hashes.toString()
        stats["Hash rate"]?.text = "%.1f H/s".format(Weave.rate)
        stats["Shares"]?.text = Weave.shares.toString()
        stats["Blocks woven"]?.text = Weave.won.toString()
        stats["Rounds lost"]?.text = Weave.lost.toString()
        logView?.text = synchronized(Weave.log) { Weave.log.take(25).joinToString("\n") }
    }

    private fun replace() = dialog().setTitle("Replace wallet?")
        .setMessage("This removes the wallet copy in QoinWeaver only. Keep the original in Qoin.me or an exported file.")
        .setNegativeButton("Cancel", null)
        .setPositiveButton("Remove") { _, _ ->
            if (Weave.running) toast("Stop weaving first") else { store.wallet.delete(); store.address = null; render() }
        }.show()

    private fun handleShare(i: Intent?) {
        if (i?.action != Intent.ACTION_SEND) return
        @Suppress("DEPRECATION")
        val uri = (if (Build.VERSION.SDK_INT >= 33) i.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
            else i.getParcelableExtra(Intent.EXTRA_STREAM)) ?: return
        setIntent(Intent(this, MainActivity::class.java))
        importFrom(uri)
    }

    private fun importFrom(uri: Uri) {
        if (store.hasWallet) {
            toast("QoinWeaver already has a wallet. Use Replace first.")
            return
        }
        askPassword("Wallet password", "The same password as in Qoin.me.", false) { p ->
            work("Checking wallet…", { store.importWallet(store.copyIn(uri, "import.wallet"), p) }) { r ->
                r.onSuccess { toast("Wallet ready"); render() }.onFailure { toast(it.text()) }
            }
        }
    }

    @Deprecated("Platform API; no AndroidX here")
    override fun onActivityResult(req: Int, res: Int, data: Intent?) {
        super.onActivityResult(req, res, data)
        if (req == REQ_IMPORT && res == RESULT_OK) data?.data?.let { importFrom(it) }
    }

    companion object {
        const val REQ_IMPORT = 1
        const val REQ_NOTIFY = 2
    }
}
