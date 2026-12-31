package trails

import androidx.compose.ui.renderComposeScene
import java.nio.file.Files
import java.nio.file.Path
import org.jetbrains.skia.EncodedImageFormat
import kotlin.system.measureTimeMillis

fun main(args: Array<String>) {
    val output = Path.of(args.single()).toAbsolutePath()
    Files.createDirectories(output.parent)
    val elapsed = measureTimeMillis {
        renderComposeScene(width = 480, height = 238) { TrailCard() }.use { image ->
            checkNotNull(image.encodeToData(EncodedImageFormat.PNG)).use {
                Files.write(output, it.bytes)
            }
        }
    }
    println("Compose frame rendered and encoded in ${elapsed} ms")
}
