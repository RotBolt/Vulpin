package trails

import androidx.compose.runtime.Composable
import androidx.compose.ui.renderComposeScene
import java.net.URLClassLoader
import java.nio.file.Files
import java.nio.file.Path
import java.util.Timer
import java.util.TimerTask
import kotlin.system.measureTimeMillis
import org.jetbrains.kotlin.cli.common.ExitCode
import org.jetbrains.kotlin.cli.jvm.K2JVMCompiler
import org.jetbrains.skia.EncodedImageFormat

private fun render(source: Path, classpath: String, plugin: String): Boolean {
    val out = Files.createTempDirectory(Path.of("."), "classes-")
    try {
        val compiler = K2JVMCompiler()
        val compiled = compiler.exec(
            System.out, "-no-stdlib", "-no-reflect", "-jvm-target", "17",
            "-classpath", classpath, "-Xplugin=$plugin", "-d", out.toString(), source.toString(),
        )
        if (compiled != ExitCode.OK) return false
        // Release the previous preview's classes and scene after every frame.
        URLClassLoader(arrayOf(out.toUri().toURL()), compiler.javaClass.classLoader).use { loader ->
            val factory = loader.loadClass("trails.TrailCardKt").getMethod("previewContent")
            @Suppress("UNCHECKED_CAST")
            val content = factory.invoke(null) as @Composable () -> Unit
            renderComposeScene(width = 480, height = 238, content = content).use { image ->
                checkNotNull(image.encodeToData(EncodedImageFormat.PNG)).use { data ->
                    Files.write(Path.of("frame.png"), data.bytes)
                }
            }
        }
        return true
    } finally {
        out.toFile().deleteRecursively()
    }
}

fun main(args: Array<String>) {
    val classpath = args[0]
    val plugin = args[1]
    val timer = Timer(true)
    try {
        repeat(12) {
            val idle = object : TimerTask() {
                override fun run() = kotlin.system.exitProcess(0)
            }
            timer.schedule(idle, 45_000)
            val request = readlnOrNull()
            idle.cancel()
            timer.purge()
            if (request == null) return
            val source = Path.of("source").resolve(request).toAbsolutePath().normalize()
            require(source.parent == Path.of("source").toAbsolutePath().normalize())
            val success: Boolean
            val time = measureTimeMillis { success = render(source, classpath, plugin) }
            println("Compile and render took ${time} ms")
            println(if (success) "VULPIN_PREVIEW_OK" else "VULPIN_PREVIEW_FAILED")
            System.out.flush()
        }
    } finally {
        timer.cancel()
    }
}
