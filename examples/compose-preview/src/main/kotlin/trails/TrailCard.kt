package trails

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.MaterialTheme
import androidx.compose.material.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

@Composable
fun TrailCard() {
    MaterialTheme {
        Column(
            modifier = Modifier.fillMaxSize()
                .background(Color(0xFFE7F0E4), RoundedCornerShape(24.dp))
                .padding(28.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Text("WEEKEND WALK", color = Color(0xFF346654), fontSize = 13.sp, fontWeight = FontWeight.Bold)
            Text("Mirror Lake", color = Color(0xFF153E33), fontSize = 32.sp, fontWeight = FontWeight.Bold)
            Text("3 km loop · Easy", color = Color(0xFF346654), fontSize = 17.sp)
            Text("A quiet path through the cedars.", color = Color(0xFF23453B), fontSize = 15.sp)
        }
    }
}

fun previewContent(): @Composable () -> Unit = { TrailCard() }
