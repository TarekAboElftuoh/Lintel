package online.ta13.lintel.bridge

import online.ta13.lintel.net.oneEach
import online.ta13.lintel.ui.PeerDevice
import online.ta13.lintel.ui.TransferPhase
import online.ta13.lintel.ui.fibre.RouteKind

internal fun routeKind(channel: Int): RouteKind =
    RouteKind.entries.getOrElse(channel - 1) { RouteKind.WIFI }

/** Every event of both sessions lands here, on the main thread. */
internal fun EngineController.dispatch(session: EngineSession, event: JniEvent) {
    when (event) {
        is JniEvent.Listening -> {
            session.ports[event.request] = event.port
            updateBeacons()
            publishPaths(session)
        }
        is JniEvent.Sas -> onSas(session, event)
        is JniEvent.Paired -> onPaired(session, event)
        is JniEvent.RequestFailed -> onRequestFailed(session, event.request)
        is JniEvent.Refused -> links.failed(event.request)?.let { dials.refused(it, links.who(it), event.silent) }
        JniEvent.Closed -> onClosed(session)
        else -> if (session === paired) onTransferEvent(session, event)
    }
    // Events 10 and 11 queue the last "file ready" reports behind them: not yet.
    val ending = event is JniEvent.Complete || event is JniEvent.TransferFailed
    if (event.fromEngine && !ending) finishIncoming(session)
}

private fun EngineController.onTransferEvent(session: EngineSession, event: JniEvent) {
    when (event) {
        is JniEvent.LinkUp -> linkChanged { links.up(event.link, event.channel) }
        is JniEvent.LinkDown -> {
            linkChanged { links.down(event.link, event.channel) }
            // The other routes carry on; this one is looked for right away.
            probe()
        }
        is JniEvent.RekeyNeeded -> {
            links.renew(event.link)
            dialLanes()
        }
        // May arrive before event 1; whichever is second starts a waiting send.
        is JniEvent.LinkReady -> {
            val localIp = session.listeners[event.request]?.address?.hostAddress
            links.ready(event.request, event.link, event.host, localIp)?.let(dials::answered)
            refreshPeers()
            pump()
        }
        is JniEvent.PeerPaths -> onPeerPaths(event)
        is JniEvent.PeerAesHw -> session.peerId?.let { store?.setAesHw(it, event.aesHw) }
        is JniEvent.Clip -> clipboard.apply(session, event)
        is JniEvent.Throughput -> links.throughput(event)
        is JniEvent.Offered -> onOffered(session, event)
        is JniEvent.SendStarted -> onSendStarted(session, event)
        is JniEvent.Accepted -> onAccepted(event.transfer)
        is JniEvent.Progress -> onProgress(event)
        is JniEvent.FileFailed -> onFileFailed(event)
        is JniEvent.Complete -> onComplete(event.transfer)
        is JniEvent.TransferFailed -> onTransferFailed(event.transfer, event.code)
        is JniEvent.FileReady -> onFileReady(session, event)
        is JniEvent.FileSaved -> onFileSaved(event)
        else -> Unit
    }
}

private fun EngineController.linkChanged(change: () -> Unit) {
    change()
    // Discovery runs during a transfer only while a route is missing.
    activated()
    publishRoutes()
    refreshPeers()
    updateLivePhase()
    pump()
    // Text copied while nothing was connected is still worth sending.
    clipboard.offer()
    screenshots.offer()
}

/** Active, degraded or stalled, for a transfer that is moving. */
internal fun EngineController.updateLivePhase() {
    val live = setOf(TransferPhase.Active, TransferPhase.Degraded, TransferPhase.Stalled)
    if (ui.phase !in live) return
    val phase = when {
        !links.isNotEmpty() -> TransferPhase.Stalled
        links.degraded -> TransferPhase.Degraded
        else -> TransferPhase.Active
    }
    if (phase != ui.phase) ui = ui.copy(phase = phase)
}

/** Copies telemetry into the state only when it changed. */
internal fun EngineController.publishRoutes() {
    val routes = links.routes()
    val speed = links.speed()
    if (routes == ui.routes && speed == ui.totalSpeedMbps) return
    val left = ui.totalBytes - ui.ackedBytes
    val eta = if (speed > 0.0 && left > 0) (left / (speed * 1e6)).toInt() else null
    ui = ui.copy(routes = routes, totalSpeedMbps = speed, etaSeconds = eta)
}

/** Paired peers first, then beacons of devices that are not connected. */
internal fun EngineController.refreshPeers() {
    val known = store?.peers().orEmpty().asReversed().map {
        val online = paired?.peerId == it.id && links.isNotEmpty()
        PeerDevice(id = it.id, paired = true, authenticatedName = it.name, online = online)
    }
    // All of a device goes with any of it: the PC that is linked is no stranger elsewhere.
    val anonymous = oneEach(nearby.filterNot { links.reaches(it.address.hostAddress) || links.peerPaths().any { p -> p.host == it.address.hostAddress } }).map {
        PeerDevice(id = it.id, paired = false, transport = routeKind(it.channel))
    }
    val peers = known + anonymous
    if (peers != ui.peers) ui = ui.copy(peers = peers)
}

private fun EngineController.onRequestFailed(session: EngineSession, request: Int) {
    if (session.listeners.remove(request) != null) {
        session.ports.remove(request)
        updateBeacons()
        publishPaths(session)
        return
    }
    links.failed(request)?.let { dials.unreachable(it, links.who(it)) }
    if (session === pairing) {
        onPairingFailed(request)
    } else if (outgoing?.request == request) {
        if (outgoing?.cancelled == true) {
            outgoing = null
            activated()
        } else {
            failTransfer(0)
        }
    }
}

private fun EngineController.onClosed(session: EngineSession) {
    val wasPaired = session === paired
    close(session)
    if (wasPaired && busy()) failTransfer(0)
}
