package online.ta13.lintel.bridge

import online.ta13.lintel.saf.SendFile
import online.ta13.lintel.ui.TrayItem

/** What is waiting to be sent: a tray row may stand for a whole folder. */
class TrayStore {
    private val entries = LinkedHashMap<String, Pair<TrayItem, List<SendFile>>>()
    private var next = 0

    fun add(name: String, files: List<SendFile>) {
        if (files.isEmpty()) return
        val id = "item-${++next}"
        entries[id] = TrayItem(id, name, files.sumOf { it.size }) to files
    }

    fun remove(id: String) {
        entries.remove(id)
    }

    fun items(): List<TrayItem> = entries.values.map { it.first }

    fun ids(): List<String> = entries.keys.toList()

    fun files(): List<SendFile> = entries.values.flatMap { it.second }
}
