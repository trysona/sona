import SwiftUI

/// La rangée des grandes cartes.
struct PosterShelf<Content: View>: View {
    @ViewBuilder var content: Content

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            LazyHStack(alignment: .top, spacing: Shelf.gap) { content }
                .scrollTargetLayout()
                .padding(.horizontal, Shelf.margin)
        }
        .scrollTargetBehavior(.viewAligned)
        .scrollClipDisabled()
        .frame(height: Shelf.poster.height)
    }
}

/// Une grande carte (3:4) : le visuel occupe tout, les textes sont posés en bas.
struct PosterCard<Background: View>: View {
    let overline: String
    let title: String
    var subtitle: String?
    var marked = false
    var isLoading = false
    var action: () -> Void
    @ViewBuilder var background: Background

    var body: some View {
        Button(action: action) {
            ZStack(alignment: .bottomLeading) {
                background.frame(width: Shelf.poster.width, height: Shelf.poster.height)
                LinearGradient(colors: [.clear, .black.opacity(0.42)], startPoint: UnitPoint(x: 0.5, y: 0.52), endPoint: .bottom)
                VStack(alignment: .leading, spacing: 1) {
                    Text(overline).font(.system(size: 14)).foregroundStyle(.white.opacity(0.82)).lineLimit(1)
                    Text(title).font(.system(size: 16, weight: .semibold)).foregroundStyle(.white).lineLimit(2)
                    if let subtitle { Text(subtitle).font(.system(size: 14)).foregroundStyle(.white.opacity(0.92)).lineLimit(2) }
                }
                .multilineTextAlignment(.leading)
                .padding(16)
                if marked { ArtMark(size: 20).padding(14).frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topTrailing) }
                if isLoading { LoadingVeil() }
            }
            .frame(width: Shelf.poster.width, height: Shelf.poster.height)
            .clipShape(RoundedRectangle(cornerRadius: Shelf.posterRadius, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: Shelf.posterRadius, style: .continuous).strokeBorder(.white.opacity(0.1), lineWidth: 0.5))
        }
        .buttonStyle(.pressable(scale: 0.97))
        .accessibilityElement(children: .ignore)
        .accessibilityLabel([overline, title, subtitle].compactMap { $0 }.joined(separator: ", "))
        .accessibilityAddTraits(.isButton)
    }
}

/// Le visuel d'une carte d'album : la pochette, prolongée vers le bas dans ses couleurs, ou la pochette animée de l'album
/// quand il en a une (une seule tourne à la fois : celle qu'on regarde).
struct AlbumPosterArt: View {
    let album: Album
    @State private var tint = Color(hex: 0x16161A)
    @State private var motionURL: URL?
    @State private var watched = false
    @ObservedObject private var clock = ArtClock.shared

    var body: some View {
        ZStack(alignment: .top) {
            tint
            Artwork(url: album.coverURL, cornerRadius: 0, symbol: "square.stack")
                .frame(width: Shelf.poster.width, height: Shelf.poster.width)
                .mask(LinearGradient(stops: [.init(color: .black, location: 0.78), .init(color: .clear, location: 1)], startPoint: .top, endPoint: .bottom))
            if let motionURL, watched, !clock.paused {
                MotionOverlay(url: motionURL).frame(width: Shelf.poster.width, height: Shelf.poster.height).transition(.opacity)
            }
        }
        .clipped()
        .onScrollVisibilityChange(threshold: 0.8) { watched = $0 }
        .onDisappear { watched = false }
        .task(id: album.id) {
            let palette = await ArtworkPalette.colors(for: album.coverURL)
            withAnimation(.easeOut(duration: 0.3)) { tint = palette[2] }
            motionURL = await MotionStore.albumURL(source: album.source, id: album.sourceId)
        }
    }
}

struct AlbumPoster: View {
    let overline: String
    let album: Album
    @Binding var path: NavigationPath

    var body: some View {
        let route = Route.album(source: album.source, id: album.sourceId)
        PosterCard(overline: overline, title: album.shownTitle, subtitle: album.artistLine) { path.append(route) } background: {
            AlbumPosterArt(album: album)
        }
    }
}

struct StationPoster: View {
    var overline: String?
    let station: Station
    @ObservedObject private var launcher = StationLauncher.shared

    var body: some View {
        PosterCard(overline: overline ?? station.overline, title: station.title, subtitle: station.tagline, marked: true,
                   isLoading: launcher.loadingId == station.id) { launcher.start(station) } background: {
            LivingArt(motif: station.motif, colors: station.colors)
        }
    }
}

/// Une playlist sur mesure : un dégradé qui ondule, son nom au centre, ses artistes en bas.
struct MixPoster: View {
    let mix: Mix
    var action: () -> Void

    var body: some View {
        Button(action: action) {
            ZStack {
                LivingMesh(colors: Self.mesh(mix.id))
                Text(mix.title)
                    .font(.system(size: 42, weight: .semibold)).tracking(-1)
                    .multilineTextAlignment(.center).lineLimit(2).minimumScaleFactor(0.5)
                    .padding(.horizontal, 12)
                Text(Self.artists(of: mix))
                    .font(.system(size: 14, weight: .medium)).multilineTextAlignment(.leading).lineLimit(3)
                    .padding(16)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomLeading)
                ArtMark(size: 20).padding(14).frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topTrailing)
            }
            .foregroundStyle(.white)
            .frame(width: Shelf.poster.width, height: Shelf.poster.height)
            .clipShape(RoundedRectangle(cornerRadius: Shelf.posterRadius, style: .continuous))
        }
        .buttonStyle(.pressable(scale: 0.97))
        .accessibilityLabel("\(mix.title), \(Self.artists(of: mix))")
    }

    static func artists(of mix: Mix) -> String {
        var seen = Set<String>()
        let names = mix.tracks.map(\.artist).filter { seen.insert($0).inserted }
        return names.prefix(6).joined(separator: ", ") + (names.count > 6 ? " et plus" : "")
    }

    static func mesh(_ id: String) -> [Color] {
        let hexes: [UInt32]
        switch id {
        case "discoveries": hexes = [0xF5452F, 0xE8395B, 0xF4A08C, 0xC9283A, 0xFF6B57, 0xF7B3A5, 0xF08C8C, 0xEE5F70, 0xF6A6A6]
        case "repeat": hexes = [0x5B2BD9, 0x7E3FF2, 0xF05FB0, 0x2D1B88, 0xA44BF0, 0xFF8A6B, 0x1D1460, 0x5A35C8, 0xE0559B]
        default: hexes = [0x123C7A, 0x1E7F8C, 0x4CB944, 0x0F2A66, 0x2AA9B8, 0x62D26F, 0x14406F, 0x49BFD0, 0x3A9DB5]
        }
        return hexes.map { Color(hex: $0) }
    }
}

/// La grande carte de fin d'année, sur toute la largeur.
struct YearCard: View {
    private static let hexes: [UInt32] = [0xF2C14E, 0xF78154, 0xE84855, 0xF6AE2D, 0xF25C54, 0xB5179E, 0xF26419, 0x9D4EDD, 0x5A189A]
    private static let colors: [Color] = hexes.map { Color(hex: $0) }
    let heading: String
    let year: String
    let caption: String
    var action: () -> Void

    var body: some View {
        Button(action: action) {
            ZStack {
                LivingMesh(colors: Self.colors)
                Text(year).font(.system(size: 150, weight: .black)).tracking(-10).lineLimit(1).minimumScaleFactor(0.4)
                    .foregroundStyle(.white).padding(.horizontal, 16)
                VStack(spacing: 0) {
                    HStack {
                        Text(heading).font(.system(size: 26, weight: .bold))
                        Spacer()
                        ArtMark(size: 24)
                    }
                    Spacer()
                    Text(caption).font(.system(size: 17, weight: .medium)).multilineTextAlignment(.center)
                }
                .foregroundStyle(.white)
                .padding(20)
            }
            .aspectRatio(4 / 5, contentMode: .fit)
            .clipShape(RoundedRectangle(cornerRadius: 18, style: .continuous))
        }
        .buttonStyle(.pressable(scale: 0.98))
        .padding(.horizontal, Shelf.margin)
        .accessibilityLabel("\(heading), \(year). \(caption)")
    }
}

/// Une carte de « Nouveautés » : textes au-dessus, grande image large en dessous.
struct WideCard: View {
    let overline: String
    let title: String
    let subtitle: String
    let caption: String
    let coverURL: String?
    let width: CGFloat
    var action: () -> Void

    var body: some View {
        Button(action: action) {
            VStack(alignment: .leading, spacing: 10) {
                VStack(alignment: .leading, spacing: 1) {
                    Text(overline.uppercased()).font(.system(size: 11, weight: .semibold)).foregroundStyle(Tone.secondary)
                    Text(title).font(.system(size: 20)).foregroundStyle(Tone.primary)
                    Text(subtitle).font(.system(size: 20)).foregroundStyle(Tone.secondary)
                }
                .lineLimit(1)
                ZStack(alignment: .bottom) {
                    Color.clear.overlay { Artwork(url: coverURL, cornerRadius: 0).frame(width: width, height: width) }.clipped()
                    LinearGradient(colors: [.clear, .black.opacity(0.65)], startPoint: .center, endPoint: .bottom)
                    HStack(alignment: .bottom, spacing: 12) {
                        Text(caption).font(.system(size: 14)).foregroundStyle(.white).multilineTextAlignment(.leading).lineLimit(2)
                        Spacer(minLength: 0)
                        Artwork(url: coverURL, cornerRadius: 6).frame(width: 54, height: 54)
                    }
                    .padding(12)
                }
                .frame(width: width, height: width * 0.667)
                .clipShape(RoundedRectangle(cornerRadius: Shelf.radius, style: .continuous))
            }
            .frame(width: width, alignment: .leading)
        }
        .buttonStyle(.pressable(scale: 0.98))
    }
}
