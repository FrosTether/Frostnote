package tech.finux.qoinweaver

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager
import tech.finux.qoin.QoinNative
import tech.finux.qoin.Store
import tech.finux.qoin.WeaveListener
import tech.finux.qoin.nativeThread

/** Live weaving state, shared in-process between the service and the screen. */
object Weave {
    @Volatile var running = false
    var height = -1L
    var partB = false
    var sec = 0
    var solved = false
    var hashes = 0L
    var shares = 0L
    var won = 0
    var lost = 0
    var rate = 0.0
    val log = ArrayDeque<String>()
    /** Handed from the password dialog to the service, then cleared. */
    @Volatile var password: String? = null

    private val main = Handler(Looper.getMainLooper())
    private val listeners = mutableSetOf<() -> Unit>()
    fun listen(f: () -> Unit) { listeners += f }
    fun unlisten(f: () -> Unit) { listeners -= f }
    fun changed() = main.post { listeners.toList().forEach { it() } }

    fun add(line: String) = synchronized(log) {
        val t = java.text.SimpleDateFormat("HH:mm:ss", java.util.Locale.US).format(java.util.Date())
        log.addFirst("$t  $line")
        while (log.size > 60) log.removeLast()
    }
}

/**
 * Foreground service that runs the native weave loop (hello, job, Part A, seal,
 * Part B with shares, finish) on its own thread until the user stops it.
 */
class WeaveService : Service() {
    private var thread: Thread? = null
    private var lock: PowerManager.WakeLock? = null
    private var lastNote = 0L

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == STOP) {
            Weave.add("Stopping…")
            Weave.changed()
            QoinNative.stop()
            return START_NOT_STICKY
        }
        val password = Weave.password
        Weave.password = null
        startForegroundCompat(note("Starting…"))
        if (thread?.isAlive == true || password == null) {
            if (thread?.isAlive != true) stopSelf()
            return START_NOT_STICKY
        }
        val store = Store(this)
        val rest = intent?.getLongExtra(REST, 0L) ?: 0L
        lock = (getSystemService(Context.POWER_SERVICE) as PowerManager)
            .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "QoinWeaver:weave").apply { acquire() }
        Weave.running = true
        Weave.changed()
        thread = nativeThread("weave") {
            var last = Pair(System.nanoTime(), 0L)
            val l = object : WeaveListener {
                override fun onTick(partB: Boolean, sec: Int, solved: Boolean, hashes: Long, shares: Long) {
                    val now = System.nanoTime()
                    val dt = (now - last.first) / 1e9
                    if (dt >= 1.0 && hashes >= last.second) {
                        val r = (hashes - last.second) / dt
                        Weave.rate = if (partB && !solved) Weave.rate * 0.7 + r * 0.3 else Weave.rate
                        last = Pair(now, hashes)
                    }
                    Weave.partB = partB; Weave.sec = sec; Weave.solved = solved
                    Weave.hashes = hashes; Weave.shares = shares
                    Weave.changed()
                    if (now - lastNote > 5_000_000_000L) {
                        lastNote = now
                        notifyNow(status())
                    }
                }
                override fun onLog(msg: String) {
                    Weave.add(msg)
                    Regex("^Block (\\d+):").find(msg)?.let { Weave.height = it.groupValues[1].toLong() }
                    Weave.changed()
                }
                override fun onRound(height: Long, won: Boolean, msg: String) {
                    if (won) Weave.won++ else Weave.lost++
                    Weave.add(if (won) "Block $height woven: $msg" else "Block $height: $msg")
                    Weave.changed()
                    notifyNow(if (won) "Block $height woven" else status())
                }
            }
            try {
                val r = QoinNative.weave(store.host, store.port, store.wallet.path, password, rest, l)
                Weave.add(r)
            } catch (e: Throwable) {
                Weave.add("Stopped: ${e.message ?: e}")
            } finally {
                Weave.running = false
                Weave.changed()
                lock?.takeIf { it.isHeld }?.release()
                Handler(Looper.getMainLooper()).post {
                    stopForeground(STOP_FOREGROUND_REMOVE)
                    stopSelf()
                }
            }
        }
        thread!!.start()
        return START_NOT_STICKY
    }

    override fun onDestroy() {
        QoinNative.stop()
        lock?.takeIf { it.isHeld }?.release()
        super.onDestroy()
    }

    private fun status(): String = when {
        Weave.height < 0 -> "Getting a job…"
        !Weave.partB -> "Block ${Weave.height} · Part A ${Weave.sec}s/150"
        else -> "Block ${Weave.height} · Part B ${Weave.sec}s/150 · ${Weave.hashes} hashes · ${Weave.shares} shares" +
            if (Weave.solved) " · solved" else ""
    }

    private fun channel() {
        val nm = getSystemService(NotificationManager::class.java)
        nm.createNotificationChannel(NotificationChannel(CHANNEL, "Weaving", NotificationManager.IMPORTANCE_LOW))
    }

    private fun note(text: String): Notification {
        channel()
        val open = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        val stop = PendingIntent.getService(this, 1, Intent(this, WeaveService::class.java).setAction(STOP),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        return Notification.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_fg)
            .setContentTitle("QoinWeaver")
            .setContentText(text)
            .setContentIntent(open)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .addAction(Notification.Action.Builder(null, "Stop", stop).build())
            .build()
    }

    private fun notifyNow(text: String) =
        getSystemService(NotificationManager::class.java).notify(ID, note(text))

    private fun startForegroundCompat(n: Notification) {
        if (Build.VERSION.SDK_INT >= 34) startForeground(ID, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE)
        else startForeground(ID, n)
    }

    companion object {
        const val STOP = "tech.finux.qoinweaver.STOP"
        const val REST = "rest"
        private const val CHANNEL = "weave"
        private const val ID = 1
    }
}
