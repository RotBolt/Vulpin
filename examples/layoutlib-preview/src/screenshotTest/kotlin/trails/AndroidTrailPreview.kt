package trails

import androidx.compose.runtime.Composable
import androidx.compose.ui.tooling.preview.Preview
import com.android.tools.screenshot.PreviewTest

@PreviewTest
@Preview(name = "Trail card", widthDp = 320, heightDp = 152, showBackground = true)
@Composable
fun AndroidTrailPreview() = AndroidTrailCard()
