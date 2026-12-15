import SwiftUI

/// Un titre qui part vers un autre appareil : de quoi dessiner l'envol.
struct SendFlight: Identifiable, Equatable {
    let id = UUID()
    let coverURL: String?
    let deviceName: String
    let deviceKind: String
    /// Vrai : le titre arrive ici (depuis `deviceName`) ; faux : il part vers `deviceName`.
    var incoming = false
}

/// Par-dessus toute l'app : la pochette se charge, décolle en laissant une traînée,
/// atterrit sur l'appareil dans une onde, puis la pastille « Envoyé sur … » apparaît.
struct SendFlightOverlay: View {
    @ObservedObject private var connect = ConnectManager.shared

    var body: some View {
        ZStack {
            if let flight = connect.flight {
                SendFlightView(flight: flight)
                    .id(flight.id)
                    .transition(.opacity)
            }
        }
        .allowsHitTesting(false)
        .animation(.easeOut(duration: 0.3), value: connect.flight?.id)
    }
}

private struct SendFlightView: View {
    let flight: SendFlight
    @State private var step = 0  // 0 : la pochette se charge · 1 : envol · 2 : arrivée
    @State private var burst = false  // les ondes partent juste après l'arrivée
    private let size: CGFloat = 190

    /// Où est la pochette : au centre (se charge / posée) ou en haut, vers l'appareil.
    private var away: Bool { flight.incoming ? step == 0 : step > 0 }

    private var coverAnimation: Animation {
        if flight.incoming || step == 0 { return Motion.bouncy }
        return Animation.easeIn(duration: 0.55)
    }

    var body: some View {
        GeometryReader { geo in
            let rise = -geo.size.height * 0.42
            ZStack {
                Color.black.opacity(step == 2 ? 0 : 0.4)
                    .ignoresSafeArea()
                    .animation(.easeInOut(duration: 0.4), value: step)

                // Traînée : des copies de plus en plus floues qui suivent la pochette.
                ForEach(1..<6, id: \.self) { i in
                    Artwork(url: flight.coverURL, cornerRadius: 18)
                        .frame(width: size, height: size)
                        .scaleEffect(away ? 0.14 : 0.9)
                        .offset(y: away ? rise : 0)
                        .opacity(!flight.incoming && step == 1 ? 0.5 - Double(i) * 0.08 : 0)
                        .blur(radius: CGFloat(i) * 2.5)
                        .animation(.easeIn(duration: 0.55).delay(Double(i) * 0.045), value: step)
                }

                // La pochette elle-même : elle se tasse, puis part.
                Artwork(url: flight.coverURL, cornerRadius: 18)
                    .frame(width: size, height: size)
                    .shadow(color: .white.opacity(step == 0 && !flight.incoming ? 0.35 : 0), radius: 30)
                    .scaleEffect(flight.incoming ? (step == 0 ? 0.14 : 1) : (step == 0 ? 0.9 : 0.14))
                    .offset(y: away ? rise : 0)
                    .opacity(flight.incoming ? (step == 0 ? 0 : 1) : (step == 2 ? 0 : 1))
                    .animation(coverAnimation, value: step)

                // Ondes à l'arrivée.
                ForEach(0..<3, id: \.self) { i in
                    Circle()
                        .stroke(Color.white.opacity(0.7), lineWidth: 2)
                        .frame(width: 56, height: 56)
                        .scaleEffect(burst ? 3 + CGFloat(i) * 1.6 : 0.2)
                        .opacity(step < 2 ? 0 : (burst ? 0 : 0.8))
                        .offset(y: flight.incoming ? 0 : rise)
                        .animation(.easeOut(duration: 1.0).delay(Double(i) * 0.15), value: burst)
                }

                // « Envoyé sur … », là où la pochette a atterri.
                Label(flight.incoming ? "Reprise ici depuis \(flight.deviceName)" : "Envoyé sur \(flight.deviceName)",
                      systemImage: connectDeviceSymbol(flight.deviceKind))
                    .font(Typo.rowTitle)
                    .foregroundStyle(.black)
                    .padding(.horizontal, 16).padding(.vertical, 10)
                    .background(Capsule().fill(.white))
                    .scaleEffect(step == 2 ? 1 : 0.4)
                    .opacity(step == 2 ? 1 : 0)
                    .offset(y: flight.incoming ? size / 2 + 40 : rise + 56)
                    .animation(Motion.bouncy, value: step)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .sensoryFeedback(.impact(weight: .medium), trigger: step == 1)
        .sensoryFeedback(.success, trigger: step == 2)
        .task {
            try? await Task.sleep(for: .milliseconds(flight.incoming ? 120 : 450))
            step = 1
            try? await Task.sleep(for: .milliseconds(flight.incoming ? 700 : 600))
            step = 2
            try? await Task.sleep(for: .milliseconds(40))
            burst = true
            try? await Task.sleep(for: .milliseconds(1660))
            ConnectManager.shared.endFlight(flight.id)
        }
    }
}
