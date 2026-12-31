package trails

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.material.MaterialTheme
import androidx.compose.material.Surface
import androidx.compose.material.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp

@Composable
fun AndroidTrailCard() {
    MaterialTheme {
        Surface(color = Color(0xFFE6F1E5), contentColor = Color(0xFF163E33)) {
            Column(
                modifier = Modifier.padding(24.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Text("ANDROID TRAILS", style = MaterialTheme.typography.overline)
                Text(stringResource(R.string.trail_title), style = MaterialTheme.typography.h4)
                Text(stringResource(R.string.trail_details), style = MaterialTheme.typography.body1)
            }
        }
    }
}
