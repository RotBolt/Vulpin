package trails

data class Trail(val name: String, val distanceKm: Int)

fun trailLabel(trail: Trail): String {
    val distance = trail.distanceKm
    return "${trail.name} · $distance km"
}

fun shortTrail(trail: Trail): Boolean = trail.distanceKm < 5
