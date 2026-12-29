package online.ta13.lintel.update

import java.io.IOException
import java.io.InputStream
import java.net.HttpURLConnection
import java.net.URL
import javax.net.ssl.HttpsURLConnection

/**
 * The only code in the Android app that can reach the internet. It runs only when the user
 * presses "Check now" or "Download": no timer, launch, service or peer starts it.
 *
 * HTTPS only, a fixed list of hosts checked on every redirect, no cookies, no identifier.
 * The answer is trusted for nothing: the manifest signature decides.
 */
internal object UpdateNet {
    private const val RELEASES = "https://github.com/TarekAboElftuoh/Lintel/releases"
    private const val TIMEOUT_MS = 10_000
    private const val MAX_HOPS = 5

    /** GitHub itself and the two places it keeps release files. */
    private val HOSTS = setOf("github.com", "release-assets.githubusercontent.com", "objects.githubusercontent.com")

    fun latest(name: String) = "$RELEASES/latest/download/$name"

    /** From the release whose manifest was checked, not from what is latest now. */
    fun asset(release: Release) = "$RELEASES/download/v${release.version}/${release.name}"

    fun allowed(url: String): Boolean {
        val rest = url.removePrefix("https://")
        val slash = rest.indexOf('/')
        return rest.length < url.length && slash > 0 && rest.substring(0, slash) in HOSTS && rest.all { it in '!'..'~' }
    }

    /** At most [most] bytes, as one piece. */
    fun small(url: String, most: Int): ByteArray = get(url) { readAtMost(it, most) }

    fun <T> get(url: String, read: (InputStream) -> T): T {
        var at = url
        repeat(MAX_HOPS) {
            if (!allowed(at)) throw UpdateException(Fault.Offline)
            val connection = open(at)
            try {
                when (connection.responseCode) {
                    HttpURLConnection.HTTP_OK -> return connection.inputStream.use(read)
                    301, 302, 303, 307, 308 ->
                        at = connection.getHeaderField("Location") ?: throw UpdateException(Fault.Offline)
                    HttpURLConnection.HTTP_NOT_FOUND -> throw UpdateException(Fault.Missing)
                    else -> throw UpdateException(Fault.Offline)
                }
            } catch (_: IOException) {
                throw UpdateException(Fault.Offline)
            } finally {
                connection.disconnect()
            }
        }
        throw UpdateException(Fault.Offline)
    }

    private fun open(url: String): HttpsURLConnection = try {
        (URL(url).openConnection() as HttpsURLConnection).apply {
            // Each step is checked above before it is taken.
            instanceFollowRedirects = false
            useCaches = false
            connectTimeout = TIMEOUT_MS
            readTimeout = TIMEOUT_MS
            // Otherwise the system names the phone's model and Android build here.
            setRequestProperty("User-Agent", "Lintel")
            // The bytes as they were signed, also for the progress shown.
            setRequestProperty("Accept-Encoding", "identity")
        }
    } catch (_: IOException) {
        throw UpdateException(Fault.Offline)
    }
}

/** One byte more is read, so a longer file is refused and not cut. */
internal fun readAtMost(from: InputStream, most: Int): ByteArray {
    val buffer = ByteArray(most + 1)
    var seen = 0
    while (seen <= most) {
        val count = from.read(buffer, seen, buffer.size - seen)
        if (count < 0) break
        seen += count
    }
    if (seen > most) throw UpdateException(Fault.Damaged)
    return buffer.copyOf(seen)
}
