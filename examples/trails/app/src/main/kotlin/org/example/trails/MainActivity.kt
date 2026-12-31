package org.example.trails

import android.app.Activity
import android.graphics.Color
import android.graphics.Typeface
import android.os.Bundle
import android.widget.LinearLayout
import android.widget.TextView
import trails.platformLabel
import trails.shortTrail
import trails.trailLabel

class MainActivity : Activity() {
    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        val list = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(52, 180, 52, 72)
            setBackgroundColor(Color.rgb(240, 246, 240))
        }
        fun line(text: String, size: Float, bold: Boolean = false) {
            list.addView(TextView(this).apply {
                this.text = text
                textSize = size
                setTextColor(Color.rgb(22, 71, 61))
                if (bold) setTypeface(typeface, Typeface.BOLD)
            })
        }
        line("TRAILS    /    " + edition.uppercase(), 14f, true)
        line("Explore nearby", 32f, true)
        line(platformLabel(), 14f)
        for (trail in routes) {
            line("", 22f)
            line(trailLabel(trail), 20f, true)
            line(if (shortTrail(trail)) "Short walk" else "Day hike", 15f)
        }
        setContentView(list)
    }
}
