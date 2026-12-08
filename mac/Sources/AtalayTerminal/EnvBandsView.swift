import AppKit
import SwiftUI

// The env view's shared-env bits: the bands under its top strip and the share button's faces.

// MARK: - Bands in the env view

/// Under the top strip: a share offered for this folder, one that ended, one linked without asking, and the last error.
struct EnvBands: View {
    @ObservedObject var sync = EnvSync.shared
    let root: String

    var body: some View {
        VStack(spacing: 0) {
            if let s = sync.offer(for: root) {
                band(L("env.share.offer", ["name": s.owner.name]), symbol: "person.2.fill") {
                    Button(L("env.share.offer.go")) { if let r = sync.shareRoot(of: root) { sync.openLinkWindow(s, root: r) } }.buttonStyle(BandButton(active: true))
                    Button(L("env.share.offer.dismiss")) { if let r = sync.shareRoot(of: root) { sync.dismissOffer(s.id, root: r) } }.buttonStyle(BandButton())
                }
            }
            if let t = sync.ended {
                band(t, symbol: "person.crop.circle.badge.xmark") { Button(L("common.ok")) { sync.ended = nil }.buttonStyle(BandButton()) }
            }
            if let n = sync.linkedNote, sync.shareRoot(of: root) == n.root {
                band(L("env.share.linked", ["folder": Streamer.on ? Streamer.project(n.root) : n.folder]), symbol: "checkmark.circle.fill") { Button(L("common.ok")) { sync.linkedNote = nil }.buttonStyle(BandButton()) }
            }
            ForEach(sync.missingFiles(root: root), id: \.self) { p in
                band(L("env.share.err.fileMissing", ["file": (p as NSString).lastPathComponent]), symbol: "doc.badge.ellipsis") {
                    Button(L("env.share.file.stopHere")) { sync.stopSyncingHere(folder: root, path: p) }.buttonStyle(BandButton())
                }
            }
            if let l = sync.link(for: root), let e = sync.errorText[l.share.id] {
                band(e, symbol: "exclamationmark.circle", color: Theme.cRed) { EmptyView() }
            }
        }
    }

    private func band<A: View>(_ text: String, symbol: String, color: Color = Theme.cAmber, @ViewBuilder actions: () -> A) -> some View {
        HStack(spacing: 10) {
            Image(systemName: symbol).foregroundColor(color)
            Text(text).foregroundColor(Theme.cText).lineLimit(2)
            Spacer()
            actions()
        }
        .font(.mono(10.5))
        .padding(.horizontal, 14).frame(minHeight: 32)
        .background(color.opacity(0.14))
    }
}

struct BandButton: ButtonStyle {
    var active = false
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .foregroundColor(active ? Theme.cInk : Theme.cText)
            .padding(.horizontal, 8)
            .frame(height: 22)
            .background(active ? Theme.cAmber : Color.white.opacity(configuration.isPressed ? 0.16 : 0.07))
            .clipShape(RoundedRectangle(cornerRadius: 4))
    }
}

/// The share button's little row of pictures.
struct EnvFaces: View {
    let share: EnvShare
    var body: some View {
        HStack(spacing: -5) {
            ForEach(Array(([share.owner.name] + share.members.filter { $0.owner != true }.map(\.name)).prefix(3).enumerated()), id: \.offset) { _, n in
                Text(String(n.prefix(1)).uppercased()).font(.system(size: 8, weight: .bold)).foregroundColor(Theme.cInk)
                    .frame(width: 14, height: 14).background(Circle().fill(Theme.cAccent)).overlay(Circle().stroke(Theme.cBg, lineWidth: 1))
            }
        }
    }
}
