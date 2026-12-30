package trails

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class TrailTest {
    @Test fun labelIncludesDistance() {
        assertEquals("Mirror Lake · 3 km", trailLabel(Trail("Mirror Lake", 3)))
    }

    @Test fun shortTrailsEndBeforeFiveKilometres() {
        assertTrue(shortTrail(Trail("Lake", 4)))
        assertFalse(shortTrail(Trail("Ridge", 5)))
    }
}
