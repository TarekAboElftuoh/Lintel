package online.ta13.lintel.net

/**
 * One entry per device. A device calls out once per network it is in, and one that was
 * just restarted is heard under its old and its new name for a few seconds: on screen all
 * of these are the same thing to tap. Ours share the first half of their id, those of
 * older versions an address or a port. Only for showing: dialing goes on using them all.
 */
fun oneEach(heard: List<Nearby>): List<Nearby> {
    val groups = ArrayList<MutableList<Nearby>>()
    for (peer in heard) {
        val same = groups.filter { group -> group.any { it.isSameDevice(peer) } }
        groups.removeAll(same.toSet())
        groups.add((same.flatten() + peer).toMutableList())
    }
    return groups.map { group ->
        // The last to appear at an address is the one that listens there now.
        val live = group.groupBy { it.address }.values.map { at -> at.maxBy { it.since } }
        live.minWith(compareBy({ it.channel }, { it.address.hostAddress.orEmpty() }))
    }.sortedBy { it.since }
}

private fun Nearby.isSameDevice(other: Nearby): Boolean =
    address == other.address || port == other.port || id.take(FAMILY) == other.id.take(FAMILY)

/** `near-` and eight bytes in hex. */
private const val FAMILY = 5 + 16
