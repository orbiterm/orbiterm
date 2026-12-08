import AppKit
import SwiftUI

// The shared env's windows (EnvSync.swift): how each screen is opened. The screens live in their own files: EnvShareSheet.swift (the
// Share sheet and its friend picker), EnvPeopleView.swift (who is in a share), EnvHistoryView.swift (its history), EnvInviteView.swift
// (the window an invite opens: "where do the files go"), EnvBandsView.swift (the bands and faces of the env view), EnvKit.swift (the
// shared look). Values reach these only as far as they are needed (what the user ticks to send, a count of names that differ); they
// stay in memory and go nowhere but the API call the user asked for.

@MainActor
private func openWindow(_ w: NSWindow) {
    w.center()
    NSApp.activate(ignoringOtherApps: true)
    w.makeKeyAndOrderFront(nil)
}

@MainActor
private func makeWindow<V: View>(_ title: String, width: CGFloat, height: CGFloat, resizable: Bool = false, _ view: V) -> NSWindow {
    let w = NSWindow(contentRect: NSRect(x: 0, y: 0, width: width, height: height), styleMask: resizable ? [.titled, .closable, .resizable] : [.titled, .closable], backing: .buffered, defer: false)
    w.title = title
    w.isReleasedWhenClosed = false
    w.appearance = NSAppearance(named: .darkAqua)
    w.backgroundColor = Theme.bg
    w.contentView = NSHostingView(rootView: view)
    return w
}

@MainActor
enum EnvHistoryWindow {
    private static var window: NSWindow?
    private static var model: HistoryModel?

    /// Streamer mode turned on: every shown value hides at once and names redraw.
    static func streamerChanged(_ on: Bool) {
        guard let m = model else { return }
        if on { m.revealed = [] }
        m.objectWillChange.send()
    }

    static func show(shareId: String) {
        window?.close()
        let m = HistoryModel(id: shareId)
        model = m
        let w = makeWindow(L("env.share.manage.history"), width: 560, height: 520, HistoryView(model: m))
        window = w
        openWindow(w)
    }
}

@MainActor
enum EnvShareWindow {
    private static var window: NSWindow?

    /// The Share sheet for a folder (`manage` nil), or the manage view of the share the folder is in.
    static func show(manage: EnvShare?, folder: String) {
        window?.close()
        let w: NSWindow
        if let manage {
            let m = ManageModel(id: manage.id)
            w = makeWindow(L("env.share.manage.title"), width: 520, height: 620, resizable: true, ManageView(model: m))
            m.close = { [weak w] in w?.close() }
        } else {
            let m = ShareSheetModel(folder: folder)
            w = makeWindow(L("env.share.sheet.title"), width: 540, height: 720, resizable: true, ShareSheetView(model: m))
            m.close = { [weak w] in w?.close() }
            m.load()
        }
        window = w
        openWindow(w)
    }
}

@MainActor
enum EnvLinkWindow {
    private static var window: NSWindow?

    static func show(share: EnvShare, snapshot: [String: [String: EnvRemote]], seq: Int, preselect: String?, invite: Bool = false) {
        window?.close()
        let m = LinkModel(share: share, snapshot: snapshot, preselect: preselect, invite: invite)
        let w = makeWindow(L("env.share.accept.title", ["name": share.owner.name]), width: 500, height: 420, LinkView(model: m))
        m.close = { [weak w] in w?.close() }
        window = w
        openWindow(w)
    }
}
