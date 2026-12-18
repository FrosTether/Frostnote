package tech.finux.qoin

import android.app.Activity
import android.app.AlertDialog
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.os.Build
import android.text.InputType
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.WindowInsets
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast

/** Small programmatic UI kit shared by Qoin.me and QoinWeaver (no AndroidX). */
object Palette {
    val bg = Color.parseColor("#0B1220")
    val card = Color.parseColor("#131C2E")
    val line = Color.parseColor("#22304A")
    val ice = Color.parseColor("#7DD3FC")
    val text = Color.parseColor("#E6EDF7")
    val muted = Color.parseColor("#8A9BB5")
    val good = Color.parseColor("#4ADE80")
    val bad = Color.parseColor("#F87171")
}

fun Context.dp(v: Int): Int =
    TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, v.toFloat(), resources.displayMetrics).toInt()

private fun rounded(color: Int, radius: Float, stroke: Int? = null, ctx: Context) =
    GradientDrawable().apply {
        setColor(color)
        cornerRadius = radius
        if (stroke != null) setStroke(ctx.dp(1), stroke)
    }

/** A scrolling dark page that keeps clear of the status and navigation bars. */
fun Activity.page(): LinearLayout {
    window.statusBarColor = Palette.bg
    window.navigationBarColor = Palette.bg
    val col = LinearLayout(this).apply {
        orientation = LinearLayout.VERTICAL
        setPadding(dp(16), dp(16), dp(16), dp(24))
    }
    val scroll = ScrollView(this).apply {
        setBackgroundColor(Palette.bg)
        isFillViewport = true
        addView(col)
    }
    scroll.setOnApplyWindowInsetsListener { v, insets ->
        if (Build.VERSION.SDK_INT >= 30) {
            val b = insets.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.ime())
            v.setPadding(b.left, b.top, b.right, b.bottom)
        } else {
            @Suppress("DEPRECATION")
            v.setPadding(insets.systemWindowInsetLeft, insets.systemWindowInsetTop,
                insets.systemWindowInsetRight, insets.systemWindowInsetBottom)
        }
        insets
    }
    setContentView(scroll)
    return col
}

fun LinearLayout.header(title: String, subtitle: String) {
    addView(TextView(context).apply {
        text = title
        setTextColor(Palette.text)
        textSize = 28f
        typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
    })
    addView(TextView(context).apply {
        text = subtitle
        setTextColor(Palette.muted)
        textSize = 13f
        setPadding(0, context.dp(2), 0, context.dp(12))
    })
}

fun LinearLayout.card(title: String? = null, body: LinearLayout.() -> Unit): LinearLayout {
    val c = LinearLayout(context).apply {
        orientation = LinearLayout.VERTICAL
        background = rounded(Palette.card, context.dp(14).toFloat(), Palette.line, context)
        setPadding(context.dp(16), context.dp(14), context.dp(16), context.dp(14))
        layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
            .apply { bottomMargin = context.dp(12) }
    }
    if (title != null) c.addView(TextView(context).apply {
        text = title.uppercase()
        setTextColor(Palette.ice)
        textSize = 12f
        letterSpacing = 0.08f
        setPadding(0, 0, 0, context.dp(8))
    })
    c.body()
    addView(c)
    return c
}

fun LinearLayout.label(s: String, color: Int = Palette.muted, size: Float = 14f): TextView =
    TextView(context).apply {
        text = s
        setTextColor(color)
        textSize = size
        setPadding(0, context.dp(2), 0, context.dp(2))
    }.also { addView(it) }

fun LinearLayout.mono(s: String, size: Float = 13f): TextView =
    TextView(context).apply {
        text = s
        setTextColor(Palette.text)
        textSize = size
        typeface = Typeface.MONOSPACE
        setTextIsSelectable(true)
        setPadding(0, context.dp(2), 0, context.dp(4))
    }.also { addView(it) }

fun LinearLayout.button(s: String, primary: Boolean = false, onClick: () -> Unit): Button =
    Button(context).apply {
        text = s
        isAllCaps = false
        textSize = 15f
        setTextColor(if (primary) Palette.bg else Palette.text)
        background = rounded(if (primary) Palette.ice else Palette.line, context.dp(10).toFloat(), null, context)
        stateListAnimator = null
        layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, context.dp(46))
            .apply { topMargin = context.dp(8) }
        setOnClickListener { onClick() }
    }.also { addView(it) }

/** Buttons side by side. */
fun LinearLayout.row(vararg items: Pair<String, () -> Unit>) {
    val r = LinearLayout(context).apply { orientation = LinearLayout.HORIZONTAL }
    items.forEachIndexed { i, (s, f) ->
        r.button(s, false, f).layoutParams = LinearLayout.LayoutParams(0, context.dp(46), 1f).apply {
            topMargin = context.dp(8)
            if (i > 0) leftMargin = context.dp(8)
        }
    }
    addView(r)
}

fun LinearLayout.input(hint: String, value: String = "", password: Boolean = false, number: Boolean = false): EditText =
    EditText(context).apply {
        this.hint = hint
        setText(value)
        setTextColor(Palette.text)
        setHintTextColor(Palette.muted)
        textSize = 15f
        isSingleLine = true
        inputType = when {
            password -> InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
            number -> InputType.TYPE_CLASS_NUMBER
            else -> InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS or InputType.TYPE_TEXT_VARIATION_URI
        }
        background = rounded(Palette.bg, context.dp(8).toFloat(), Palette.line, context)
        setPadding(context.dp(12), context.dp(10), context.dp(12), context.dp(10))
        layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
            .apply { topMargin = context.dp(6) }
    }.also { addView(it) }

fun Activity.toast(s: String) = Toast.makeText(this, s, Toast.LENGTH_LONG).show()

fun Activity.copy(label: String, s: String) {
    (getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager).setPrimaryClip(ClipData.newPlainText(label, s))
    toast("Copied")
}

fun Activity.dialog(): AlertDialog.Builder = AlertDialog.Builder(this, android.R.style.Theme_DeviceDefault_Dialog_Alert)

/**
 * Ask for the wallet password. With [confirm], ask twice and require 12+ characters
 * (the Rust side enforces 12 bytes too).
 */
fun Activity.askPassword(title: String, message: String?, confirm: Boolean, done: (String) -> Unit) {
    val box = LinearLayout(this).apply {
        orientation = LinearLayout.VERTICAL
        setPadding(dp(20), dp(8), dp(20), 0)
    }
    val a = box.input("Wallet password", password = true)
    val b = if (confirm) box.input("Repeat password", password = true) else null
    val d = dialog().setTitle(title).setMessage(message).setView(box)
        .setPositiveButton("OK", null).setNegativeButton("Cancel", null).create()
    d.setOnShowListener {
        d.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener {
            val p = a.text.toString()
            when {
                p.toByteArray().size < 12 -> a.error = "Use 12 or more characters"
                b != null && b.text.toString() != p -> b.error = "Passwords differ"
                else -> {
                    d.dismiss()
                    done(p)
                }
            }
        }
    }
    d.show()
    a.requestFocus()
}

/** Run [task] on a background thread with a spinner dialog; deliver the result on the UI thread. */
fun <T> Activity.work(busy: String, task: () -> T, done: (Result<T>) -> Unit) {
    val spin = dialog().setMessage(busy).setCancelable(false).create()
    spin.show()
    nativeThread("qoin-work") {
        val r = runCatching(task)
        runOnUiThread {
            if (!isFinishing && !isDestroyed) {
                spin.dismiss()
                done(r)
            }
        }
    }.start()
}

/** ML-DSA-65 and RandomX use more stack than Android's default ~1 MB thread stack. */
fun nativeThread(name: String, body: () -> Unit) = Thread(null, body, name, 16L shl 20)

fun Throwable.text(): String = message ?: javaClass.simpleName

/** Two-column "key   value" line. */
fun LinearLayout.stat(key: String): TextView {
    val r = LinearLayout(context).apply {
        orientation = LinearLayout.HORIZONTAL
        setPadding(0, context.dp(3), 0, context.dp(3))
    }
    r.addView(TextView(context).apply {
        text = key
        setTextColor(Palette.muted)
        textSize = 14f
        layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
    })
    val v = TextView(context).apply {
        setTextColor(Palette.text)
        textSize = 15f
        typeface = Typeface.MONOSPACE
        gravity = Gravity.END
    }
    r.addView(v)
    addView(r)
    return v
}

fun View.show(on: Boolean) {
    visibility = if (on) View.VISIBLE else View.GONE
}
