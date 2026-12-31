package trails

fun main() {
    println(platformLabel())

    val ridge = Trail("Sunrise Ridge", 8)
    val lake = Trail("Mirror Lake", 3)

    println(trailLabel(ridge))
    println(trailLabel(lake))

    val distance: Int = lake.distanceKm
    println("Next stop in $distance km")
}
