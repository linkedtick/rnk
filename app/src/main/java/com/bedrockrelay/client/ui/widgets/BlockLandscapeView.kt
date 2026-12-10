package com.bedrockrelay.client.ui.widgets

import android.animation.ValueAnimator
import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.graphics.Shader
import android.util.AttributeSet
import android.view.View
import android.view.animation.LinearInterpolator
import androidx.core.content.ContextCompat
import com.bedrockrelay.client.R
import com.bedrockrelay.client.settings.AppSettings
import kotlin.math.PI
import kotlin.math.sin
import kotlin.random.Random

/**
 * The dashboard banner: a procedurally drawn, Minecraft-inspired block
 * landscape with subtle motion (drifting stars, pulsing relay beacon,
 * floating particles). All geometry is precomputed; each frame only blits
 * cached rectangles and paths, so it stays cheap even on low-end devices.
 */
class BlockLandscapeView @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null,
    defStyleAttr: Int = 0
) : View(context, attrs, defStyleAttr) {

    private val density = resources.displayMetrics.density
    private val blockSize = 14f * density

    private var skyPaint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val hillFarPaint = Paint().apply { style = Paint.Style.FILL }
    private val hillMidPaint = Paint().apply { style = Paint.Style.FILL }
    private val grassPaint = Paint()
    private val grassDarkPaint = Paint()
    private val dirtPaint = Paint()
    private val stonePaint = Paint()
    private val stoneDarkPaint = Paint()
    private val waterPaint = Paint()
    private val trunkPaint = Paint()
    private val leavesPaint = Paint()
    private val starPaint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val particlePaint = Paint()
    private val towerPaint = Paint()
    private val arcPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = 2.4f * density
        strokeCap = Paint.Cap.ROUND
    }

    private val hillFarPath = Path()
    private val hillMidPath = Path()

    private data class Block(val x: Float, val y: Float, val type: Int)

    private data class Tree(val x: Float, val groundY: Float)

    private data class Particle(var x: Float, var y: Float, val size: Float, val speed: Float)

    private val blocks = ArrayList<Block>(256)
    private val trees = ArrayList<Tree>(4)
    private val stars = ArrayList<Pair<Float, Float>>(36)
    private val particles = ArrayList<Particle>(16)

    private var towerX = 0f
    private var towerBaseY = 0f
    private var waterTopY = 0f
    private var widthPx = 0
    private var heightPx = 0

    private var phase = 0f
    private var animator: ValueAnimator? = null
    private var animateMotion = true

    init {
        starPaint.color = ContextCompat.getColor(context, R.color.banner_star)
        particlePaint.color = Color.parseColor("#8FB3FF")
        hillFarPaint.color = ContextCompat.getColor(context, R.color.banner_hill_far)
        hillMidPaint.color = ContextCompat.getColor(context, R.color.banner_hill_mid)
        grassPaint.color = ContextCompat.getColor(context, R.color.banner_grass)
        grassDarkPaint.color = ContextCompat.getColor(context, R.color.banner_grass_dark)
        dirtPaint.color = ContextCompat.getColor(context, R.color.banner_dirt)
        stonePaint.color = ContextCompat.getColor(context, R.color.banner_stone)
        stoneDarkPaint.color = ContextCompat.getColor(context, R.color.banner_stone_dark)
        waterPaint.color = ContextCompat.getColor(context, R.color.banner_water)
        trunkPaint.color = ContextCompat.getColor(context, R.color.banner_tree_trunk)
        leavesPaint.color = ContextCompat.getColor(context, R.color.banner_tree_leaves)
        towerPaint.color = ContextCompat.getColor(context, R.color.surface_high)
        arcPaint.color = ContextCompat.getColor(context, R.color.accent_blue)
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        animateMotion = !AppSettings.settings.value.reduceAnimations
        if (animateMotion) {
            animator = ValueAnimator.ofFloat(0f, 1f).apply {
                duration = 14_000L
                repeatCount = ValueAnimator.INFINITE
                interpolator = LinearInterpolator()
                addUpdateListener {
                    phase = it.animatedValue as Float
                    invalidate()
                }
                start()
            }
        } else {
            phase = 0f
            invalidate()
        }
    }

    override fun onDetachedFromWindow() {
        animator?.cancel()
        animator = null
        super.onDetachedFromWindow()
    }

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        super.onSizeChanged(w, h, oldw, oldh)
        widthPx = w
        heightPx = h
        if (w == 0 || h == 0) return
        buildScene()
    }

    private fun buildScene() {
        val random = Random(2225) // deterministic scene: protocol 2225
        skyPaint.shader = LinearGradient(
            0f, 0f, 0f, heightPx.toFloat(),
            ContextCompat.getColor(context, R.color.banner_sky_top),
            ContextCompat.getColor(context, R.color.banner_sky_bottom),
            Shader.TileMode.CLAMP
        )

        stars.clear()
        repeat(34) {
            val sx = random.nextFloat() * widthPx
            val sy = random.nextFloat() * heightPx * 0.55f
            stars.add(sx to sy)
        }

        // Rolling far/mid hills.
        hillFarPath.reset()
        hillFarPath.moveTo(0f, heightPx.toFloat())
        var y = heightPx * 0.62f
        var x = 0f
        while (x <= widthPx) {
            hillFarPath.lineTo(x, y)
            y += (random.nextFloat() - 0.5f) * heightPx * 0.10f
            y = y.coerceIn(heightPx * 0.48f, heightPx * 0.72f)
            x += blockSize * 3f
        }
        hillFarPath.lineTo(widthPx.toFloat(), heightPx.toFloat())
        hillFarPath.close()

        hillMidPath.reset()
        hillMidPath.moveTo(0f, heightPx.toFloat())
        y = heightPx * 0.76f
        x = 0f
        while (x <= widthPx) {
            hillMidPath.lineTo(x, y)
            y += (random.nextFloat() - 0.45f) * heightPx * 0.09f
            y = y.coerceIn(heightPx * 0.62f, heightPx * 0.86f)
            x += blockSize * 2.4f
        }
        hillMidPath.lineTo(widthPx.toFloat(), heightPx.toFloat())
        hillMidPath.close()

        // Block terrain columns.
        blocks.clear()
        val columns = (widthPx / blockSize).toInt() + 2
        val groundBase = (heightPx * 0.80f)
        var lakeStart = (columns * 0.42f).toInt()
        var lakeEnd = (columns * 0.58f).toInt()
        waterTopY = groundBase - blockSize * 1.1f

        for (col in 0 until columns) {
            val jitter = ((random.nextInt(3) - 1) * blockSize * 0.5f)
            val surfaceY = groundBase + jitter
            val inLake = col in lakeStart..lakeEnd
            if (inLake) {
                // Water column with a stone bed.
                blocks.add(Block(col * blockSize, waterTopY, TYPE_WATER))
                blocks.add(Block(col * blockSize, waterTopY + blockSize, TYPE_WATER))
                blocks.add(Block(col * blockSize, waterTopY + blockSize * 2, TYPE_STONE_DARK))
                continue
            }
            blocks.add(Block(col * blockSize, surfaceY, if (random.nextBoolean()) TYPE_GRASS else TYPE_GRASS_DARK))
            blocks.add(Block(col * blockSize, surfaceY + blockSize, TYPE_DIRT))
            blocks.add(Block(col * blockSize, surfaceY + blockSize * 2, TYPE_STONE))
            blocks.add(Block(col * blockSize, surfaceY + blockSize * 3, TYPE_STONE_DARK))
        }

        // Trees on stable ground.
        trees.clear()
        val treeCols = listOf((columns * 0.16f).toInt(), (columns * 0.30f).toInt(), (columns * 0.82f).toInt())
        for (tc in treeCols) {
            if (tc in lakeStart..lakeEnd) continue
            val jitter = ((tc % 3) - 1) * blockSize * 0.5f
            trees.add(Tree(tc * blockSize, groundBase + jitter))
        }

        // Relay beacon tower on the right.
        towerX = widthPx * 0.72f
        towerBaseY = groundBase + blockSize

        particles.clear()
        repeat(14) {
            particles.add(
                Particle(
                    x = random.nextFloat() * widthPx,
                    y = random.nextFloat() * heightPx,
                    size = (1.5f + random.nextFloat() * 2f) * density,
                    speed = 0.15f + random.nextFloat() * 0.35f
                )
            )
        }
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        if (widthPx == 0 || heightPx == 0) return

        canvas.drawRect(0f, 0f, widthPx.toFloat(), heightPx.toFloat(), skyPaint)

        // Twinkling stars / pixels.
        for (i in stars.indices) {
            val (sx, sy) = stars[i]
            val twinkle = if (animateMotion) {
                0.35f + 0.65f * ((sin(phase * 2.0 * PI + i).toFloat() + 1f) / 2f)
            } else {
                0.7f
            }
            starPaint.alpha = (twinkle * 220).toInt()
            val r = (1.4f + (i % 3) * 0.5f) * density
            canvas.drawCircle(sx, sy, r, starPaint)
        }

        canvas.drawPath(hillFarPath, hillFarPaint)
        canvas.drawPath(hillMidPath, hillMidPaint)

        // Block terrain.
        for (block in blocks) {
            val paint = when (block.type) {
                TYPE_GRASS -> grassPaint
                TYPE_GRASS_DARK -> grassDarkPaint
                TYPE_DIRT -> dirtPaint
                TYPE_STONE -> stonePaint
                TYPE_STONE_DARK -> stoneDarkPaint
                else -> waterPaint
            }
            canvas.drawRect(block.x, block.y, block.x + blockSize, block.y + blockSize, paint)
        }

        // Trees.
        for (tree in trees) {
            val trunkTop = tree.groundY - blockSize * 2.2f
            canvas.drawRect(
                tree.x + blockSize * 0.35f, trunkTop,
                tree.x + blockSize * 0.85f, tree.groundY, trunkPaint
            )
            val leaf = blockSize * 0.75f
            canvas.drawRect(
                tree.x - leaf * 0.5f, trunkTop - leaf,
                tree.x + blockSize * 1.2f + leaf * 0.5f, trunkTop + leaf * 0.6f, leavesPaint
            )
        }

        // Relay beacon: stacked blocks + pulsing signal arcs.
        val towerW = blockSize * 1.6f
        val towerH = blockSize * 5f
        val towerTop = towerBaseY - towerH
        canvas.drawRect(towerX, towerTop + towerH * 0.35f, towerX + towerW, towerBaseY, towerPaint)
        canvas.drawRect(
            towerX + towerW * 0.3f, towerTop - blockSize * 0.4f,
            towerX + towerW * 0.7f, towerTop + blockSize * 0.6f, grassPaint
        )
        val pulse = if (animateMotion) {
            (sin(phase * 2.0 * PI).toFloat() + 1f) / 2f
        } else {
            0.8f
        }
        arcPaint.alpha = (90 + pulse * 165).toInt()
        val cx = towerX + towerW / 2f
        val cy = towerTop - blockSize * 0.6f
        canvas.drawArc(
            RectF(cx - blockSize * 1.6f, cy - blockSize * 1.4f, cx + blockSize * 1.6f, cy + blockSize * 1.0f),
            210f, 120f, false, arcPaint
        )
        arcPaint.alpha = (50 + pulse * 130).toInt()
        canvas.drawArc(
            RectF(cx - blockSize * 2.6f, cy - blockSize * 2.3f, cx + blockSize * 2.6f, cy + blockSize * 1.8f),
            218f, 104f, false, arcPaint
        )

        // Floating particles (slow drift, wraps around).
        particlePaint.alpha = 120
        for (particle in particles) {
            var py = particle.y
            if (animateMotion) {
                py -= particle.speed * density * 1.6f
                if (py < -10f) py = heightPx + 10f
                particle.y = py
            }
            canvas.drawRect(particle.x, py, particle.x + particle.size, py + particle.size, particlePaint)
        }
    }

    private companion object {
        const val TYPE_GRASS = 0
        const val TYPE_GRASS_DARK = 1
        const val TYPE_DIRT = 2
        const val TYPE_STONE = 3
        const val TYPE_STONE_DARK = 4
        const val TYPE_WATER = 5
    }
}
