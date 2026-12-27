import ActivityKit
import Combine
import Foundation
import UIKit

/// Le minuteur de sommeil dans la Dynamic Island et sur l'écran verrouillé, avec « +15 min » et « Annuler ». Il se règle app
/// ouverte, condition d'iOS pour lancer une Live Activity ; la suite se met à jour toute seule.
@MainActor
final class SleepActivity {
    static let shared = SleepActivity()
    static let key = "encre.sleepActivity"
    static var enabled: Bool { UserDefaults.standard.object(forKey: key) as? Bool ?? true }

    private var activity: Activity<SleepActivityAttributes>?
    private var cancellables = Set<AnyCancellable>()

    private init() {}

    /// À appeler une fois au lancement.
    func bind(_ player: PlayerManager) {
        guard cancellables.isEmpty else { return }
        // Restes d'un lancement précédent : le minuteur n'existe plus.
        for old in Activity<SleepActivityAttributes>.activities {
            Task { await old.end(nil, dismissalPolicy: .immediate) }
        }
        Publishers.CombineLatest3(player.$sleepTimer, player.$sleepDeadline, player.$current.map { $0?.id }.removeDuplicates())
            .debounce(for: .milliseconds(100), scheduler: DispatchQueue.main)
            .sink { [weak self] _ in Task { @MainActor in self?.refresh() } }
            .store(in: &cancellables)
    }

    func refresh() {
        let player = PlayerManager.shared
        guard Self.enabled, let timer = player.sleepTimer else {
            if let activity { Task { await activity.end(nil, dismissalPolicy: .immediate) } }
            activity = nil
            return
        }
        let state = SleepActivityAttributes.ContentState(
            deadline: player.sleepDeadline,
            setAt: .now,
            label: timer == .endOfAlbum ? "À la fin de l'album" : "À la fin du titre",
            title: player.current?.shownTitle,
            artist: player.current.map(TrackArtistsCache.shared.line(for:))
        )
        // Après l'heure, sans nouvelle de l'app, iOS la range.
        let content = ActivityContent(state: state, staleDate: player.sleepDeadline?.addingTimeInterval(600))
        if let activity {
            Task { await activity.update(content) }
        } else if UIApplication.shared.applicationState == .active, ActivityAuthorizationInfo().areActivitiesEnabled {
            activity = try? Activity.request(attributes: SleepActivityAttributes(id: UUID().uuidString), content: content)
        }
    }
}
