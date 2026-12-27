package practice

// In-place three-way partition. Try tracing repeated pivots.
fun partition(values: IntArray, pivot: Int): IntRange {
    var low = 0
    var next = 0
    var high = values.lastIndex

    while (next <= high) {
        when {
            values[next] < pivot -> values.swap(low++, next++)
            values[next] > pivot -> values.swap(next, high--)
            else -> next++
        }
    }
    return low..high
}

private fun IntArray.swap(i: Int, j: Int) {
    val old = this[i]
    this[i] = this[j]
    this[j] = old
}

fun main() {
    val input = intArrayOf(4, 2, 4, 7, 1, 4)
    check(partition(input, 4) == 2..4)
    println(input.joinToString())
}
