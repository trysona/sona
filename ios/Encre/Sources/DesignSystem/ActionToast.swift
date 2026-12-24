import SwiftUI

/// Petite bulle qui confirme un geste (« Lu juste après », « Ajouté aux favoris »), comme dans Musique : on sait que
/// l'appui a compté sans quitter la page.
@MainActor
final class ActionToast: ObservableObject {
    static let shared = ActionToast()
    private init() {}

    struct Message: Equatable {
        let id = UUID()
        let text: String
        let icon: String
    }

    @Published private(set) var message: Message?
    private var hiding: Task<Void, Never>?

    func show(_ text: String, icon: String) {
        let next = Message(text: text, icon: icon)
        withAnimation(Motion.bouncy) { message = next }
        UIImpactFeedbackGenerator(style: .light).impactOccurred()
        hiding?.cancel()
        hiding = Task { [weak self] in
            try? await Task.sleep(for: .seconds(1.8))
            guard !Task.isCancelled, let self, self.message?.id == next.id else { return }
            withAnimation(Motion.smooth) { self.message = nil }
        }
    }
}

struct ActionToastOverlay: View {
    @ObservedObject private var toast = ActionToast.shared

    var body: some View {
        ZStack {
            if let message = toast.message {
                HStack(spacing: 10) {
                    Image(systemName: message.icon)
                        .font(.system(size: 16, weight: .semibold))
                        .symbolEffect(.bounce, value: message.id)
                    Text(message.text).font(Typo.rowTitle).lineLimit(1)
                }
                .foregroundStyle(Tone.primary)
                .padding(.horizontal, 18)
                .padding(.vertical, 12)
                .glassEffect(.regular, in: Capsule())
                .shadow(color: .black.opacity(0.3), radius: 16, y: 6)
                .padding(.horizontal, 24)
                .id(message.id)
                .transition(.move(edge: .top).combined(with: .opacity).combined(with: .scale(scale: 0.85)))
                .accessibilityAddTraits(.isStaticText)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .padding(.top, 8)
        .allowsHitTesting(false)
    }
}
